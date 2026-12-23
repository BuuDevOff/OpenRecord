//! The chat joins the destinations' chats only when the user opens it
//! (ADR-0255): building and drawing Production joins nothing, opening the
//! chat joins each enabled destination of a provider's platform once, and
//! a destination added later is joined at the next opening.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use openrecord_application::ports::chat::ChatStatus;

use super::*;

/// A read-only provider that counts its joins and leaves; its chats
/// answer "joined" at once, or give up while `untrusted`.
#[derive(Default)]
struct Counting {
    joins: AtomicUsize,
    untrusted: AtomicBool,
    open: Arc<AtomicUsize>,
}

struct Counted(Arc<AtomicUsize>);

impl ChatConnection for Counted {
    fn send(&mut self, _: &str) -> Result<(), ChatError> {
        Err(ChatError::ReadOnly)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl ChatProvider for Counting {
    fn platform(&self) -> PlatformId {
        PlatformId::new("twitch")
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities::read_only()
    }

    fn join(&self, _: &str, sink: Arc<dyn ChatSink>) -> Result<Box<dyn ChatConnection>, ChatError> {
        self.joins.fetch_add(1, Ordering::SeqCst);
        self.open.fetch_add(1, Ordering::SeqCst);
        sink.deliver(ChatEvent::Status(
            if self.untrusted.load(Ordering::SeqCst) {
                ChatStatus::Failed(ChatError::Certificate)
            } else {
                ChatStatus::Joined
            },
        ));
        Ok(Box::new(Counted(Arc::clone(&self.open))))
    }
}

struct JoinRig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    chat: Arc<ChatService>,
    provider: Arc<Counting>,
    destinations: Arc<InMemoryDestinationRepository>,
}

fn twitch(id: u64, channel: &str, enabled: bool) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: channel.into(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled,
    }
}

/// Production with the counting provider and two Twitch destinations,
/// one of them turned off, drawn for a few frames.
fn build() -> JoinRig {
    let chat = Arc::new(ChatService::new(NonZeroUsize::new(1000).unwrap()));
    let provider = Arc::new(Counting::default());
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    destinations.upsert(twitch(1, "nova", true)).unwrap();
    destinations.upsert(twitch(2, "luna", false)).unwrap();
    let mut app = TestAppContext::single();
    let base = UiServices::in_memory();
    app.set_global(UiServices {
        chat: Arc::clone(&chat),
        chat_providers: vec![Arc::clone(&provider) as Arc<dyn ChatProvider>],
        local_clock: Arc::new(UtcClock),
        destinations: Arc::clone(&destinations) as _,
        ..base
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 3);
    JoinRig {
        cx,
        view,
        chat,
        provider,
        destinations,
    }
}

fn toggle_chat(rig: &mut JoinRig) {
    rig.cx.simulate_keystrokes(CHAT.keys);
    frames(&mut rig.cx, 3);
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 2);
}

fn chat_is_open(rig: &JoinRig) -> bool {
    rig.view
        .read_with(&rig.cx, |view, _| view.surfaces.is_open(Drawer::Chat))
}

fn joins(rig: &JoinRig) -> usize {
    rig.provider.joins.load(Ordering::SeqCst)
}

#[test]
fn nothing_is_joined_until_the_chat_is_opened() {
    let mut rig = build();
    // Polls and frames go by: still nothing joined.
    poll(&mut rig.cx);
    assert!(!chat_is_open(&rig));
    assert_eq!(joins(&rig), 0, "building Production joins no chat");
    assert_eq!(rig.chat.channels().len(), 0);

    toggle_chat(&mut rig);
    assert!(chat_is_open(&rig));
    assert_eq!(joins(&rig), 1, "only the enabled destination is joined");
    let channels = rig.chat.channels();
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].status, ChatStatus::Joined);
}

#[test]
fn opening_again_joins_no_chat_twice_and_picks_up_a_new_destination() {
    let mut rig = build();
    toggle_chat(&mut rig);
    toggle_chat(&mut rig);
    assert!(!chat_is_open(&rig));
    toggle_chat(&mut rig);
    assert_eq!(joins(&rig), 1, "an open chat is not joined again");

    rig.destinations.upsert(twitch(3, "sol", true)).unwrap();
    toggle_chat(&mut rig);
    toggle_chat(&mut rig);
    assert_eq!(joins(&rig), 2);
    assert_eq!(rig.provider.open.load(Ordering::SeqCst), 2);
}

#[test]
fn a_destination_turned_off_has_its_chat_left_at_the_next_opening() {
    let mut rig = build();
    toggle_chat(&mut rig);
    assert_eq!(rig.provider.open.load(Ordering::SeqCst), 1);
    rig.destinations.upsert(twitch(1, "nova", false)).unwrap();
    toggle_chat(&mut rig);
    toggle_chat(&mut rig);
    assert_eq!(rig.provider.open.load(Ordering::SeqCst), 0);
    assert_eq!(rig.chat.channels().len(), 0);
}

#[test]
fn a_chat_that_gave_up_says_why_and_is_joined_at_the_next_opening() {
    let mut rig = build();
    rig.provider.untrusted.store(true, Ordering::SeqCst);
    toggle_chat(&mut rig);
    assert_eq!(joins(&rig), 1);
    assert!(rig.cx.debug_bounds("chat-failure-0").is_some());

    // Opened again, or asked to try again, it is joined again.
    toggle_chat(&mut rig);
    toggle_chat(&mut rig);
    assert_eq!(joins(&rig), 2);
    assert!(rig.cx.debug_bounds("chat-failure-0").is_some());
    rig.provider.untrusted.store(false, Ordering::SeqCst);
    click(&mut rig.cx, "chat-retry");
    poll(&mut rig.cx);
    assert_eq!(joins(&rig), 3);
    assert!(rig.cx.debug_bounds("chat-retry").is_none());
    assert_eq!(rig.provider.open.load(Ordering::SeqCst), 1);
    assert_eq!(rig.chat.channels()[0].status, ChatStatus::Joined);
    assert!(rig.cx.debug_bounds("chat-failure-0").is_none());
}
