//! The notices as a notification service of the test's own record them, on a
//! bus of its own: nothing is shown on the desktop.

use std::sync::mpsc::{channel, Receiver, Sender};

use zbus::object_server::SignalEmitter;
use zbus::wire::OwnedVariant;

use super::*;
use crate::dbus::test_bus::TestBus;

const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq)]
struct Shown {
    id: u32,
    title: String,
    body: String,
    actions: Vec<String>,
    muted: bool,
    transient: bool,
    expires: i32,
}

enum Heard {
    Shown(Shown),
    Closed(u32),
}

struct FakeService {
    heard: Sender<Heard>,
    can: Vec<&'static str>,
    next: u32,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl FakeService {
    fn get_capabilities(&self) -> Vec<&'static str> {
        self.can.clone()
    }

    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    fn notify(
        &mut self,
        app: &str,
        replaces: u32,
        icon: &str,
        title: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expires: i32,
    ) -> u32 {
        assert_eq!((app, icon), (APP, ENTRY));
        let on = |hint: &str| {
            hints
                .get(hint)
                .is_some_and(|value| bool::try_from(value.clone()).unwrap())
        };
        let id = if replaces == 0 {
            self.next += 1;
            self.next
        } else {
            replaces
        };
        let _ = self.heard.send(Heard::Shown(Shown {
            id,
            title,
            body,
            actions,
            muted: on("suppress-sound"),
            transient: on("transient"),
            expires,
        }));
        id
    }

    fn close_notification(&self, id: u32) {
        let _ = self.heard.send(Heard::Closed(id));
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action: &str)
        -> zbus::Result<()>;
}

fn service(bus: &TestBus, can: &[&'static str]) -> (Connection, Receiver<Heard>) {
    let (heard, record) = channel();
    let service = FakeService {
        heard,
        can: can.to_vec(),
        next: 40,
    };
    let running = zbus::block_on(bus.serve(SERVICE).serve_at(PATH, service).build()).unwrap();
    (running, record)
}

fn shown(record: &Receiver<Heard>) -> Shown {
    match record.recv_timeout(PATIENCE).unwrap() {
        Heard::Shown(shown) => shown,
        Heard::Closed(id) => panic!("{id} was closed"),
    }
}

fn notice(topic: NoticeTopic, body: &str) -> Notice {
    Notice {
        topic,
        title: "Recording stopped".into(),
        body: body.into(),
    }
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_topic_has_one_muted_notification_live() {
    let bus = TestBus::start();
    let (_running, record) = service(&bus, &["body", "body-markup"]);
    let mut desktop = Desktop::open_with(&bus.bus(), None).unwrap();
    desktop
        .show(&notice(NoticeTopic::Recording, "a < b & c"))
        .unwrap();
    assert_eq!(
        shown(&record),
        Shown {
            id: 41,
            title: "Recording stopped".into(),
            body: "a &lt; b &amp; c".into(),
            actions: vec![],
            muted: true,
            transient: false,
            expires: -1,
        }
    );
    desktop.show(&notice(NoticeTopic::Stream, "")).unwrap();
    assert_eq!(shown(&record).id, 42);
    desktop.show(&notice(NoticeTopic::Recording, "")).unwrap();
    assert_eq!(shown(&record).id, 41, "in place of the first");

    desktop.remove(NoticeTopic::Recording).unwrap();
    assert!(matches!(
        record.recv_timeout(PATIENCE).unwrap(),
        Heard::Closed(41)
    ));
    // Nothing is shown on it: nothing is asked.
    desktop.remove(NoticeTopic::Recording).unwrap();
    desktop.show(&notice(NoticeTopic::Storage, "")).unwrap();
    assert_eq!(shown(&record).id, 43);
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_click_on_ours_is_told_and_others_are_not_live() {
    let bus = TestBus::start();
    let (running, record) = service(&bus, &["actions"]);
    let (told, tells) = channel();
    let click: Click = Box::new(move || told.send(()).unwrap());
    let click: &'static Click = Box::leak(Box::new(click));
    let mut desktop = Desktop::open_with(&bus.bus(), Some(click)).unwrap();
    desktop.show(&notice(NoticeTopic::Replay, "a < b")).unwrap();
    let ours = shown(&record);
    assert_eq!(ours.actions, ["default", APP]);
    assert_eq!(ours.body, "a < b", "no markup: as it is");

    let invoke = |id: u32, action: &'static str| {
        let emitter = SignalEmitter::new(&running, PATH).unwrap();
        zbus::block_on(FakeService::action_invoked(&emitter, id, action)).unwrap();
    };
    invoke(ours.id + 1, "default");
    invoke(ours.id, "other");
    invoke(ours.id, "default");
    tells.recv_timeout(PATIENCE).unwrap();
    assert!(
        tells.recv_timeout(Duration::from_millis(200)).is_err(),
        "one click only"
    );
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_desktop_without_a_service_is_said_live() {
    let bus = TestBus::start();
    assert_eq!(
        Desktop::open_with(&bus.bus(), None).err(),
        Some(ToastsUnavailable::NoService)
    );
}

#[test]
fn markup_is_escaped() {
    assert_eq!(escaped("<b>1 & 2</b>"), "&lt;b&gt;1 &amp; 2&lt;/b&gt;");
}
