//! Tests of joining the destinations' chats.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::JoinReport;
use crate::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSink, ChatStatus,
};
use crate::services::chat::ChatService;

/// Counts joins and the connections still open, refusing channel names
/// with a space as an adapter would.
struct Counting {
    platform: &'static str,
    joins: AtomicUsize,
    open: Arc<AtomicUsize>,
    channels: Mutex<Vec<String>>,
    sinks: Mutex<Vec<Arc<dyn ChatSink>>>,
}

impl Counting {
    fn new(platform: &'static str) -> Arc<Self> {
        Arc::new(Self {
            platform,
            joins: AtomicUsize::new(0),
            open: Arc::new(AtomicUsize::new(0)),
            channels: Mutex::new(Vec::new()),
            sinks: Mutex::new(Vec::new()),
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
        sink: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError> {
        if channel.contains(' ') {
            return Err(ChatError::InvalidChannel);
        }
        self.joins.fetch_add(1, Ordering::SeqCst);
        self.open.fetch_add(1, Ordering::SeqCst);
        self.channels.lock().unwrap().push(channel.to_owned());
        self.sinks.lock().unwrap().push(sink);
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
fn a_channel_name_the_provider_refuses_is_said_until_it_is_corrected() {
    let chat = Arc::new(ChatService::default());
    let twitch = Counting::new("twitch");
    let report = chat.join_destinations(
        &providers(&twitch),
        &[destination(1, "twitch", "two words", true)],
    );
    assert_eq!(report.refused, 1);
    assert_eq!(report.joined, 0);
    let refused = ChatStatus::Failed(ChatError::InvalidChannel);
    assert_eq!(chat.channels().len(), 1);
    assert_eq!(chat.channels()[0].status, refused);
    chat.join_destinations(
        &providers(&twitch),
        &[destination(1, "twitch", "one_word", true)],
    );
    let channels = chat.channels();
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].channel, "one_word");
    assert_ne!(channels[0].status, refused);
}

#[test]
fn without_providers_nothing_is_joined() {
    let chat = Arc::new(ChatService::default());
    let report = chat.join_destinations(&[], &[destination(1, "twitch", "nova", true)]);
    assert_eq!(report, JoinReport::default());
    assert_eq!(chat.channels().len(), 0);
}

#[test]
fn a_chat_whose_adapter_gave_up_is_joined_again_when_asked() {
    let chat = Arc::new(ChatService::default());
    let twitch = Counting::new("twitch");
    let destinations = [destination(1, "twitch", "nova", true)];
    chat.join_destinations(&providers(&twitch), &destinations);
    let first = Arc::clone(&twitch.sinks.lock().unwrap()[0]);

    // Trying again by itself is not giving up: nothing is joined twice.
    first.deliver(ChatEvent::Status(ChatStatus::Reconnecting {
        attempt: 1,
        cause: ChatError::Network,
    }));
    chat.join_destinations(&providers(&twitch), &destinations);
    assert_eq!(twitch.joins(), 1);

    first.deliver(ChatEvent::Status(ChatStatus::Failed(
        ChatError::Certificate,
    )));
    assert_eq!(twitch.joins(), 1, "nothing retries on its own");
    let report = chat.join_destinations(&providers(&twitch), &destinations);
    assert_eq!(report.joined, 1);
    assert_eq!((twitch.joins(), twitch.open()), (2, 1));
    assert_eq!(chat.channels()[0].status, ChatStatus::Connecting);

    // The adapter that gave up is heard no more.
    first.deliver(ChatEvent::Status(ChatStatus::Failed(ChatError::Refused)));
    assert_eq!(chat.channels()[0].status, ChatStatus::Connecting);
}

/// The stream keys the alert widgets hide are read when the chats are
/// joined, never before, and again at each joining (ADR-0305).
#[test]
fn the_secrets_the_alerts_hide_are_read_as_the_chats_are_joined() {
    use crate::services::alerts::AlertService;
    use openrecord_domain::alert::{AlertEvent, AlertKind, MASK};
    use openrecord_domain::chat::UnixMillis;
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::source::AlertWidget;

    let reads = Arc::new(AtomicUsize::new(0));
    let alerts = Arc::new(AlertService::new());
    let count = Arc::clone(&reads);
    alerts.read_secrets_with(move || {
        count.fetch_add(1, Ordering::SeqCst);
        vec!["my-stream-key".to_owned()]
    });
    let chat = Arc::new(ChatService::default());
    chat.send_alerts_to(Arc::clone(&alerts));
    chat.join_destinations(&[], &[]);
    assert_eq!(reads.load(Ordering::SeqCst), 0, "no channel, no alert");

    chat.join_destinations(&[], &[destination(1, "twitch", "nova", false)]);
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    chat.join_destinations(&[], &[destination(1, "twitch", "nova", true)]);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    let widget = alerts.watch(SourceId::from_raw(1), &AlertWidget::default());
    let cheer = AlertEvent::new(
        PlatformId::new("twitch"),
        AlertKind::Cheer { bits: 1 },
        "nova",
        UnixMillis::from_millis(0),
    );
    alerts.receive(&cheer.with_message("it is my-stream-key"));
    let (card, _) = widget.shown(std::time::Duration::ZERO).expect("the cheer");
    assert_eq!(card.message, Some(format!("it is {MASK}")));
}
