//! The Windows exposure tracker (ADR-0034): one thread, started with the
//! first watch and ended with the last, that owns the window event hooks
//! and the notification window, and checks every watched region when the
//! schedule says so. Every Win32 call is in [`ffi`].

mod ffi;
mod refresh;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureWatch, NativeWindow, WatchedRegion,
};
use tracing::{debug, warn};

use super::occlusion::{self, Session, Watched};
use super::region::Rect;
use super::schedule::{Schedule, Step};
use refresh::RefreshRates;

/// The state of the tracker's thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Worker {
    /// No thread runs.
    Stopped,
    /// A thread was started and has no message queue yet: wakes are not
    /// posted, and its first check reads every region anyway.
    Starting,
    /// A thread runs; its Win32 id.
    Running(u32),
}

#[derive(Debug)]
struct Inner {
    watches: Vec<Arc<WatchedRegion>>,
    worker: Worker,
}

/// What the tracker and its thread share.
#[derive(Debug)]
struct Shared {
    inner: Mutex<Inner>,
    rates: Mutex<RefreshRates>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn rates(&self) -> MutexGuard<'_, RefreshRates> {
        self.rates.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A region changed or a watch ended: check again.
    fn wake(&self) {
        if let Worker::Running(thread) = self.lock().worker {
            ffi::post_wake(thread);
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
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    watches: Vec::new(),
                    worker: Worker::Stopped,
                }),
                rates: Mutex::default(),
            }),
        }
    }

    pub(super) fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        let shared: Weak<Shared> = Arc::downgrade(&self.shared);
        let (watch, region) = ExposureWatch::new(window, region, Exposure::Visible, move || {
            if let Some(shared) = shared.upgrade() {
                shared.wake();
            }
        });
        // Known before the first picture is drawn.
        region.publish_refresh_rate(self.shared.rates().of(window));
        let mut inner = self.shared.lock();
        inner.watches.push(region);
        match inner.worker {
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
            Worker::Running(thread) => {
                ffi::post_wake(thread);
            }
        }
        watch
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        if let Worker::Running(thread) = self.shared.lock().worker {
            ffi::post_quit(thread);
        }
    }
}

/// One check of `region` of `window` on the calling thread, without the
/// session's state, which only notifications tell. Measures what the
/// tracker's thread does at each check.
pub(super) fn check_now(window: NativeWindow, region: ClientRect) -> Exposure {
    let previous = ffi::use_physical_pixels();
    let exposure = answer(
        Session::default(),
        window,
        region,
        &ffi::displays(),
        ffi::shell_window(),
    );
    if let Some(previous) = previous {
        previous.restore();
    }
    exposure
}

/// The tracker's thread.
fn run(shared: &Shared) {
    if ffi::use_physical_pixels().is_none() {
        warn!("the exposure tracker could not use physical pixels: covering may be misjudged on scaled displays");
    }
    ffi::ensure_message_queue();
    shared.lock().worker = Worker::Running(ffi::thread_id());
    let listener = ffi::Listener::install();
    let mut schedule = Schedule::default();
    let mut stats = Stats::default();
    loop {
        if !ffi::pump() {
            shared.lock().worker = Worker::Stopped;
            break;
        }
        if ffi::take_changed() {
            schedule.changed();
        }
        if ffi::take_displays_changed() {
            shared.rates().forget();
        }
        let Some(watches) = open_watches(shared) else {
            break;
        };
        let now = Instant::now();
        let all_drawn = watches.iter().all(|watch| watch.exposure().should_render());
        match schedule.next(now, all_drawn) {
            Step::Check => {
                check(&watches, ffi::session(), shared, &mut stats);
                schedule.checked(now);
            }
            Step::Wait(timeout) => ffi::wait(Some(timeout)),
            Step::Sleep => ffi::wait(None),
        }
    }
    drop(listener);
    let (events, relevant, display_reports) = ffi::events();
    debug!(
        checks = stats.checks,
        changes = stats.changes,
        slowest_us = stats.slowest.as_micros(),
        events,
        relevant,
        display_reports,
        "exposure tracker stopped"
    );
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

#[derive(Debug, Default)]
struct Stats {
    checks: u64,
    changes: u64,
    slowest: Duration,
}

/// Check every watch and publish the answers.
fn check(watches: &[Arc<WatchedRegion>], session: Session, shared: &Shared, stats: &mut Stats) {
    let started = Instant::now();
    let displays = ffi::displays();
    let shell = ffi::shell_window();
    for watch in watches {
        let exposure = answer(session, watch.window(), watch.region(), &displays, shell);
        // Before the answer, so that a preview shown again starts at the
        // rate of the display it is on now.
        if exposure.should_render() {
            let rate = shared.rates().of(watch.window());
            if watch.publish_refresh_rate(rate) {
                debug!(?rate, "the window's display has another refresh rate");
            }
        }
        if watch.publish(exposure) {
            stats.changes += 1;
            debug!(?exposure, "region exposure changed");
        }
    }
    stats.checks += 1;
    stats.slowest = stats.slowest.max(started.elapsed());
}

/// The answer for `region` of `window`.
fn answer(
    session: Session,
    window: NativeWindow,
    region: ClientRect,
    displays: &[Rect],
    shell: isize,
) -> Exposure {
    let (watched, owner) = ffi::watched(window);
    let needs_walk = !session.locked && !session.display_off && is_drawable(watched);
    let above = if needs_walk {
        ffi::windows_above(window)
    } else {
        None
    };
    let on_screen = ffi::region_on_screen(window, region);
    let mut foreign = above
        .iter()
        .flatten()
        .map(|&raw| ffi::Foreign::new(raw, owner, shell));
    let above: Option<&mut dyn Iterator<Item = ffi::Foreign>> =
        above.is_some().then_some(&mut foreign);
    occlusion::exposure(session, watched, on_screen, displays, above)
}

fn is_drawable(watched: Watched) -> bool {
    watched.shown && !watched.minimized && !watched.cloaked
}
