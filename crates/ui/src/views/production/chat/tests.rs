//! The chat panel in a headless window (ADR-0232): messages of several
//! platforms with their badges, a removed message, the platform filter
//! and the title it gives, new messages read while open, the bounded
//! list, the destination selector and the rate limit, and pin and hide.

use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemoryDestinationRepository;
use openrecord_application::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSink, LocalClock,
};
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::exposure::{
    Exposure, ExposureTracker, ManualExposureTracker, NativeWindow, UnknownExposure,
};
use openrecord_application::services::chat::ChatService;
use openrecord_domain::chat::{
    ChatAuthor, ChatMessage, ProviderId, RateLimit, Segment, UnixMillis,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};

use super::model::MAX_SHOWN;
use super::{ChatPanel, POLL};
use crate::exposure::TestNativeWindow;
use crate::locale::Language;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::px;
use crate::views::production::actions::{CHAT, PERFORMANCE};
use crate::views::production::surfaces::Drawer;
use crate::views::production::ProductionView;

const FRAME: Duration = Duration::from_micros(16_667);

/// Times are drawn in UTC, said as a known zone.
struct UtcClock;

impl LocalClock for UtcClock {
    fn utc_offset_minutes(&self, _: UnixMillis) -> Option<i32> {
        Some(0)
    }
}

/// A chat that takes what is sent, one message every 30 seconds.
#[derive(Default)]
struct Channel {
    sink: Mutex<Option<Arc<dyn ChatSink>>>,
    sent: Mutex<Vec<String>>,
}

impl Channel {
    fn deliver(&self, event: ChatEvent) {
        let sink = self.sink.lock().unwrap().clone().expect("joined");
        sink.deliver(event);
    }
}

struct Connection(Arc<Channel>);

impl ChatConnection for Connection {
    fn send(&mut self, text: &str) -> Result<(), ChatError> {
        self.0.sent.lock().unwrap().push(text.to_owned());
        Ok(())
    }
}

struct Provider(Arc<Channel>);

impl ChatProvider for Provider {
    fn platform(&self) -> PlatformId {
        PlatformId::new("twitch")
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities {
            read: true,
            write: true,
            max_outgoing_chars: 500,
            rate_limit: RateLimit::new(NonZeroU32::MIN, Duration::from_secs(30)),
        }
    }

    fn join(&self, _: &str, sink: Arc<dyn ChatSink>) -> Result<Box<dyn ChatConnection>, ChatError> {
        *self.0.sink.lock().unwrap() = Some(sink);
        Ok(Box::new(Connection(Arc::clone(&self.0))))
    }
}

fn message(platform: &str, id: &str, body: &str) -> ChatMessage {
    ChatMessage::new(
        PlatformId::new(platform),
        UnixMillis::from_millis(1_797_923_130_000),
        ChatAuthor::new("nova"),
        [Segment::Text(body.to_owned())],
    )
    .with_provider_id(ProviderId::new(id).expect("an identifier"))
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    chat: Arc<ChatService>,
    channel: Arc<Channel>,
}

/// Production over a chat that joined Twitch's `nova`, with `nova` as a
/// destination.
fn open() -> Rig {
    open_tracked(Arc::new(UnknownExposure))
}

/// The same, `exposure` telling what other windows cover.
fn open_tracked(exposure: Arc<dyn ExposureTracker>) -> Rig {
    let chat = Arc::new(ChatService::new(NonZeroUsize::new(1000).unwrap()));
    let channel = Arc::new(Channel::default());
    chat.join(&Provider(Arc::clone(&channel)), "nova")
        .expect("joined");
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    destinations
        .upsert(Destination {
            id: DestinationId::from_raw(1),
            platform: PlatformId::new("twitch"),
            channel: "nova".into(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        })
        .unwrap();
    let mut app = TestAppContext::single();
    let base = UiServices::in_memory();
    app.set_global(UiServices {
        chat: Arc::clone(&chat),
        local_clock: Arc::new(UtcClock),
        destinations,
        exposure,
        ..base
    });
    app.set_global(TestNativeWindow(NativeWindow::from_raw(0x2a)));
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 3);
    Rig {
        cx,
        view,
        chat,
        channel,
    }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Let one poll of the panel go by.
fn poll(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
    frames(cx, 2);
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 2);
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    frames(cx, 2);
}

fn panel(rig: &mut Rig) -> Entity<ChatPanel> {
    rig.view.read_with(&rig.cx, |view, _| view.chat.clone())
}

fn open_chat(rig: &mut Rig) {
    crate::test_keys::press(&mut rig.cx, CHAT.keys);
    frames(&mut rig.cx, 3);
    assert!(is_open(rig, Drawer::Chat), "the shortcut opens the chat");
}

fn is_open(rig: &Rig, drawer: Drawer) -> bool {
    rig.view
        .read_with(&rig.cx, |view, _| view.surfaces.is_open(drawer))
}

fn title(rig: &mut Rig) -> String {
    let panel = panel(rig);
    panel.read_with(&rig.cx, |panel, _| panel.title(Language::English))
}

#[test]
fn messages_of_every_platform_are_listed_with_a_removed_one_said_removed() {
    let mut rig = open();
    rig.channel
        .deliver(ChatEvent::Message(message("twitch", "a", "first")));
    rig.chat.receive(message("youtube", "b", "second"));
    rig.channel.deliver(ChatEvent::MessageDeleted(
        ProviderId::new("a").expect("an identifier"),
    ));
    open_chat(&mut rig);
    assert!(rig.cx.debug_bounds("chat-drawer").is_some());
    let panel = panel(&mut rig);
    let rows = panel.read_with(&rig.cx, |panel, _| panel.rows().to_vec());
    assert_eq!(rows.len(), 2);
    assert!(rows[0].removed);
    assert!(rows[0].segments.is_empty(), "nothing of it is kept");
    assert_eq!(rows[0].platform_name, "Twitch");
    assert_eq!(rows[1].platform_name, "YouTube");
    assert_eq!(rows[1].time, "07:05");
    assert_eq!(rows[1].label, "nova on YouTube at 07:05: second");
    assert!(rig.cx.debug_bounds("chat-row-0").is_some());
    assert!(rig.cx.debug_bounds("chat-row-1").is_some());
    assert_eq!(title(&mut rig), "Chat Global");
}

#[test]
fn a_short_message_with_an_emote_stays_on_one_line() {
    let mut rig = open();
    rig.chat.receive(ChatMessage::new(
        PlatformId::new("twitch"),
        UnixMillis::from_millis(0),
        ChatAuthor::new("nova"),
        [
            Segment::Text("gg ".into()),
            Segment::Emote {
                code: "Kappa".into(),
                image: None,
            },
            Segment::Text(" well played".into()),
        ],
    ));
    rig.chat.receive(message("twitch", "b", "gg"));
    open_chat(&mut rig);
    let with_emote = rig.cx.debug_bounds("chat-row-0").expect("drawn");
    let plain = rig.cx.debug_bounds("chat-row-1").expect("drawn");
    assert_eq!(
        with_emote.size.height, plain.size.height,
        "text and emote share one line"
    );
}

#[test]
fn new_messages_scroll_to_the_bottom_unless_the_list_was_scrolled_up() {
    let mut rig = open();
    for n in 0..80 {
        rig.chat
            .receive(message("twitch", &format!("m{n}"), &format!("message {n}")));
    }
    open_chat(&mut rig);
    poll(&mut rig.cx);
    let panel = panel(&mut rig);
    let scroll = panel.read_with(&rig.cx, |panel, _| panel.scroll.clone());
    let max = scroll.max_offset().y;
    assert!(max > px(0.0), "the list scrolls");
    assert_eq!(-scroll.offset().y, max, "opened at the bottom");
    // Scrolled up, a new message leaves the list where it is.
    scroll.set_offset(gpui::point(px(0.0), px(0.0)));
    rig.chat.receive(message("twitch", "late", "late"));
    poll(&mut rig.cx);
    assert_eq!(scroll.offset().y, px(0.0), "kept where the user scrolled");
    assert!(rig.cx.debug_bounds("chat-newest").is_some());
    // Back at the bottom, the next one scrolls it.
    scroll.scroll_to_bottom();
    frames(&mut rig.cx, 2);
    rig.chat.receive(message("twitch", "later", "later"));
    poll(&mut rig.cx);
    assert_eq!(-scroll.offset().y, scroll.max_offset().y);
}

#[test]
fn a_covered_chat_rests_and_shows_what_came_as_soon_as_it_is_seen() {
    let tracker = Arc::new(ManualExposureTracker::new(Exposure::Visible));
    let mut rig = open_tracked(Arc::clone(&tracker) as _);
    for n in 0..80 {
        rig.chat
            .receive(message("twitch", &format!("m{n}"), &format!("message {n}")));
    }
    open_chat(&mut rig);
    poll(&mut rig.cx);
    let panel = panel(&mut rig);
    let state = |rig: &Rig| {
        panel.read_with(&rig.cx, |panel, _| {
            (panel.rows().len(), panel.unread, panel.polling)
        })
    };
    assert_eq!(state(&rig), (80, 0, true));

    // At the bottom: covered, it asks nothing; seen, it follows the newest.
    tracker.set(Exposure::Covered);
    poll(&mut rig.cx);
    rig.chat.receive(message("twitch", "a", "while covered"));
    poll(&mut rig.cx);
    assert_eq!(state(&rig), (80, 0, false));
    tracker.set(Exposure::Visible);
    frames(&mut rig.cx, 2);
    assert_eq!(state(&rig), (81, 0, true), "without waiting for a poll");
    let scroll = panel.read_with(&rig.cx, |panel, _| panel.scroll.clone());
    assert_eq!(-scroll.offset().y, scroll.max_offset().y);

    // Reading back: the list stays, and what came is counted.
    scroll.set_offset(gpui::point(px(0.0), px(-40.0)));
    tracker.set(Exposure::Covered);
    poll(&mut rig.cx);
    for id in ["b", "c", "d"] {
        rig.chat.receive(message("twitch", id, "while covered"));
    }
    poll(&mut rig.cx);
    tracker.set(Exposure::Visible);
    frames(&mut rig.cx, 2);
    assert_eq!(state(&rig), (84, 3, true));
    assert_eq!(scroll.offset().y, px(-40.0));
    // And it goes on.
    rig.chat.receive(message("twitch", "e", "seen"));
    poll(&mut rig.cx);
    assert_eq!(state(&rig), (85, 4, true));
}

/// A full list drops no row under a reader, applies what a moderator
/// removes, and catches up at the bottom or with the button.
#[test]
fn what_is_read_back_stays_while_a_fast_chat_goes_on() {
    let mut rig = open();
    let say = |chat: &ChatService, n: usize| {
        chat.receive(message("twitch", &format!("m{n}"), &format!("message {n}")));
    };
    for n in 0..MAX_SHOWN {
        say(&rig.chat, n);
    }
    open_chat(&mut rig);
    poll(&mut rig.cx);
    let panel = panel(&mut rig);
    let listed = |rig: &Rig| {
        panel.read_with(&rig.cx, |panel, _| {
            let said = |row: Option<&super::model::ChatRow>| {
                row.and_then(|row| row.segments.first().map(|s| s.as_text().to_owned()))
            };
            let rows = panel.rows();
            (
                said(rows.first()),
                said(rows.last()),
                rows.len(),
                panel.unread,
            )
        })
    };
    let words = |n: usize| Some(format!("message {n}"));
    let scroll = panel.read_with(&rig.cx, |panel, _| panel.scroll.clone());
    scroll.set_offset(gpui::point(px(0.0), px(-40.0)));
    for n in MAX_SHOWN..MAX_SHOWN + 30 {
        say(&rig.chat, n);
    }
    poll(&mut rig.cx);
    let last = MAX_SHOWN + 29;
    assert_eq!(listed(&rig), (words(0), words(last), last + 1, 30));
    assert_eq!(scroll.offset().y, px(-40.0));
    rig.channel.deliver(ChatEvent::MessageDeleted(
        ProviderId::new("m0").expect("an identifier"),
    ));
    poll(&mut rig.cx);
    assert!(panel.read_with(&rig.cx, |panel, _| panel.rows()[0].removed));

    // Scrolled down again: the newest ones, as before.
    scroll.set_offset(gpui::point(px(0.0), -scroll.max_offset().y));
    poll(&mut rig.cx);
    let first = last + 1 - MAX_SHOWN;
    assert_eq!(listed(&rig), (words(first), words(last), MAX_SHOWN, 0));

    // More than the list takes came: the button goes past them.
    scroll.set_offset(gpui::point(px(0.0), px(0.0)));
    let last = last + 3 * MAX_SHOWN;
    for n in last + 1 - 3 * MAX_SHOWN..=last {
        say(&rig.chat, n);
    }
    poll(&mut rig.cx);
    let (oldest, _, rows, unread) = listed(&rig);
    assert_eq!((oldest, rows), (words(first), super::MAX_READING));
    assert_eq!(unread, 3 * MAX_SHOWN);
    click(&mut rig.cx, "chat-newest");
    let first = last + 1 - MAX_SHOWN;
    assert_eq!(listed(&rig), (words(first), words(last), MAX_SHOWN, 0));
    assert_eq!(-scroll.offset().y, scroll.max_offset().y);
    assert!(rig.cx.debug_bounds("chat-newest").is_none());
}

/// A word without a space wraps inside its row, and pushes nothing out.
#[test]
fn a_very_long_message_stays_inside_the_panel() {
    let mut rig = open();
    rig.chat
        .receive(message("twitch", "a", &"\u{1F600}W".repeat(250)));
    rig.chat
        .receive(message("twitch", "b", &"many words ".repeat(45)));
    rig.chat.receive(message("twitch", "c", "short"));
    open_chat(&mut rig);
    let list = rig.cx.debug_bounds("chat-messages").expect("the list");
    let short = rig.cx.debug_bounds("chat-row-2").expect("drawn");
    for row in ["chat-row-0", "chat-row-1"] {
        let row = rig.cx.debug_bounds(row).expect("drawn");
        assert!(row.right() <= list.right(), "{row:?} in {list:?}");
        assert!(row.size.height > short.size.height * 3.0, "{row:?} wraps");
    }
}

/// The platform refuses a message after the panel said it was sent, and
/// the account's sign-in stops working: both are said, and the chat is
/// joined again with the button.
#[test]
fn a_refused_message_and_a_lost_sign_in_are_said() {
    let mut rig = open();
    open_chat(&mut rig);
    let panel = panel(&mut rig);
    click(&mut rig.cx, "chat-target-0");
    let field = panel.read_with(&rig.cx, |panel, _| panel.message.clone());
    rig.cx
        .update(|_, cx| field.update(cx, |field, cx| field.set_text("hello", cx)));
    click(&mut rig.cx, "chat-send");
    assert!(panel.read_with(&rig.cx, |panel, _| panel.outcome().is_some()));
    rig.channel.deliver(ChatEvent::NotSent(ChatError::Refused));
    poll(&mut rig.cx);
    let (outcome, failures) = panel.read_with(&rig.cx, |panel, _| {
        (panel.outcome().cloned(), panel.failures.clone())
    });
    assert_eq!(outcome, None, "not sent after all");
    assert_eq!(failures.len(), 1);
    assert!(rig.cx.debug_bounds("chat-retry").is_none());

    rig.channel.deliver(ChatEvent::SignedIn(false));
    poll(&mut rig.cx);
    assert!(rig.cx.debug_bounds("chat-failure-0").is_some());
    assert!(rig.cx.debug_bounds("chat-retry").is_some());
    let targets = panel.read_with(&rig.cx, |panel, _| panel.targets().to_vec());
    assert!(!targets[0].can_send && !targets[0].selected);
}

#[test]
fn choosing_exactly_one_platform_names_the_chat_after_it() {
    let mut rig = open();
    rig.chat.receive(message("twitch", "a", "first"));
    rig.chat.receive(message("youtube", "b", "second"));
    open_chat(&mut rig);
    // The chips list Twitch then YouTube, by name.
    click(&mut rig.cx, "chat-platform-1");
    assert_eq!(title(&mut rig), "YouTube Chat");
    let panel = panel(&mut rig);
    let rows = panel.read_with(&rig.cx, |panel, _| panel.rows().to_vec());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].platform_name, "YouTube");
    // Two platforms: the global title again.
    click(&mut rig.cx, "chat-platform-0");
    assert_eq!(title(&mut rig), "Chat Global");
    click(&mut rig.cx, "chat-platform-all");
    assert_eq!(panel.read_with(&rig.cx, |panel, _| panel.rows().len()), 2);
}

#[test]
fn messages_arriving_while_open_are_listed_and_the_list_is_bounded() {
    let mut rig = open();
    open_chat(&mut rig);
    let panel = panel(&mut rig);
    assert_eq!(panel.read_with(&rig.cx, |panel, _| panel.rows().len()), 0);
    rig.channel
        .deliver(ChatEvent::Message(message("twitch", "a", "hello")));
    poll(&mut rig.cx);
    assert_eq!(panel.read_with(&rig.cx, |panel, _| panel.rows().len()), 1);
    for n in 0..MAX_SHOWN + 50 {
        rig.chat
            .receive(message("twitch", &format!("m{n}"), &format!("message {n}")));
    }
    poll(&mut rig.cx);
    assert_eq!(
        panel.read_with(&rig.cx, |panel, _| panel.rows().len()),
        MAX_SHOWN
    );
}

#[test]
fn a_message_goes_to_the_chosen_channel_under_its_rate_limit() {
    let mut rig = open();
    open_chat(&mut rig);
    let panel = panel(&mut rig);
    let targets = panel.read_with(&rig.cx, |panel, _| panel.targets().to_vec());
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].label, "Twitch · nova");
    assert!(targets[0].can_send && !targets[0].selected);
    // Nothing chosen yet.
    click(&mut rig.cx, "chat-send");
    assert_eq!(
        panel.read_with(&rig.cx, |panel, _| panel.outcome().cloned()),
        Some((vec!["Write a message first.".to_owned()], false))
    );
    click(&mut rig.cx, "chat-target-0");
    assert!(panel.read_with(&rig.cx, |panel, _| panel.targets()[0].selected));
    let message = panel.read_with(&rig.cx, |panel, _| panel.message.clone());
    rig.cx
        .update(|_, cx| message.update(cx, |field, cx| field.set_text("hello", cx)));
    click(&mut rig.cx, "chat-send");
    assert_eq!(*rig.channel.sent.lock().unwrap(), ["hello"]);
    assert_eq!(
        panel.read_with(&rig.cx, |panel, _| panel.outcome().cloned()),
        Some((vec!["Sent to every chosen channel.".to_owned()], true))
    );
    assert!(
        rig.cx.read(|cx| message.read(cx).text().is_empty()),
        "the field is emptied"
    );
    assert!(rig.cx.debug_bounds("chat-outcome").is_some());
    // A second message within 30 seconds waits.
    rig.cx
        .update(|_, cx| message.update(cx, |field, cx| field.set_text("again", cx)));
    click(&mut rig.cx, "chat-send");
    assert_eq!(rig.channel.sent.lock().unwrap().len(), 1);
    let (lines, ok) = panel
        .read_with(&rig.cx, |panel, _| panel.outcome().cloned())
        .expect("said");
    assert!(!ok);
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].starts_with("Twitch · nova: Too many messages: wait "),
        "{lines:?}"
    );
    assert!(
        rig.cx.read(|cx| message.read(cx).text() == "again"),
        "kept to send later"
    );
}

#[test]
fn a_pinned_chat_stays_open_beside_another_drawer_until_hidden() {
    let mut rig = open();
    open_chat(&mut rig);
    click(&mut rig.cx, "chat-pin");
    rig.cx.simulate_keystrokes(PERFORMANCE.keys);
    frames(&mut rig.cx, 3);
    assert!(is_open(&rig, Drawer::Chat) && is_open(&rig, Drawer::Performance));
    let chat = rig.cx.debug_bounds("chat-drawer").expect("chat drawn");
    let performance = rig
        .cx
        .debug_bounds("performance-drawer")
        .expect("performance drawn");
    assert!(
        chat.bottom() <= performance.top(),
        "{chat:?} over {performance:?}"
    );
    // Escape closes the other drawer, not the pinned chat.
    press(&mut rig.cx, "escape");
    assert!(!is_open(&rig, Drawer::Performance));
    assert!(is_open(&rig, Drawer::Chat));
    press(&mut rig.cx, "escape");
    assert!(is_open(&rig, Drawer::Chat), "still pinned");
    // Hiding it unpins it.
    click(&mut rig.cx, "chat-hide");
    assert!(!is_open(&rig, Drawer::Chat));
    assert!(rig.cx.debug_bounds("chat-drawer").is_none());
    open_chat(&mut rig);
    assert!(!rig
        .view
        .read_with(&rig.cx, |view, _| view.surfaces.is_chat_pinned()));
}

#[test]
fn the_empty_chat_says_whether_a_chat_is_connected() {
    let mut rig = open();
    rig.chat.leave_all();
    open_chat(&mut rig);
    let panel = panel(&mut rig);
    assert_eq!(
        panel.read_with(&rig.cx, |panel, _| panel.empty.map(|(title, _)| title)),
        Some("No chat is connected")
    );
}

#[path = "compose_tests.rs"]
mod compose;
#[path = "join_tests.rs"]
mod join;

/// The chat has the width of its rail, which the bar beside the rail
/// resizes; the width is part of the saved layout.
#[test]
fn dragging_the_rails_edge_resizes_the_chat() {
    let mut rig = open();
    open_chat(&mut rig);
    let drawer = |cx: &mut VisualTestContext| cx.debug_bounds("chat-drawer").expect("the chat");
    let before = drawer(&mut rig.cx);
    // Half the gap left of the drawer, at its middle: on the bar.
    let bar = gpui::point(before.left() - px(5.0), before.center().y);
    let to = gpui::point(bar.x - px(80.0), bar.y);
    let none = Modifiers::none();
    rig.cx
        .simulate_mouse_down(bar, gpui::MouseButton::Left, none);
    frames(&mut rig.cx, 1);
    for x in [bar.x - px(40.0), to.x] {
        let at = gpui::point(x, bar.y);
        rig.cx
            .simulate_mouse_move(at, gpui::MouseButton::Left, none);
        frames(&mut rig.cx, 1);
    }
    rig.cx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
    frames(&mut rig.cx, 2);
    let after = drawer(&mut rig.cx);
    // Up to the widest the rail may be here.
    let wider = f32::from(after.size.width - before.size.width);
    assert!((20.0..=80.5).contains(&wider), "wider by {wider}");
    assert_eq!(after.right(), before.right());
}
