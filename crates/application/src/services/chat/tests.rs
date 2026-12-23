//! Tests of the Chat Global service.

use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_domain::chat::{
    ChatAuthor, ProviderId, RateLimit, Segment, UnixMillis, GLOBAL_TITLE,
};
use openrecord_domain::stream::Protocol;

use super::*;
use crate::ports::chat::{ChatCapabilities, ChatConnection, ChatSink};

fn capacity(value: usize) -> NonZeroUsize {
    NonZeroUsize::new(value).expect("non-zero")
}

fn message(platform: &str, body: &str) -> ChatMessage {
    ChatMessage::new(
        PlatformId::new(platform),
        UnixMillis::from_millis(1_700_000_000_000),
        ChatAuthor::new("viewer"),
        [Segment::Text(body.to_owned())],
    )
}

fn destination(id: u64, platform: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: format!("channel-{id}"),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: true,
    }
}

fn bodies(view: &ChatView) -> Vec<String> {
    view.entries
        .iter()
        .map(|e| e.message().plain_text())
        .collect()
}

#[test]
fn messages_from_several_providers_share_one_history() {
    let chat = ChatService::new(capacity(10));
    chat.receive(message("twitch", "a"));
    chat.receive(message("youtube", "b"));
    chat.receive(message("kick", "c"));
    let view = chat.view(usize::MAX);
    assert_eq!(bodies(&view), ["a", "b", "c"]);
    let platforms: Vec<&str> = view
        .entries
        .iter()
        .map(|e| e.message().platform().as_str())
        .collect();
    assert_eq!(platforms, ["twitch", "youtube", "kick"]);
    assert_eq!(view.title, ChatTitle::Global);
}

#[test]
fn the_history_is_bounded() {
    let chat = ChatService::new(capacity(2));
    for body in ["a", "b", "c"] {
        chat.receive(message("twitch", body));
    }
    let view = chat.view(usize::MAX);
    assert_eq!(bodies(&view), ["b", "c"]);
    assert_eq!(view.dropped, 1);
}

#[test]
fn the_view_keeps_the_newest_matches() {
    let chat = ChatService::default();
    for body in ["a", "b", "c"] {
        chat.receive(message("twitch", body));
    }
    assert_eq!(bodies(&chat.view(2)), ["b", "c"]);
}

#[test]
fn the_title_follows_the_platform_filter() {
    let chat = ChatService::default();
    chat.receive(message("twitch", "a"));
    chat.receive(message("youtube", "b"));

    chat.set_platform_filter([PlatformId::new("youtube")]);
    let view = chat.view(usize::MAX);
    assert_eq!(view.title.label(), "YouTube Chat");
    assert_eq!(bodies(&view), ["b"]);

    chat.set_platform_filter([PlatformId::new("youtube"), PlatformId::new("twitch")]);
    assert_eq!(chat.title().label(), GLOBAL_TITLE);

    chat.set_platform_filter([]);
    assert_eq!(chat.title(), ChatTitle::Global);
    assert_eq!(bodies(&chat.view(usize::MAX)), ["a", "b"]);
}

#[test]
fn the_text_filter_applies_to_the_view() {
    let chat = ChatService::default();
    chat.receive(message("twitch", "GG well played"));
    chat.receive(message("youtube", "hello"));
    chat.set_text_filter("gg");
    assert_eq!(bodies(&chat.view(usize::MAX)), ["GG well played"]);
    assert_eq!(chat.filter().query(), "gg");
    chat.set_text_filter("");
    assert_eq!(chat.view(usize::MAX).entries.len(), 2);
}

#[test]
fn the_revision_changes_with_every_change() {
    let chat = ChatService::default();
    let start = chat.revision();
    chat.receive(message("twitch", "a"));
    let after_receive = chat.revision();
    assert_ne!(after_receive, start);
    assert_eq!(chat.view(1).revision, after_receive);
    chat.set_text_filter("x");
    assert_ne!(chat.revision(), after_receive);
}

#[test]
fn outgoing_targets_come_from_the_destinations() {
    let chat = ChatService::default();
    chat.sync_destinations(
        &[
            destination(1, "twitch"),
            destination(2, "youtube"),
            destination(3, "custom"),
        ],
        |platform| platform.as_str() != "custom",
    );
    let targets = chat.targets();
    assert_eq!(targets.len(), 3);
    assert!(targets.iter().all(|choice| !choice.selected));
    assert!(!targets[2].target.can_send);
    assert_eq!(chat.compose("hi"), Err(OutgoingError::NoTarget));

    chat.select_all_targets();
    let message = chat.compose("hi").expect("two targets");
    let ids: Vec<u64> = message
        .targets()
        .iter()
        .map(|t| t.destination.get())
        .collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(
        chat.selected_platforms(),
        [PlatformId::new("twitch"), PlatformId::new("youtube")].into()
    );
}

#[test]
fn a_removed_destination_leaves_the_outgoing_selection() {
    let chat = ChatService::default();
    chat.sync_destinations(
        &[destination(1, "twitch"), destination(2, "youtube")],
        |_| true,
    );
    chat.select_target(DestinationId::from_raw(1))
        .expect("listed");
    chat.select_target(DestinationId::from_raw(2))
        .expect("listed");
    chat.sync_destinations(&[destination(2, "youtube")], |_| true);
    let ids: Vec<u64> = chat
        .compose("hi")
        .expect("one target")
        .targets()
        .iter()
        .map(|t| t.destination.get())
        .collect();
    assert_eq!(ids, [2]);
    chat.deselect_target(DestinationId::from_raw(2));
    assert_eq!(chat.compose("hi"), Err(OutgoingError::NoTarget));
}

#[test]
fn a_reused_destination_identifier_is_not_selected() {
    let chat = ChatService::default();
    chat.sync_destinations(&[destination(1, "twitch")], |_| true);
    chat.select_target(DestinationId::from_raw(1))
        .expect("listed");
    // Removed, then another Twitch channel added under the same id.
    let mut other = destination(1, "twitch");
    other.channel = "another-channel".to_owned();
    chat.sync_destinations(&[other], |_| true);
    assert!(chat.targets().iter().all(|choice| !choice.selected));
    assert_eq!(chat.compose("hi"), Err(OutgoingError::NoTarget));
}

#[test]
fn selecting_an_unknown_or_read_only_target_fails() {
    let chat = ChatService::default();
    chat.sync_destinations(&[destination(1, "twitch")], |_| false);
    assert_eq!(
        chat.select_target(DestinationId::from_raw(1)),
        Err(SelectError::CannotSend)
    );
    assert_eq!(
        chat.select_target(DestinationId::from_raw(7)),
        Err(SelectError::UnknownTarget)
    );
}

#[test]
fn clear_history_empties_the_view() {
    let chat = ChatService::default();
    chat.receive(message("twitch", "a"));
    chat.clear_history();
    assert_eq!(chat.view(usize::MAX).entries.len(), 0);
}

#[test]
fn adapters_on_several_threads_feed_one_history() {
    let chat = Arc::new(ChatService::new(capacity(1000)));
    let handles: Vec<_> = ["twitch", "youtube", "kick"]
        .into_iter()
        .map(|platform| {
            let chat = Arc::clone(&chat);
            thread::spawn(move || {
                for index in 0..100 {
                    chat.receive(message(platform, &index.to_string()));
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("adapter thread");
    }
    let view = chat.view(usize::MAX);
    assert_eq!(view.entries.len(), 300);
    let ids: Vec<u64> = view.entries.iter().map(|e| e.id().get()).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn debug_output_shows_no_content() {
    let chat = ChatService::default();
    chat.receive(message("twitch", "private words"));
    let debug = format!("{chat:?}");
    assert!(!debug.contains("private"), "{debug}");
}

// --- Providers ---------------------------------------------------------

/// What a fake provider's joined channel shares with the test.
#[derive(Default)]
struct FakeChannel {
    sink: Mutex<Option<Arc<dyn ChatSink>>>,
    sent: Mutex<Vec<String>>,
    fail_next_send: AtomicBool,
    dropped: AtomicBool,
}

impl FakeChannel {
    fn deliver(&self, event: ChatEvent) {
        let sink = self.sink.lock().unwrap().clone().expect("joined");
        sink.deliver(event);
    }

    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }
}

struct FakeConnection(Arc<FakeChannel>);

impl ChatConnection for FakeConnection {
    fn send(&mut self, text: &str) -> Result<(), ChatError> {
        if self.0.fail_next_send.swap(false, Ordering::SeqCst) {
            return Err(ChatError::Network);
        }
        self.0.sent.lock().unwrap().push(text.to_owned());
        Ok(())
    }
}

impl Drop for FakeConnection {
    fn drop(&mut self) {
        self.0.dropped.store(true, Ordering::SeqCst);
    }
}

struct FakeProvider {
    platform: &'static str,
    capabilities: ChatCapabilities,
    channel: Arc<FakeChannel>,
    joins: Mutex<u32>,
}

impl FakeProvider {
    fn new(platform: &'static str, capabilities: ChatCapabilities) -> Self {
        Self {
            platform,
            capabilities,
            channel: Arc::default(),
            joins: Mutex::new(0),
        }
    }

    fn writable(platform: &'static str) -> Self {
        Self::new(
            platform,
            ChatCapabilities {
                read: true,
                write: true,
                max_outgoing_chars: 10,
                rate_limit: RateLimit::new(
                    NonZeroU32::new(2).expect("non-zero"),
                    Duration::from_secs(30),
                ),
            },
        )
    }
}

impl ChatProvider for FakeProvider {
    fn platform(&self) -> PlatformId {
        PlatformId::new(self.platform)
    }

    fn capabilities(&self) -> ChatCapabilities {
        self.capabilities
    }

    fn join(
        &self,
        channel: &str,
        sink: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError> {
        if channel.trim().contains(' ') {
            return Err(ChatError::InvalidChannel);
        }
        *self.joins.lock().unwrap() += 1;
        *self.channel.sink.lock().unwrap() = Some(sink);
        Ok(Box::new(FakeConnection(Arc::clone(&self.channel))))
    }
}

fn id(value: &str) -> ProviderId {
    ProviderId::new(value).expect("valid identifier")
}

fn by(platform: &str, user: &str, message_id: &str, body: &str) -> ChatMessage {
    ChatMessage::new(
        PlatformId::new(platform),
        UnixMillis::from_millis(0),
        ChatAuthor::new(user).with_id(id(user)),
        [Segment::Text(body.to_owned())],
    )
    .with_provider_id(id(message_id))
}

fn deleted(view: &ChatView) -> Vec<bool> {
    view.entries
        .iter()
        .map(|e| e.message().is_deleted())
        .collect()
}

#[test]
fn two_providers_merge_into_one_history_and_their_deletions_apply() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    let kick = FakeProvider::writable("kick");
    chat.join(&twitch, "nova").expect("joined");
    chat.join(&kick, "nova").expect("joined");

    twitch
        .channel
        .deliver(ChatEvent::Message(by("twitch", "u1", "m1", "a")));
    kick.channel
        .deliver(ChatEvent::Message(by("kick", "u1", "m1", "b")));
    twitch
        .channel
        .deliver(ChatEvent::Message(by("twitch", "u2", "m2", "c")));
    twitch
        .channel
        .deliver(ChatEvent::Message(by("twitch", "u1", "m3", "d")));
    assert_eq!(bodies(&chat.view(usize::MAX)), ["a", "b", "c", "d"]);

    // A deletion names a message of its own platform only.
    twitch.channel.deliver(ChatEvent::MessageDeleted(id("m1")));
    assert_eq!(deleted(&chat.view(usize::MAX)), [true, false, false, false]);
    twitch.channel.deliver(ChatEvent::UserCleared(id("u1")));
    assert_eq!(deleted(&chat.view(usize::MAX)), [true, false, false, true]);
    twitch.channel.deliver(ChatEvent::ChatCleared);
    assert_eq!(deleted(&chat.view(usize::MAX)), [true, false, true, true]);
}

#[test]
fn a_message_given_again_is_shown_once_and_stays_removed() {
    let chat = Arc::new(ChatService::default());
    let youtube = FakeProvider::writable("youtube");
    let kick = FakeProvider::writable("kick");
    chat.join(&youtube, "nova").expect("joined");
    chat.join(&kick, "nova").expect("joined");
    let give = |message_id: &str, body: &str| {
        let message = by("youtube", "u1", message_id, body);
        youtube.channel.deliver(ChatEvent::Message(message));
    };
    give("m1", "a");
    give("m2", "b");
    youtube.channel.deliver(ChatEvent::MessageDeleted(id("m1")));

    // The adapter connects again and gives what it gave before.
    let before = chat.revision();
    give("m1", "a");
    give("m2", "b");
    assert_eq!(chat.revision(), before, "nothing new to draw");
    give("m3", "c");
    // An identifier belongs to its platform.
    kick.channel
        .deliver(ChatEvent::Message(by("kick", "u1", "m2", "d")));
    // Messages without an identifier cannot be told apart: all are kept.
    for _ in 0..2 {
        youtube
            .channel
            .deliver(ChatEvent::Message(message("youtube", "e")));
    }
    let view = chat.view(usize::MAX);
    assert_eq!(bodies(&view)[1..], ["b", "c", "d", "e", "e"]);
    assert_eq!(deleted(&view), [true, false, false, false, false, false]);
}

#[test]
fn what_a_moderator_removes_leaves_the_alerts_and_the_platforms_other_chats() {
    use openrecord_domain::alert::{AlertEvent, AlertKind};
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::source::AlertWidget;

    let chat = Arc::new(ChatService::default());
    let (nova, luna) = (
        FakeProvider::writable("twitch"),
        FakeProvider::writable("twitch"),
    );
    chat.join(&nova, "nova").expect("joined");
    chat.join(&luna, "luna").expect("joined");
    let alerts = Arc::new(AlertService::new());
    chat.send_alerts_to(Arc::clone(&alerts));
    let widget = alerts.watch(SourceId::from_raw(1), &AlertWidget::default());
    let cheer = |message: &str, author: &str| {
        let kind = AlertKind::Cheer { bits: 5 };
        let at = UnixMillis::from_millis(0);
        ChatEvent::Alert(
            AlertEvent::new(PlatformId::new("twitch"), kind, author, at)
                .with_message("rude words")
                .with_ids(Some(id(message)), Some(id(author))),
        )
    };
    nova.channel.deliver(cheer("m1", "u1"));
    let shown = || widget.shown(Duration::ZERO).map(|(card, _)| card);
    assert_eq!(shown().unwrap().message.as_deref(), Some("rude words"));
    nova.channel.deliver(ChatEvent::MessageDeleted(id("m1")));
    let card = shown().expect("the cheer stays");
    assert!(card.headline.starts_with("u1"), "{}", card.headline);
    assert_eq!(card.message, None);
    nova.channel.deliver(ChatEvent::UserCleared(id("u1")));
    assert_eq!(shown(), None, "a banned viewer's alert ends");

    // Banned from one channel's chat, still in the other's.
    let say = |provider: &FakeProvider, message_id: &str| {
        let message = by("twitch", "u1", message_id, message_id);
        provider.channel.deliver(ChatEvent::Message(message));
    };
    say(&nova, "m2");
    say(&luna, "m3");
    nova.channel.deliver(ChatEvent::UserCleared(id("u1")));
    assert_eq!(deleted(&chat.view(usize::MAX)), [true, false]);
    nova.channel.deliver(ChatEvent::ChatCleared);
    assert_eq!(deleted(&chat.view(usize::MAX)), [true, false]);
    luna.channel.deliver(ChatEvent::ChatCleared);
    assert_eq!(deleted(&chat.view(usize::MAX)), [true, true]);
}

#[test]
fn a_message_from_another_platform_is_dropped() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    twitch
        .channel
        .deliver(ChatEvent::Message(by("kick", "u1", "m1", "a")));
    assert_eq!(chat.view(usize::MAX).entries.len(), 0);
}

#[test]
fn channel_states_follow_the_adapter() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "  NoVa ").expect("joined");
    let view = chat.view(0);
    assert_eq!(view.channels.len(), 1);
    assert_eq!(view.channels[0].channel, "nova");
    assert_eq!(view.channels[0].status, ChatStatus::Connecting);

    let before = chat.revision();
    twitch
        .channel
        .deliver(ChatEvent::Status(ChatStatus::Joined));
    assert_ne!(chat.revision(), before);
    assert_eq!(chat.channels()[0].status, ChatStatus::Joined);
    // The same state again changes nothing.
    let joined = chat.revision();
    twitch
        .channel
        .deliver(ChatEvent::Status(ChatStatus::Joined));
    assert_eq!(chat.revision(), joined);
}

#[test]
fn joining_twice_joins_once_and_leaving_stops_the_events() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    chat.join(&twitch, "NOVA").expect("already joined");
    assert_eq!(*twitch.joins.lock().unwrap(), 1);

    chat.leave(&PlatformId::new("twitch"), "Nova");
    assert!(twitch.channel.dropped.load(Ordering::SeqCst));
    assert_eq!(chat.channels().len(), 0);
    // A late event from the stopped adapter is ignored.
    twitch
        .channel
        .deliver(ChatEvent::Message(by("twitch", "u1", "m1", "late")));
    assert_eq!(chat.view(usize::MAX).entries.len(), 0);
}

#[test]
fn a_refused_channel_name_joins_nothing() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    assert_eq!(
        chat.join(&twitch, "two words"),
        Err(ChatError::InvalidChannel)
    );
    assert_eq!(chat.channels().len(), 0);
}

#[test]
fn dropping_the_service_leaves_every_chat() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    drop(chat);
    assert!(twitch.channel.dropped.load(Ordering::SeqCst));
}

fn twitch_target(chat: &ChatService, channel: &str) {
    let mut target = destination(1, "twitch");
    target.channel = channel.to_owned();
    chat.sync_destinations(&[target], |_| true);
    chat.select_all_targets();
}

#[test]
fn sending_goes_to_the_joined_chat_of_each_selected_target() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    twitch_target(&chat, "Nova");
    let outcomes = chat.send("hello").expect("composed");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].result, Ok(()));
    assert_eq!(twitch.channel.sent(), ["hello"]);
    // Not echoed into the history.
    assert_eq!(chat.view(usize::MAX).entries.len(), 0);
}

#[test]
fn sending_reports_each_target_that_cannot_take_the_message() {
    let chat = Arc::new(ChatService::default());
    let read_only = FakeProvider::new("youtube", ChatCapabilities::read_only());
    chat.join(&read_only, "channel-2").expect("joined");
    chat.sync_destinations(
        &[destination(1, "twitch"), destination(2, "youtube")],
        |_| true,
    );
    chat.select_all_targets();
    let outcomes = chat.send("hi").expect("composed");
    let results: Vec<_> = outcomes.iter().map(|o| o.result).collect();
    assert_eq!(
        results,
        [Err(ChatError::NotJoined), Err(ChatError::ReadOnly)]
    );
    assert_eq!(read_only.channel.sent().len(), 0);
}

#[test]
fn sending_respects_the_provider_length() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    twitch_target(&chat, "nova");
    let outcomes = chat.send("eleven char").expect("composed");
    assert_eq!(outcomes[0].result, Err(ChatError::TooLong { max: 10 }));
    assert_eq!(
        chat.send("   "),
        Err(OutgoingError::Empty),
        "the composer still checks first"
    );
}

#[test]
fn sending_respects_the_provider_rate_limit() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    twitch_target(&chat, "nova");
    let start = Instant::now();
    let at = |secs: u64| start + Duration::from_secs(secs);
    assert_eq!(
        chat.send_at("1", at(0)).expect("composed")[0].result,
        Ok(())
    );
    // A failed send does not count towards the limit.
    twitch.channel.fail_next_send.store(true, Ordering::SeqCst);
    assert_eq!(
        chat.send_at("x", at(1)).expect("composed")[0].result,
        Err(ChatError::Network)
    );
    assert_eq!(
        chat.send_at("2", at(2)).expect("composed")[0].result,
        Ok(())
    );
    let refused = chat.send_at("3", at(10)).expect("composed")[0].result;
    let Err(ChatError::RateLimited { retry_after }) = refused else {
        panic!("expected a rate limit, got {refused:?}");
    };
    // The first message leaves the 30 s window about 20 s later.
    assert!(retry_after <= Duration::from_secs(21) && retry_after >= Duration::from_secs(19));
    assert_eq!(twitch.channel.sent(), ["1", "2"]);
    assert_eq!(
        chat.send_at("4", at(40)).expect("composed")[0].result,
        Ok(())
    );
}

#[test]
fn the_user_and_link_filters_apply_to_the_view() {
    let chat = ChatService::default();
    chat.receive(by("twitch", "Nova", "m1", "see https://example.invalid"));
    chat.receive(by("twitch", "Other", "m2", "plain"));
    chat.receive(by("twitch", "nova", "m3", "plain too"));
    chat.set_user_filter("@nova");
    assert_eq!(
        bodies(&chat.view(usize::MAX)),
        ["see https://example.invalid", "plain too"]
    );
    chat.set_link_filter(LinkFilter::NoLinks);
    assert_eq!(bodies(&chat.view(usize::MAX)), ["plain too"]);
    chat.set_user_filter("");
    chat.set_link_filter(LinkFilter::OnlyLinks);
    assert_eq!(
        bodies(&chat.view(usize::MAX)),
        ["see https://example.invalid"]
    );
}

#[test]
fn lines_are_sanitized_for_drawing() {
    let chat = ChatService::default();
    chat.receive(ChatMessage::new(
        PlatformId::new("twitch"),
        UnixMillis::from_millis(5),
        ChatAuthor::new("\u{202e}evil\nname"),
        [
            Segment::Text("a\u{1b}[2J\r\nb ".to_owned()),
            Segment::Emote {
                code: "Kap\u{202e}pa".to_owned(),
                image: None,
            },
        ],
    ));
    chat.receive(by("twitch", "u1", "m1", "gone"));
    chat.receive(by(
        "twitch",
        "u1",
        "m2",
        &"x".repeat(DISPLAY_MESSAGE_CHARS + 5),
    ));
    chat.apply(
        &ChannelKey::new(PlatformId::new("twitch"), "nova"),
        ChatEvent::MessageDeleted(id("m1")),
    );
    let lines = chat.view(usize::MAX).lines();
    assert_eq!(lines[0].author, "evil name");
    assert_eq!(lines[0].sent_at, UnixMillis::from_millis(5));
    assert_eq!(
        lines[0].segments,
        [
            Segment::Text("a[2J b ".to_owned()),
            Segment::Emote {
                code: "Kappa".to_owned(),
                image: None
            }
        ]
    );
    assert!(!lines[0].truncated);
    assert!(lines[1].deleted && lines[1].segments.is_empty());
    let long = &lines[2];
    assert!(long.truncated);
    assert_eq!(
        long.segments[0].as_text().chars().count(),
        DISPLAY_MESSAGE_CHARS
    );
    assert!(long.segments[0].as_text().ends_with('\u{2026}'));
    let debug = format!("{lines:?}");
    assert!(!debug.contains("evil") && !debug.contains("Kap"), "{debug}");
}

#[test]
fn a_joined_writable_chat_makes_its_destination_a_target_that_can_send() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    let youtube = FakeProvider::new("youtube", ChatCapabilities::read_only());
    chat.join(&twitch, "channel-1").expect("joined");
    chat.join(&youtube, "channel-2").expect("joined");
    let destinations = [
        destination(1, "twitch"),
        destination(2, "youtube"),
        destination(3, "kick"),
    ];
    chat.sync_joined_destinations(&destinations);
    let can_send: Vec<bool> = chat.targets().iter().map(|t| t.target.can_send).collect();
    assert_eq!(can_send, [true, false, false]);
    // Listing the same targets again changes nothing, the revision
    // included, so a view can list them each time it refreshes.
    let revision = chat.revision();
    chat.sync_joined_destinations(&destinations);
    assert_eq!(chat.revision(), revision);
    chat.select_all_targets();
    assert_eq!(chat.selected_platforms().len(), 1);
}

#[test]
fn a_widget_draws_the_newest_messages_it_accepts_whatever_the_panel_shows() {
    use openrecord_domain::source::ChatWidget;

    let chat = ChatService::default();
    let at = |ms: i64, platform: &str, body: &str| {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(ms),
            ChatAuthor::new("viewer\u{202E}").with_color(0x00FF_8800),
            [Segment::Text(body.to_owned())],
        )
    };
    chat.receive(at(1_000, "twitch", "one"));
    chat.receive(at(2_000, "youtube", "two"));
    chat.receive(at(3_000, "twitch", "three\u{7}"));
    // The panel's filter does not reach the widget.
    chat.set_text_filter("nothing matches");
    let widget = ChatWidget {
        max_messages: 2,
        lifetime_secs: Some(10),
        ..ChatWidget::default()
    };
    let drawn = chat.widget_lines(&widget, UnixMillis::from_millis(5_000));
    let texts: Vec<&str> = drawn
        .lines
        .iter()
        .map(|line| line.segments[0].as_text())
        .collect();
    assert_eq!(texts, ["two", "three"], "control characters dropped");
    assert_eq!(drawn.lines[0].author, "viewer", "bidi override dropped");
    assert_eq!(drawn.lines[0].author_rgb, Some(0x00FF_8800));
    assert_eq!(drawn.revision, chat.revision());
    assert_eq!(drawn.redraw_at, Some(UnixMillis::from_millis(12_000)));
    // Past the lifetime, the messages leave.
    let later = chat.widget_lines(&widget, UnixMillis::from_millis(12_500));
    assert_eq!(later.lines.len(), 1);
    assert_eq!(later.redraw_at, Some(UnixMillis::from_millis(13_000)));
}

#[test]
fn a_providers_alerts_reach_the_alert_widgets_and_not_the_history() {
    use openrecord_domain::alert::{AlertEvent, AlertKind};
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::source::AlertWidget;

    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "nova").expect("joined");
    let raid = |platform: &str| {
        ChatEvent::Alert(AlertEvent::new(
            PlatformId::new(platform),
            AlertKind::Raid { viewers: 3 },
            "orion",
            UnixMillis::from_millis(0),
        ))
    };
    // Before any alert service: dropped.
    twitch.channel.deliver(raid("twitch"));

    let alerts = Arc::new(AlertService::new());
    chat.send_alerts_to(Arc::clone(&alerts));
    let widget = alerts.watch(SourceId::from_raw(1), &AlertWidget::default());
    let revision = chat.revision();
    twitch.channel.deliver(raid("kick"));
    assert!(widget.shown(Duration::ZERO).is_none(), "another platform's");
    twitch.channel.deliver(raid("twitch"));
    let (card, _) = widget.shown(Duration::ZERO).expect("the raid");
    assert!(card.headline.contains("orion"), "{}", card.headline);
    assert_eq!(chat.view(usize::MAX).entries.len(), 0);
    assert_eq!(chat.revision(), revision, "the panel has nothing to redraw");
}

#[test]
fn a_message_that_did_not_reach_the_chat_is_told_until_the_next_one() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    chat.join(&twitch, "channel-1").expect("joined");
    chat.sync_joined_destinations(&[destination(1, "twitch")]);
    chat.select_all_targets();
    chat.send_at("one", Instant::now()).expect("sent");
    assert_eq!(chat.channels()[0].not_sent, None);
    let revision = chat.revision();
    twitch
        .channel
        .deliver(ChatEvent::NotSent(ChatError::Refused));
    assert_eq!(chat.channels()[0].not_sent, Some(ChatError::Refused));
    assert_ne!(chat.revision(), revision);
    chat.send_at("two", Instant::now()).expect("sent");
    assert_eq!(chat.channels()[0].not_sent, None);
}

#[test]
fn a_chat_whose_sign_in_stopped_working_takes_no_message_until_joined_anew() {
    let chat = Arc::new(ChatService::default());
    let twitch = FakeProvider::writable("twitch");
    let nova = [destination(1, "twitch")];
    chat.join(&twitch, "channel-1").expect("joined");
    let can_send = || {
        chat.sync_joined_destinations(&nova);
        chat.targets()[0].target.can_send
    };
    twitch.channel.deliver(ChatEvent::SignedIn(true));
    assert!(can_send() && !chat.channels()[0].signed_out);
    let revision = chat.revision();
    twitch.channel.deliver(ChatEvent::SignedIn(false));
    assert_ne!(chat.revision(), revision, "the panel says so");
    assert!(chat.channels()[0].signed_out && !can_send());
    // It works again after a reconnection.
    twitch.channel.deliver(ChatEvent::SignedIn(true));
    assert!(can_send());
    // Or once the user signed in and opened the chat again.
    twitch.channel.deliver(ChatEvent::SignedIn(false));
    chat.join(&twitch, "channel-1").expect("joined anew");
    assert_eq!(*twitch.joins.lock().unwrap(), 2);
    assert!(!chat.channels()[0].signed_out && can_send());
}

#[test]
fn a_chat_is_joined_anew_when_what_it_allows_changed() {
    let chat = Arc::new(ChatService::default());
    let reads = FakeProvider::new("twitch", ChatCapabilities::read_only());
    chat.join(&reads, "nova").expect("joined");
    chat.join(&reads, "nova").expect("joined already");
    assert_eq!(*reads.joins.lock().unwrap(), 1);
    // An account was linked meanwhile: the chat can be written to.
    let writes = FakeProvider::writable("twitch");
    chat.join(&writes, "nova").expect("joined anew");
    assert_eq!(*writes.joins.lock().unwrap(), 1);
    assert_eq!(chat.channels().len(), 1);
    assert!(chat.channels()[0].readable);
    let mut nova = destination(1, "twitch");
    nova.channel = "nova".to_owned();
    chat.sync_joined_destinations(&[nova]);
    assert!(chat.targets()[0].target.can_send);
}
