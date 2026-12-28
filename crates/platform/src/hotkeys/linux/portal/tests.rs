//! The shortcuts as a portal of the test's own binds them, on a bus of its
//! own: no desktop is asked.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

use openrecord_application::ports::global_hotkeys::Modifiers;
use zbus::object_server::SignalEmitter;
use zbus::wire::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use super::*;
use crate::dbus::test_bus::TestBus;

const PATIENCE: Duration = Duration::from_secs(30);
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CONTROL_SHIFT: Modifiers = Modifiers {
    control: true,
    alt: false,
    shift: true,
    platform: false,
};

fn binding(id: u16, what: &str, modifiers: Modifiers, key: ChordKey) -> HotkeyBinding {
    HotkeyBinding {
        id: HotkeyId(id),
        description: what.into(),
        chord: Chord { modifiers, key },
    }
}

#[test]
fn a_chord_is_written_as_the_specification_has_it() {
    let chord = |modifiers, key| preferred(Chord { modifiers, key });
    assert_eq!(chord(CONTROL_SHIFT, ChordKey::Letter(b'R')), "CTRL+SHIFT+r");
    let alt_logo = Modifiers {
        alt: true,
        platform: true,
        ..Modifiers::default()
    };
    assert_eq!(chord(alt_logo, ChordKey::Digit(7)), "ALT+LOGO+7");
    assert_eq!(chord(Modifiers::default(), ChordKey::Function(9)), "F9");
}

#[test]
fn each_binding_has_a_name_of_its_own() {
    let key = ChordKey::Letter(b'R');
    let bindings = [
        binding(0, "recording.toggle", CONTROL_SHIFT, key),
        binding(1, "replay.save", CONTROL_SHIFT, key),
        binding(2, "recording.toggle", CONTROL_SHIFT, key),
    ];
    assert_eq!(
        names(&bindings),
        ["recording.toggle", "replay.save", "recording.toggle 2"]
    );
}

type Info = HashMap<String, OwnedVariant>;

/// What the user of [`FakePortal`] does.
#[derive(Clone, Copy, PartialEq)]
enum User {
    /// Takes the first shortcut on other keys, and leaves out the rest.
    TakesTheFirst,
    Cancels,
}

#[derive(Debug, PartialEq)]
enum Heard {
    Asked(Vec<(String, String)>),
    Closed,
}

struct FakePortal {
    user: User,
    heard: Sender<Heard>,
}

struct FakeSession(Sender<Heard>);

#[zbus::interface(name = "org.freedesktop.portal.Session")]
impl FakeSession {
    fn close(&self) {
        let _ = self.0.send(Heard::Closed);
    }
}

fn text(info: &Info, key: &str) -> String {
    String::try_from(info[key].clone()).unwrap()
}

/// Where a portal answers the request with `token` of `sender`.
fn place(kind: &str, sender: &str, token: &str) -> OwnedObjectPath {
    let sender = sender.trim_start_matches(':').replace('.', "_");
    let path = format!("{PATH}/{kind}/{sender}/{token}");
    ObjectPath::try_from(path).unwrap().into()
}

async fn answer(bus: &zbus::Connection, request: &OwnedObjectPath, code: u32, result: &Info) {
    let interface = "org.freedesktop.portal.Request";
    bus.emit_signal(
        None::<&str>,
        request,
        interface,
        "Response",
        &(code, result),
    )
    .await
    .unwrap();
}

#[allow(clippy::unused_self, clippy::needless_pass_by_value)]
#[zbus::interface(name = "org.freedesktop.portal.GlobalShortcuts")]
impl FakePortal {
    #[zbus(property)]
    fn version(&self) -> u32 {
        1
    }

    async fn create_session(
        &self,
        options: Info,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> OwnedObjectPath {
        let sender = header.sender().unwrap().to_string();
        let session = place("session", &sender, &text(&options, "session_handle_token"));
        let request = place("request", &sender, &text(&options, "handle_token"));
        bus.object_server()
            .at(&session, FakeSession(self.heard.clone()))
            .await
            .unwrap();
        let handle = Variant::from(session.to_string()).try_into().unwrap();
        let result = Info::from([("session_handle".to_owned(), handle)]);
        answer(bus, &request, 0, &result).await;
        request
    }

    async fn bind_shortcuts(
        &self,
        session: OwnedObjectPath,
        shortcuts: Vec<(String, Info)>,
        parent: String,
        options: Info,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> OwnedObjectPath {
        assert!(session.contains("/session/") && parent.is_empty());
        let sender = header.sender().unwrap().to_string();
        let request = place("request", &sender, &text(&options, "handle_token"));
        let asked: Vec<(String, String)> = shortcuts
            .iter()
            .map(|(name, info)| (name.clone(), text(info, "preferred_trigger")))
            .collect();
        let first = asked[0].0.clone();
        let _ = self.heard.send(Heard::Asked(asked));
        if self.user == User::Cancels {
            answer(bus, &request, 1, &Info::new()).await;
            return request;
        }
        let info: HashMap<&str, Variant<'_>> = HashMap::from([
            ("description", Variant::from("What it does")),
            ("trigger_description", Variant::from("Meta+F1")),
        ]);
        let bound = Variant::from(vec![(first, info)]).try_into().unwrap();
        answer(
            bus,
            &request,
            0,
            &Info::from([("shortcuts".to_owned(), bound)]),
        )
        .await;
        request
    }

    #[zbus(signal)]
    async fn activated(
        emitter: &SignalEmitter<'_>,
        session: ObjectPath<'_>,
        name: &str,
        time: u64,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<()>;
}

fn portal(bus: &TestBus, user: User) -> (zbus::Connection, Receiver<Heard>) {
    let (heard, record) = channel();
    let portal = FakePortal { user, heard };
    let running = zbus::block_on(bus.serve(PORTAL).serve_at(PATH, portal).build()).unwrap();
    (running, record)
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn the_desktop_binds_what_the_user_takes_and_tells_the_presses_live() {
    let bus = TestBus::start();
    let (running, record) = portal(&bus, User::TakesTheFirst);
    let bindings = [
        binding(3, "recording.toggle", CONTROL_SHIFT, ChordKey::Letter(b'R')),
        binding(4, "replay.save", CONTROL_SHIFT, ChordKey::Letter(b'S')),
        // Never asked for.
        binding(5, "plain", Modifiers::default(), ChordKey::Letter(b'S')),
    ];
    let (told, freed) = channel();
    let registration = register(&bus.bus(), &bindings, move || told.send(()).unwrap()).unwrap();
    assert_eq!(
        record.recv_timeout(PATIENCE).unwrap(),
        Heard::Asked(vec![
            ("recording.toggle".into(), "CTRL+SHIFT+r".into()),
            ("replay.save".into(), "CTRL+SHIFT+s".into()),
        ])
    );
    let trigger = "Meta+F1".into();
    assert_eq!(
        registration.states,
        [
            (HotkeyId(3), HotkeyState::Active { trigger }),
            (HotkeyId(4), HotkeyState::Refused),
            (HotkeyId(5), HotkeyState::Refused),
        ]
    );
    let emitter = SignalEmitter::new(&running, PATH).unwrap();
    for name in ["unknown", "recording.toggle"] {
        let session = ObjectPath::try_from("/session").unwrap();
        zbus::block_on(FakePortal::activated(
            &emitter,
            session,
            name,
            1,
            HashMap::new(),
        ))
        .unwrap();
    }
    assert_eq!(registration.pressed.recv_timeout(PATIENCE), Ok(HotkeyId(3)));
    assert!(registration.pressed.is_empty());

    drop(registration);
    assert_eq!(record.recv_timeout(PATIENCE).unwrap(), Heard::Closed);
    freed.try_recv().expect("freed by the return of the drop");
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_user_who_cancels_refuses_every_shortcut_live() {
    let bus = TestBus::start();
    let (_running, _record) = portal(&bus, User::Cancels);
    let bindings = [binding(1, "a", CONTROL_SHIFT, ChordKey::Letter(b'R'))];
    let registration = register(&bus.bus(), &bindings, || {}).unwrap();
    assert_eq!(registration.states, [(HotkeyId(1), HotkeyState::Refused)]);
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_desktop_without_the_portal_is_said_live() {
    let bus = TestBus::start();
    let bindings = [binding(1, "a", CONTROL_SHIFT, ChordKey::Letter(b'R'))];
    assert_eq!(
        register(&bus.bus(), &bindings, || {}).err(),
        Some(HotkeyError::Unavailable)
    );
}
