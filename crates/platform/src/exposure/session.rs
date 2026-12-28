//! Whether the session of a Linux desktop is locked, or its screen blanked
//! by a screen saver, read over D-Bus on X11 and Wayland alike (ADR-0409).
//!
//! | Told by | What | Read as |
//! |---|---|---|
//! | logind | `LockedHint` of the session | locked |
//! | the desktop's screen saver | the signal `ActiveChanged` | display off |
//!
//! One thread, started with the first watch, follows both for as long as
//! the program runs; it sleeps between two messages. What cannot be read
//! counts as neither: a preview nobody sees costs less than a preview that
//! stays still under the user's eyes.
//!
//! Sources:
//! - <https://www.freedesktop.org/software/systemd/man/latest/org.freedesktop.login1.html>;
//! - <https://specifications.freedesktop.org/idle-inhibit-spec/latest/>, and
//!   the interfaces GNOME, Cinnamon and MATE have of the same shape.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use futures::future::{select, Either};
use futures::StreamExt as _;
use openrecord_application::ports::exposure::{ClientRect, Exposure, ExposureWatch, NativeWindow};
use tracing::debug;
use zbus::wire::{OwnedObjectPath, OwnedVariant, Variant};
use zbus::{MatchRule, MessageStream, Proxy};

use crate::dbus::Bus;

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
const LOGIND_SESSION: &str = "org.freedesktop.login1.Session";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// The session of whoever asks, or else the user's one with a display.
const OWN_SESSION: &str = "auto";

/// The screen savers that say when they start and stop.
const SAVERS: [&str; 4] = [
    "org.freedesktop.ScreenSaver",
    "org.gnome.ScreenSaver",
    "org.cinnamon.ScreenSaver",
    "org.mate.ScreenSaver",
];

/// How often a screen saver that covers the screen is asked for: one that
/// crashed never says that it stopped.
const STILL_THERE: Duration = Duration::from_secs(5);

/// Told of each change; `false` once it wants to hear no more.
type Listener = Box<dyn Fn(Option<Exposure>) -> bool + Send>;

/// The newest state of the session, and who follows it.
#[derive(Default)]
pub(super) struct Session(Mutex<State>);

#[derive(Default)]
struct State {
    locked: bool,
    blanked: bool,
    listeners: Vec<Listener>,
}

impl State {
    fn away(&self) -> Option<Exposure> {
        if self.locked {
            Some(Exposure::SessionLocked)
        } else if self.blanked {
            Some(Exposure::DisplayOff)
        } else {
            None
        }
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("away", &self.away())
            .finish_non_exhaustive()
    }
}

impl Session {
    /// This desktop's, followed from the first call on.
    pub(super) fn of_this_desktop() -> &'static Arc<Self> {
        static SESSION: OnceLock<Arc<Session>> = OnceLock::new();
        SESSION.get_or_init(|| {
            let session = Arc::new(Self::default());
            session.start(Bus::System, Bus::Session);
            session
        })
    }

    fn start(self: &Arc<Self>, system: Bus, user: Bus) {
        let session = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("openrecord-session".into())
            .spawn(move || {
                futures::executor::block_on(async {
                    futures::join!(
                        async {
                            if let Err(error) = session.follow_lock(&system).await {
                                debug!(%error, "the lock of the session is not followed");
                            }
                            session.change(|state| state.locked = false);
                        },
                        async {
                            if let Err(error) = session.follow_savers(&user).await {
                                debug!(%error, "the screen saver is not followed");
                            }
                            session.change(|state| state.blanked = false);
                        }
                    )
                });
            });
        if let Err(error) = spawned {
            debug!(%error, "the state of the session is not followed");
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Why nothing of the session can be seen, if so.
    pub(super) fn away(&self) -> Option<Exposure> {
        self.state().away()
    }

    /// Tell `listener` of every change from now on, until it answers
    /// `false`. It must not block, nor ask this session anything.
    pub(super) fn listen(&self, listener: impl Fn(Option<Exposure>) -> bool + Send + 'static) {
        self.state().listeners.push(Box::new(listener));
    }

    /// A watch that knows nothing but the state of the session: Wayland
    /// tells a program nothing of its window.
    pub(super) fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        let mut state = self.state();
        let read = |away: Option<Exposure>| away.unwrap_or(Exposure::Unknown);
        let (watch, region) = ExposureWatch::new(window, region, read(state.away()), || {});
        // Those of the watches dropped since the last change.
        state.listeners.push(Box::new(move |away| {
            region.publish(read(away));
            !region.is_closed()
        }));
        watch
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        let before = state.away();
        change(&mut state);
        let away = state.away();
        if away != before {
            debug!(?away, "the session changed");
            state.listeners.retain(|listener| listener(away));
        }
    }

    /// Follow logind's hint, which the desktop's locker sets.
    async fn follow_lock(&self, system: &Bus) -> zbus::Result<()> {
        let bus = system.connect().await?;
        let manager = Proxy::new(&bus, LOGIND, LOGIND_PATH, LOGIND_MANAGER).await?;
        let session: OwnedObjectPath = manager.call("GetSession", &(OWN_SESSION,)).await?;
        let properties = Proxy::new(&bus, LOGIND, session, PROPERTIES).await?;
        // Before the first reading, so that no change is missed between.
        let mut changes = properties.receive_signal("PropertiesChanged").await?;
        loop {
            let hint: OwnedVariant = properties
                .call("Get", &(LOGIND_SESSION, "LockedHint"))
                .await?;
            let locked = matches!(&*hint, Variant::Bool(true));
            self.change(|state| state.locked = locked);
            if changes.next().await.is_none() {
                return Ok(());
            }
        }
    }

    /// Follow whichever screen saver the desktop has.
    async fn follow_savers(&self, user: &Bus) -> zbus::Result<()> {
        let bus = user.connect().await?;
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .member("ActiveChanged")
            .build()?;
        let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
        // Who covers the screen, by the name the bus gave it.
        let mut covering: Option<String> = None;
        loop {
            let message = match &covering {
                None => signals.next().await,
                Some(saver) => {
                    let wait = async_io::Timer::after(STILL_THERE);
                    match select(signals.next(), wait).await {
                        Either::Left((message, _)) => message,
                        Either::Right(_) => {
                            let there: bool = bus
                                .call_method(
                                    Some("org.freedesktop.DBus"),
                                    "/org/freedesktop/DBus",
                                    Some("org.freedesktop.DBus"),
                                    "NameHasOwner",
                                    &(saver.as_str(),),
                                )
                                .await?
                                .body()
                                .deserialize()?;
                            if !there {
                                covering = None;
                                self.change(|state| state.blanked = false);
                            }
                            continue;
                        }
                    }
                }
            };
            let Some(message) = message else {
                return Ok(());
            };
            let message = message?;
            let header = message.header();
            let known = header
                .interface()
                .is_some_and(|interface| SAVERS.contains(&interface.as_str()));
            let (true, Some(sender), Ok(active)) =
                (known, header.sender(), message.body().deserialize::<bool>())
            else {
                continue;
            };
            covering = active.then(|| sender.to_string());
            self.change(|state| state.blanked = active);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::dbus::test_bus::TestBus;

    const WINDOW: NativeWindow = NativeWindow::from_raw(0);
    const REGION: ClientRect = ClientRect::new(0, 0, 100, 100);

    #[test]
    fn a_lock_is_told_before_a_blank_screen_and_only_on_a_change() {
        let session = Session::default();
        let told = Arc::new(Mutex::new(Vec::new()));
        let listener = Arc::clone(&told);
        session.listen(move |away| {
            listener.lock().unwrap().push(away);
            true
        });
        session.change(|state| state.blanked = true);
        session.change(|state| state.blanked = true);
        session.change(|state| state.locked = true);
        session.change(|state| state.blanked = false);
        session.change(|state| state.locked = false);
        assert_eq!(
            *told.lock().unwrap(),
            [
                Some(Exposure::DisplayOff),
                Some(Exposure::SessionLocked),
                None
            ]
        );
    }

    #[test]
    fn a_window_nothing_is_known_of_follows_the_session() {
        let session = Session::default();
        let watch = session.watch(WINDOW, REGION);
        assert_eq!(watch.exposure(), Exposure::Unknown);
        session.change(|state| state.locked = true);
        assert_eq!(watch.exposure(), Exposure::SessionLocked);
        assert_eq!(
            session.watch(WINDOW, REGION).exposure(),
            Exposure::SessionLocked
        );
        session.change(|state| state.locked = false);
        assert_eq!(watch.exposure(), Exposure::Unknown);
        drop(watch);
        session.change(|state| state.locked = true);
        assert!(session.state().listeners.is_empty());
    }

    /// Answers with this session.
    struct FakeManager(&'static str);

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl FakeManager {
        fn get_session(&self, id: &str) -> OwnedObjectPath {
            assert_eq!(id, OWN_SESSION);
            self.0.try_into().unwrap()
        }
    }

    const FAKE_SESSION: &str = "/org/freedesktop/login1/session/_32";

    struct FakeSession(bool);

    #[zbus::interface(name = "org.freedesktop.login1.Session")]
    impl FakeSession {
        #[zbus(property)]
        fn locked_hint(&self) -> bool {
            self.0
        }
    }

    fn until(session: &Session, wanted: Option<Exposure>) {
        let began = Instant::now();
        while session.away() != wanted {
            assert!(began.elapsed() < Duration::from_secs(20), "{session:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "starts a dbus-daemon of its own"]
    fn the_lock_and_the_screen_saver_are_followed_over_a_bus_live() {
        let bus = TestBus::start();
        let logind = zbus::block_on(
            bus.serve(LOGIND)
                .serve_at(LOGIND_PATH, FakeManager(FAKE_SESSION))
                .serve_at(FAKE_SESSION, FakeSession(true))
                .build(),
        )
        .unwrap();
        let saver = zbus::block_on(bus.bus().connect()).unwrap();
        let session = Arc::new(Session::default());
        session.start(bus.bus(), bus.bus());
        until(&session, Some(Exposure::SessionLocked));

        zbus::block_on(async {
            let held = logind
                .object_server()
                .interface::<_, FakeSession>(FAKE_SESSION)
                .await
                .unwrap();
            held.get_mut().await.0 = false;
            let told = held.get().await;
            told.locked_hint_changed(held.signal_emitter())
                .await
                .unwrap();
        });
        until(&session, None);

        // Said until heard: the match rule may not be set yet.
        let say = |active: bool| {
            let wanted = active.then_some(Exposure::DisplayOff);
            for _ in 0..200 {
                zbus::block_on(saver.emit_signal(
                    None::<&str>,
                    "/org/gnome/ScreenSaver",
                    "org.gnome.ScreenSaver",
                    "ActiveChanged",
                    &active,
                ))
                .unwrap();
                std::thread::sleep(Duration::from_millis(20));
                if session.away() == wanted {
                    return;
                }
            }
            panic!("{active} was not heard: {session:?}");
        };
        say(true);
        say(false);
        say(true);
        // One that dies says nothing.
        zbus::block_on(saver.close()).unwrap();
        until(&session, None);
    }
}
