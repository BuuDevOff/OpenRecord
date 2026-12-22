//! Tests of joining the destinations' chats.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::JoinReport;
use crate::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatProvider, ChatSink, ChatStatus,
};
use crate::services::chat::ChatService;

/// Counts joins and the connections still open, refusing channel names
/// with a space as an adapter would.
struct Counting {
    platform: &'static str,
    joins: AtomicUsize,
    open: Arc<AtomicUsize>,
    channels: Mutex<Vec<String>>,
}

impl Counting {
    fn new(platform: &'static str) -> Arc<Self> {
        Arc::new(Self {
            platform,
            joins: AtomicUsize::new(0),
            open: Arc::new(AtomicUsize::new(0)),
            channels: Mutex::new(Vec::new()),
        })
    }

    fn joins(&self) -> usize {
        self.joins.load(Ordering::SeqCst)
    }

    fn open(&self) -> usize {
        self.open.load(Ordering::SeqCst)
    }
}

struct Connection(Arc<AtomicUsize>);

impl ChatConnection for Connection {
    fn send(&mut self, _: &str) -> Result<(), ChatError> {
        Err(ChatError::ReadOnly)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ChatProvider for Counting {
    fn platform(&self) -> PlatformId {
        PlatformId::new(self.platform)
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities::read_only()
    }

    fn join(
        &self,
        channel: &str,
        _: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError> {
        if channel.contains(' ') {
            return Err(ChatError::InvalidChannel);
        }
        self.joins.fetch_add(1, Ordering::SeqCst);
        self.open.fetch_add(1, Ordering::SeqCst);
        self.channels.lock().unwrap().push(channel.to_owned());
        Ok(Box::new(Connection(Arc::clone(&self.open))))
    }
}

fn destination(id: u64, platform: &str, channel: &str, enabled: bool) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: channel.to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled,
    }
}

fn providers(twitch: &Arc<Counting>) -> Vec<Arc<dyn ChatProvider>> {
    vec![Arc::clone(twitch) as Arc<dyn ChatProvider>]
}

#[test]
fn every_enabled_destination_of_a_provider_platform_is_joined_once() {
    let chat = Arc::new(ChatService::default());
    let twitch = Counting::new("twitch");
    let destinations = [
        destination(1, "twitch", "nova", true),
        destination(2, "twitch", "off", false),
        destination(3, "youtube", "tube", true),
        // The same channel twice, told apart only by case.
        destination(4, "twitch", "Nova", true),
    ];
    let report = chat.join_destinations(&providers(&twitch), &destinations);
    assert_eq!(
        report,
        JoinReport {
            joined: 1,
            refused: 0,
            left: 0
        }
    );
    assert_eq!(twitch.joins(), 1);
    assert_eq!(*twitch.channels.lock().unwrap(), ["nova"]);
    let channels = chat.channels();
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].status, ChatStatus::Connecting);
}

#[test]
fn opening_again_does_not_join_again() {
    let chat = Arc::new(ChatService::default());
    let twitch = Counting::new("twitch");
    let destinations = [destination(1, "twitch", "nova", true)];
    chat.join_destinations(&providers(&twitch), &destinations);
    let again = chat.join_destinations(&providers(&twitch), &destinations);
    assert_eq!(again.joined, 1);
    assert_eq!(twitch.joins(), 1);
    assert_eq!(twitch.open(), 1);
}

#[test]
fn a_destination_removed_or_turned_off_has_its_chat_left() {
    let chat = Arc::new(ChatService::default());
    let twitch = Counting::new("twitch");
    chat.join_destinations(
        &providers(&twitch),
        &[
            destination(1, "twitch", "nova", true),
            destination(2, "twitch", "luna", true),
        ],
    );
    assert_eq!(twitch.open(), 2);
    let report = chat.join_destinations(
        &providers(&twitch),
        &[destination(1, "twitch", "nova", false)],
    );
    assert_eq!(report.left, 2);
    assert_eq!(twitch.open(), 0);
    assert_eq!(chat.channels().len(), 0);
}

#[test]
fn chats_of_platforms_without_a_provider_here_are_kept() {
    let chat = Arc::new(ChatService::default());
    let kick = Counting::new("kick");
    chat.join(kick.as_ref(), "rider").expect("joined");
    let twitch = Counting::new("twitch");
    let report = chat.join_destinations(&providers(&twitch), &[]);
    assert_eq!(report, JoinReport::default());
    assert_eq!(kick.open(), 1);
    assert_eq!(chat.channels().len(), 1);
}

#[test]
fn a_channel_name_the_provider_refuses_is_counted_not_joined() {
    let chat = Arc::new(ChatService::default());
    let twitch = Counting::new("twitch");
    let report = chat.join_destinations(
        &providers(&twitch),
        &[destination(1, "twitch", "two words", true)],
    );
    assert_eq!(report.refused, 1);
    assert_eq!(report.joined, 0);
    assert_eq!(chat.channels().len(), 0);
}

#[test]
fn without_providers_nothing_is_joined() {
    let chat = Arc::new(ChatService::default());
    let report = chat.join_destinations(&[], &[destination(1, "twitch", "nova", true)]);
    assert_eq!(report, JoinReport::default());
    assert_eq!(chat.channels().len(), 0);
}
