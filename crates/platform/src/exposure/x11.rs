//! The exposure tracker of X11 desktops (ADR-0398): one thread, started
//! with the first watch and ended with the last, with a connection of its
//! own to the X server. It sleeps until the server tells of a change of a
//! watched window, of its manager's properties or of the monitors.
//!
//! Sources: `VisibilityNotify` and `GetWindowAttributes`,
//! <https://www.x.org/releases/current/doc/xproto/x11protocol.html>;
//! `_NET_WM_STATE_HIDDEN`,
//! <https://specifications.freedesktop.org/wm-spec/latest/ar01s05.html>;
//! the DPMS extension, whose version 1.2 (X.Org 21.1) tells its changes,
//! <https://gitlab.freedesktop.org/xorg/proto/xorgproto/-/blob/master/dpmsproto.txt>.

use std::collections::hash_map::{Entry, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureWatch, FrameRate, NativeWindow, WatchedRegion,
};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use tracing::{debug, warn};
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::errors::{ConnectionError, ReplyError, ReplyOrIdError};
use x11rb::protocol::dpms::{self, ConnectionExt as _, DPMSMode};
use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, MapState, Visibility, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use super::schedule::{Schedule, Step};
use super::session::Session;
use crate::x11::{self, Monitor};

/// The names this module uses.
#[derive(Debug, Clone, Copy)]
struct Atoms {
    desktop: Atom,
    current_desktop: Atom,
    states: Atom,
    hidden: Atom,
}

impl Atoms {
    fn read(connection: &RustConnection) -> Result<Self, ReplyError> {
        let ask = |name: &[u8]| connection.intern_atom(false, name);
        let desktop = ask(b"_NET_WM_DESKTOP")?;
        let current_desktop = ask(b"_NET_CURRENT_DESKTOP")?;
        let states = ask(b"_NET_WM_STATE")?;
        let hidden = ask(b"_NET_WM_STATE_HIDDEN")?;
        Ok(Self {
            desktop: desktop.reply()?.atom,
            current_desktop: current_desktop.reply()?.atom,
            states: states.reply()?.atom,
            hidden: hidden.reply()?.atom,
        })
    }
}

/// How the tracker's owner reaches its thread.
#[derive(Debug)]
struct Doorbell {
    connection: Arc<RustConnection>,
    /// A window of the thread's own, never shown: an event sent to it
    /// wakes the thread.
    window: Window,
}

impl Doorbell {
    fn ring(&self) {
        let event = ClientMessageEvent::new(8, self.window, AtomEnum::NONE, [0_u8; 20]);
        // A connection that broke ends the thread by itself.
        let _ = self
            .connection
            .send_event(false, self.window, EventMask::NO_EVENT, event)
            .map(|_| self.connection.flush());
    }
}

/// The state of the tracker's thread.
#[derive(Debug)]
enum Worker {
    /// No thread runs.
    Stopped,
    /// A thread was started and is not connected yet: its first check
    /// reads every region anyway.
    Starting,
    /// A thread runs.
    Running(Doorbell),
}

#[derive(Debug)]
struct Inner {
    watches: Vec<Arc<WatchedRegion>>,
    worker: Worker,
    /// Whether a change of the session wakes the thread.
    follows_session: bool,
}

/// What the tracker and its thread share.
#[derive(Debug)]
struct Shared(Mutex<Inner>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A region changed or a watch ended: check again.
    fn wake(&self) {
        if let Worker::Running(doorbell) = &self.lock().worker {
            doorbell.ring();
        }
    }
}

/// Watches regions of windows of this desktop.
#[derive(Debug)]
pub(super) struct Tracker {
    shared: Arc<Shared>,
}

impl Tracker {
    pub(super) fn new() -> Self {
        Self {
            shared: Arc::new(Shared(Mutex::new(Inner {
                watches: Vec::new(),
                worker: Worker::Stopped,
                follows_session: false,
            }))),
        }
    }

    pub(super) fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        let session = Session::of_this_desktop();
        if window == NativeWindow::UNNAMED {
            return session.watch(window, region);
        }
        let follows = std::mem::replace(&mut self.shared.lock().follows_session, true);
        if !follows {
            let shared = Arc::downgrade(&self.shared);
            session.listen(move |_| {
                let shared = shared.upgrade();
                if let Some(shared) = &shared {
                    shared.wake();
                }
                shared.is_some()
            });
        }
        let shared: Weak<Shared> = Arc::downgrade(&self.shared);
        let (watch, region) = ExposureWatch::new(window, region, Exposure::Visible, move || {
            if let Some(shared) = shared.upgrade() {
                shared.wake();
            }
        });
        let mut inner = self.shared.lock();
        inner.watches.push(region);
        match &inner.worker {
            Worker::Stopped => {
                inner.worker = Worker::Starting;
                let shared = Arc::clone(&self.shared);
                let spawned = std::thread::Builder::new()
                    .name("openrecord-exposure".into())
                    .spawn(move || run(&shared));
                if spawned.is_err() {
                    warn!("the exposure tracker's thread could not start: regions stay visible");
                    inner.worker = Worker::Stopped;
                }
            }
            Worker::Starting => {}
            Worker::Running(doorbell) => doorbell.ring(),
        }
        watch
    }
}

/// One check of `region` of `window` on the calling thread. Whether other
/// windows cover it is only told by events, so it is not known here.
pub(super) fn check_now(window: NativeWindow, region: ClientRect) -> Exposure {
    let Some((window, desktop)) = u32::try_from(window.raw())
        .ok()
        .zip(Desktop::connect().and_then(Result::ok))
    else {
        return Exposure::Unknown;
    };
    desktop.look(window).map_or(Exposure::Unknown, |seen| {
        answer(seen, false, region, &desktop.monitors)
    })
}

/// The tracker's thread: it ends with the last watch, or with the
/// connection, whose watches then say that nothing is known.
fn run(shared: &Shared) {
    let ended = match Desktop::connect() {
        Some(Ok(mut desktop)) => desktop.serve(shared),
        Some(Err(error)) => Err(error),
        None => {
            debug!("no X server to ask: the exposure of windows is unknown");
            forget(shared);
            return;
        }
    };
    if let Err(error) = ended {
        warn!(%error, "the exposure tracker lost the X server");
        forget(shared);
    }
}

/// Answer that nothing is known to every watch, and let the next one start
/// another thread.
fn forget(shared: &Shared) {
    let mut inner = shared.lock();
    inner.worker = Worker::Stopped;
    for watch in inner.watches.drain(..) {
        watch.publish(Exposure::Unknown);
        watch.publish_refresh_rate(None);
    }
}

/// What the server says of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seen {
    /// The window and all it is in are shown.
    viewable: bool,
    /// Its manager minimised it.
    hidden: bool,
    /// It is on another virtual desktop than the current one.
    elsewhere: bool,
    /// Left, top, right and bottom on the root window.
    bounds: [i32; 4],
}

/// The answer for `region` of a window as `seen`, on `monitors`.
///
/// The desktop only gives a window that is not shown its reason: with a
/// desktop per monitor, one on another desktop than the current one may
/// well be shown.
fn answer(seen: Seen, obscured: bool, region: ClientRect, monitors: &[Monitor]) -> Exposure {
    if seen.hidden {
        return Exposure::Minimized;
    }
    if !seen.viewable {
        return if seen.elsewhere {
            Exposure::Cloaked
        } else {
            Exposure::Hidden
        };
    }
    let [left, top, right, bottom] = seen.bounds;
    let on_screen = [
        left.saturating_add(region.left),
        top.saturating_add(region.top),
        left.saturating_add(region.right).min(right),
        top.saturating_add(region.bottom).min(bottom),
    ];
    // An empty region is a layout not made yet: unsure.
    let off_screen = !region.is_empty()
        && !monitors.is_empty()
        && monitors
            .iter()
            .all(|monitor| monitor.overlap(on_screen) == 0);
    if off_screen {
        Exposure::OffScreen
    } else if obscured {
        Exposure::Covered
    } else {
        Exposure::Visible
    }
}

/// The rate of the monitor that holds most of `bounds`.
fn rate(bounds: [i32; 4], monitors: &[Monitor]) -> Option<FrameRate> {
    monitors
        .iter()
        .filter(|monitor| monitor.overlap(bounds) > 0)
        .max_by_key(|monitor| monitor.overlap(bounds))?
        .rate
}

/// The thread's side of the X server.
struct Desktop {
    connection: Arc<RustConnection>,
    root: Window,
    atoms: Atoms,
    monitors: Vec<Monitor>,
    /// The server turned the displays off, or dimmed them to save power.
    asleep: bool,
    /// The windows followed, and whether nothing of each shows. The server
    /// tells changes only: a window is taken as showing until then.
    followed: HashMap<Window, bool>,
}

impl Desktop {
    /// `None` when this session has no X server.
    fn connect() -> Option<Result<Self, ReplyError>> {
        let (connection, screen) = x11::connect()?;
        let root = x11::root(&connection, screen)?;
        let open = || -> Result<Self, ReplyError> {
            let atoms = Atoms::read(&connection)?;
            let monitors = x11::monitors(&connection, root).unwrap_or_default();
            Ok(Self {
                connection: Arc::new(connection),
                root,
                atoms,
                monitors,
                asleep: false,
                followed: HashMap::new(),
            })
        };
        Some(open())
    }

    fn serve(&mut self, shared: &Shared) -> Result<(), ReplyError> {
        let doorbell = self.doorbell().map_err(|error| match error {
            ReplyOrIdError::ConnectionError(error) => ReplyError::ConnectionError(error),
            ReplyOrIdError::X11Error(error) => ReplyError::X11Error(error),
            ReplyOrIdError::IdsExhausted => ConnectionError::UnknownError.into(),
        })?;
        // The current desktop, and the monitors. A server without RandR
        // answers with an error event, which is skipped.
        self.connection.change_window_attributes(
            self.root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        self.connection
            .randr_select_input(self.root, NotifyMask::SCREEN_CHANGE)?;
        match self.follow_power() {
            // Refused: the displays count as on.
            Err(ReplyError::X11Error(error)) => debug!(?error, "no display power to follow"),
            followed => followed?,
        }
        shared.lock().worker = Worker::Running(doorbell);
        let mut schedule = Schedule::default();
        loop {
            while let Some(event) = self.connection.poll_for_event()? {
                self.take(&event);
                schedule.changed();
            }
            let Some(watches) = open_watches(shared) else {
                return Ok(());
            };
            self.follow(&watches)?;
            let now = Instant::now();
            let all_drawn = watches.iter().all(|watch| watch.exposure().should_render());
            match schedule.next(now, all_drawn) {
                Step::Check => {
                    self.check(&watches)?;
                    schedule.checked(now);
                }
                Step::Wait(timeout) => self.wait(timeout)?,
                Step::Sleep => {
                    let event = self.connection.wait_for_event()?;
                    self.take(&event);
                    schedule.changed();
                }
            }
        }
    }

    /// Ask to be told when the displays are turned off and on. An older
    /// server tells nothing: its displays then count as on.
    fn follow_power(&mut self) -> Result<(), ReplyError> {
        let extension = self
            .connection
            .extension_information(dpms::X11_EXTENSION_NAME)?;
        if extension.is_none() {
            return Ok(());
        }
        let version = self.connection.dpms_get_version(1, 2)?.reply()?;
        if (version.server_major_version, version.server_minor_version) < (1, 2) {
            return Ok(());
        }
        self.connection
            .dpms_select_input(dpms::EventMask::INFO_NOTIFY)?;
        self.asleep = self.power()?;
        Ok(())
    }

    /// Whether the displays are off now.
    fn power(&self) -> Result<bool, ReplyError> {
        let now = self.connection.dpms_info()?.reply()?;
        Ok(now.state && now.power_level != DPMSMode::ON)
    }

    /// Wait for the server to send something, at most `timeout`.
    fn wait(&self, timeout: Duration) -> Result<(), ConnectionError> {
        let timeout = Timespec::try_from(timeout).unwrap_or(Timespec {
            tv_sec: 1,
            tv_nsec: 0,
        });
        self.connection.flush()?;
        let stream = self.connection.stream();
        match poll(&mut [PollFd::new(stream, PollFlags::IN)], Some(&timeout)) {
            Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
            Err(error) => Err(ConnectionError::IoError(error.into())),
        }
    }

    fn doorbell(&self) -> Result<Doorbell, ReplyOrIdError> {
        let window = self.connection.generate_id()?;
        self.connection
            .create_window(
                0,
                window,
                self.root,
                -1,
                -1,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new().override_redirect(1),
            )?
            .check()?;
        Ok(Doorbell {
            connection: Arc::clone(&self.connection),
            window,
        })
    }

    /// Ask for the events of the windows of `watches`, and of no other.
    fn follow(&mut self, watches: &[Arc<WatchedRegion>]) -> Result<(), ConnectionError> {
        let left: Vec<Window> = self
            .followed
            .keys()
            .copied()
            .filter(|window| {
                !watches
                    .iter()
                    .any(|watch| window_of(watch) == Some(*window))
            })
            .collect();
        for window in left {
            self.followed.remove(&window);
            self.select(window, EventMask::NO_EVENT)?;
        }
        for window in watches.iter().filter_map(|watch| window_of(watch)) {
            if let Entry::Vacant(new) = self.followed.entry(window) {
                new.insert(false);
                self.select(
                    window,
                    EventMask::STRUCTURE_NOTIFY
                        | EventMask::VISIBILITY_CHANGE
                        | EventMask::PROPERTY_CHANGE,
                )?;
            }
        }
        Ok(())
    }

    /// A window that is gone answers with an error event, which is skipped:
    /// the check finds it gone too.
    fn select(&self, window: Window, events: EventMask) -> Result<(), ConnectionError> {
        self.connection
            .change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(events))
            .map(drop)
    }

    fn take(&mut self, event: &Event) {
        match event {
            Event::VisibilityNotify(event) => {
                if let Some(obscured) = self.followed.get_mut(&event.window) {
                    *obscured = event.state == Visibility::FULLY_OBSCURED;
                }
            }
            // One shown again tells its visibility after this.
            Event::MapNotify(event) => {
                if let Some(obscured) = self.followed.get_mut(&event.window) {
                    *obscured = false;
                }
            }
            Event::RandrScreenChangeNotify(_) => {
                if let Ok(monitors) = x11::monitors(&self.connection, self.root) {
                    self.monitors = monitors;
                }
            }
            Event::DpmsInfoNotify(event) => {
                self.asleep = event.state && event.power_level != DPMSMode::ON;
            }
            _ => {}
        }
    }

    fn check(&mut self, watches: &[Arc<WatchedRegion>]) -> Result<(), ReplyError> {
        if self.asleep {
            // Asked again, as every answer that stops a preview is.
            self.asleep = match self.power() {
                Err(ReplyError::X11Error(_)) => false,
                asleep => asleep?,
            };
        }
        let away = Session::of_this_desktop()
            .away()
            .or(self.asleep.then_some(Exposure::DisplayOff));
        for watch in watches {
            if let Some(away) = away {
                if watch.publish(away) {
                    debug!(exposure = ?away, "region exposure changed");
                }
                continue;
            }
            let Some(window) = window_of(watch) else {
                watch.publish(Exposure::Unknown);
                continue;
            };
            let exposure = match self.look(window) {
                Ok(seen) => {
                    let obscured = self.followed.get(&window).copied().unwrap_or(false);
                    let exposure = answer(seen, obscured, watch.region(), &self.monitors);
                    if exposure.should_render() {
                        watch.publish_refresh_rate(rate(seen.bounds, &self.monitors));
                    }
                    exposure
                }
                // The window is gone.
                Err(ReplyError::X11Error(_)) => Exposure::Hidden,
                Err(error) => return Err(error),
            };
            if watch.publish(exposure) {
                debug!(?exposure, "region exposure changed");
            }
        }
        Ok(())
    }

    fn look(&self, window: Window) -> Result<Seen, ReplyError> {
        // Asked together, answered in one round trip.
        let attributes = self.connection.get_window_attributes(window)?;
        let geometry = self.connection.get_geometry(window)?;
        let origin = self
            .connection
            .translate_coordinates(window, self.root, 0, 0)?;
        let states = self.connection.get_property(
            false,
            window,
            self.atoms.states,
            AtomEnum::ATOM,
            0,
            64,
        )?;
        let number = |of: Window, name: u32| {
            self.connection
                .get_property(false, of, name, AtomEnum::CARDINAL, 0, 1)
        };
        let desktop = number(window, self.atoms.desktop)?;
        let current = number(self.root, self.atoms.current_desktop)?;

        let viewable = attributes.reply()?.map_state == MapState::VIEWABLE;
        let geometry = geometry.reply()?;
        let origin = origin.reply()?;
        let hidden = states
            .reply()?
            .value32()
            .is_some_and(|mut states| states.any(|state| state == self.atoms.hidden));
        let desktop = desktop
            .reply()?
            .value32()
            .and_then(|mut found| found.next());
        let current = current
            .reply()?
            .value32()
            .and_then(|mut found| found.next());
        let (left, top) = (i32::from(origin.dst_x), i32::from(origin.dst_y));
        Ok(Seen {
            viewable,
            hidden,
            // `u32::MAX` is on every desktop.
            elsewhere: desktop
                .zip(current)
                .is_some_and(|(its, current)| its != u32::MAX && its != current),
            bounds: [
                left,
                top,
                left + i32::from(geometry.width),
                top + i32::from(geometry.height),
            ],
        })
    }
}

fn window_of(watch: &WatchedRegion) -> Option<Window> {
    u32::try_from(watch.window().raw()).ok()
}

/// The watches not dropped yet, or `None` when there are none: the thread
/// then marks itself stopped, under the lock a new watch takes, and ends.
fn open_watches(shared: &Shared) -> Option<Vec<Arc<WatchedRegion>>> {
    let mut inner = shared.lock();
    inner.watches.retain(|watch| !watch.is_closed());
    if inner.watches.is_empty() {
        inner.worker = Worker::Stopped;
        return None;
    }
    Some(inner.watches.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: ClientRect = ClientRect::new(10, 10, 110, 110);

    fn seen(left: i32, top: i32) -> Seen {
        Seen {
            viewable: true,
            hidden: false,
            elsewhere: false,
            bounds: [left, top, left + 800, top + 600],
        }
    }

    fn monitors() -> [Monitor; 2] {
        let hertz = |num| Some(FrameRate { num, den: 1 });
        [
            Monitor {
                bounds: [0, 0, 1920, 1080],
                rate: hertz(60),
            },
            Monitor {
                bounds: [1920, 0, 3840, 1080],
                rate: hertz(144),
            },
        ]
    }

    #[test]
    fn a_window_that_shows_is_visible_until_told_covered() {
        let at = seen(100, 100);
        assert_eq!(answer(at, false, REGION, &monitors()), Exposure::Visible);
        assert_eq!(answer(at, true, REGION, &monitors()), Exposure::Covered);
        // With a desktop per monitor it shows although another is current.
        let shown = Seen {
            elsewhere: true,
            ..at
        };
        assert_eq!(answer(shown, false, REGION, &monitors()), Exposure::Visible);
    }

    #[test]
    fn a_window_that_is_not_shown_says_why() {
        let gone = Seen {
            viewable: false,
            ..seen(0, 0)
        };
        assert_eq!(answer(gone, false, REGION, &[]), Exposure::Hidden);
        let elsewhere = Seen {
            elsewhere: true,
            ..gone
        };
        assert_eq!(answer(elsewhere, false, REGION, &[]), Exposure::Cloaked);
        // A compositor may keep a minimised window shown.
        for viewable in [false, true] {
            let minimised = Seen {
                hidden: true,
                viewable,
                ..seen(0, 0)
            };
            assert_eq!(answer(minimised, false, REGION, &[]), Exposure::Minimized);
        }
    }

    #[test]
    fn a_region_on_no_monitor_is_off_screen_and_a_doubt_is_visible() {
        let away = seen(-790, 100);
        // The window still shows ten pixels, not the region.
        assert_eq!(
            answer(away, false, REGION, &monitors()),
            Exposure::OffScreen
        );
        assert_eq!(answer(away, false, REGION, &[]), Exposure::Visible);
        let not_laid_out = ClientRect::default();
        assert_eq!(
            answer(away, false, not_laid_out, &monitors()),
            Exposure::Visible
        );
    }

    #[test]
    fn the_rate_is_that_of_the_monitor_with_most_of_the_window() {
        let hertz = |left| rate(seen(left, 0).bounds, &monitors()).map(|rate| rate.num);
        assert_eq!(hertz(1400), Some(60));
        assert_eq!(hertz(1600), Some(144));
        assert_eq!(hertz(9000), None);
    }
}
