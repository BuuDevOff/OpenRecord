//! Holds taken from a logind, a portal and a power manager of the test's
//! own, on a bus of its own: never the computer's.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};

use zbus::object_server::SignalEmitter;

use super::*;
use crate::dbus::test_bus::TestBus;

const REASON: &str = "Open Record is recording";

/// What the services were asked, in order.
type Asked = Arc<Mutex<Vec<String>>>;

struct FakeLogind {
    asked: Asked,
    /// The service's end of the lock: it closes with the lock.
    lock: Arc<Mutex<Option<UnixStream>>>,
}

#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl FakeLogind {
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> OwnedFd {
        self.asked
            .lock()
            .unwrap()
            .push(format!("logind {what}|{who}|{why}|{mode}"));
        let (ours, theirs) = UnixStream::pair().unwrap();
        *self.lock.lock().unwrap() = Some(ours);
        std::os::fd::OwnedFd::from(theirs).into()
    }
}

struct FakePortal {
    asked: Asked,
    /// The code of the response, if it says one.
    says: Option<u32>,
}

const HANDLE: &str = "/org/freedesktop/portal/desktop/request/1/t";

#[zbus::interface(name = "org.freedesktop.portal.Inhibit")]
impl FakePortal {
    async fn inhibit(
        &self,
        window: &str,
        flags: u32,
        options: HashMap<String, OwnedVariant>,
        #[zbus(connection)] bus: &Connection,
    ) -> OwnedObjectPath {
        let why = String::try_from(options["reason"].clone()).unwrap();
        self.asked
            .lock()
            .unwrap()
            .push(format!("portal {window}{flags}|{why}"));
        if let Some(code) = self.says {
            bus.emit_signal(
                None::<&str>,
                HANDLE,
                REQUEST,
                "Response",
                &(code, HashMap::<String, OwnedVariant>::new()),
            )
            .await
            .unwrap();
        }
        HANDLE.try_into().unwrap()
    }
}

struct FakeRequest(Asked);

#[zbus::interface(name = "org.freedesktop.portal.Request")]
impl FakeRequest {
    fn close(&self) {
        self.0.lock().unwrap().push("portal closed".into());
    }

    #[zbus(signal)]
    async fn response(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct FakePowerManager(Asked);

#[zbus::interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl FakePowerManager {
    fn inhibit(&self, app: &str, why: &str) -> u32 {
        self.0.lock().unwrap().push(format!("power {app}|{why}"));
        7
    }

    #[zbus(name = "UnInhibit")]
    fn un_inhibit(&self, cookie: u32) {
        self.0
            .lock()
            .unwrap()
            .push(format!("power released {cookie}"));
    }
}

fn portal_service(bus: &TestBus, asked: &Asked, says: Option<u32>) -> Connection {
    zbus::block_on(
        bus.serve(PORTAL)
            .serve_at(
                PORTAL_PATH,
                FakePortal {
                    asked: Arc::clone(asked),
                    says,
                },
            )
            .serve_at(HANDLE, FakeRequest(Arc::clone(asked)))
            .build(),
    )
    .unwrap()
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_hold_asks_the_portal_and_logind_and_gives_both_back_live() {
    let (bus, asked) = (TestBus::start(), Asked::default());
    let lock = Arc::new(Mutex::new(None));
    let _portal = portal_service(&bus, &asked, Some(0));
    let _logind = zbus::block_on(
        bus.serve("org.freedesktop.login1")
            .serve_at(
                "/org/freedesktop/login1",
                FakeLogind {
                    asked: Arc::clone(&asked),
                    lock: Arc::clone(&lock),
                },
            )
            .build(),
    )
    .unwrap();

    let hold = hold_on(&bus.bus(), &bus.bus(), REASON).unwrap();
    let mut said = asked.lock().unwrap().clone();
    said.sort();
    assert_eq!(
        said,
        [
            "logind idle|Open Record|Open Record is recording|block",
            "portal 4|Open Record is recording",
        ]
    );
    let mut ours = lock.lock().unwrap().take().unwrap();
    ours.set_nonblocking(true).unwrap();
    let waiting = ours.read(&mut [0]).unwrap_err();
    assert_eq!(waiting.kind(), std::io::ErrorKind::WouldBlock, "still held");

    drop(hold);
    assert_eq!(asked.lock().unwrap().last().unwrap(), "portal closed");
    ours.set_nonblocking(false).unwrap();
    ours.set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    assert_eq!(ours.read(&mut [0]).unwrap(), 0, "logind's lock is closed");
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn without_a_portal_the_power_manager_is_asked_live() {
    let (bus, asked) = (TestBus::start(), Asked::default());
    let _power = zbus::block_on(
        bus.serve(POWER)
            .serve_at(POWER_PATH, FakePowerManager(Arc::clone(&asked)))
            .build(),
    )
    .unwrap();
    // No logind either: one side is enough.
    drop(hold_on(&bus.bus(), &bus.bus(), REASON).unwrap());
    assert_eq!(
        *asked.lock().unwrap(),
        [
            "power Open Record|Open Record is recording",
            "power released 7"
        ]
    );
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_refusal_and_an_absence_are_told_apart_live() {
    let (bus, asked) = (TestBus::start(), Asked::default());
    assert_eq!(
        hold_on(&bus.bus(), &bus.bus(), REASON).err(),
        Some(KeepAwakeError::Unavailable),
        "nobody on the bus"
    );
    let _portal = portal_service(&bus, &asked, Some(2));
    assert_eq!(
        hold_on(&bus.bus(), &bus.bus(), REASON).err(),
        Some(KeepAwakeError::Refused)
    );
}

#[test]
#[ignore = "starts a dbus-daemon of its own"]
fn a_portal_that_says_nothing_took_the_request_live() {
    let (bus, asked) = (TestBus::start(), Asked::default());
    let _portal = portal_service(&bus, &asked, None);
    drop(hold_on(&bus.bus(), &bus.bus(), REASON).unwrap());
    assert_eq!(asked.lock().unwrap().last().unwrap(), "portal closed");
}

#[test]
fn no_bus_at_all_is_unavailable() {
    let nowhere = Bus::At("unix:path=/nonexistent/openrecord-test-bus".into());
    assert_eq!(
        hold_on(&nowhere, &nowhere, REASON).err(),
        Some(KeepAwakeError::Unavailable)
    );
}
