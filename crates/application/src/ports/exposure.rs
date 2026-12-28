//! Whether a region of one of the app's windows can be seen (ADR-0034).
//!
//! Drawing a preview nobody can see wastes the machine, so a view asks an
//! [`ExposureTracker`] to watch the part of its window it draws in: a
//! [`ClientRect`] of a [`NativeWindow`]. The returned [`ExposureWatch`]
//! holds the newest [`Exposure`], takes the region again whenever the view
//! is laid out, and wakes its [`ExposureChanges`] when the answer changes.
//! Dropping the watch ends it.
//!
//! The region is given in the window's client coordinates, not on the
//! screen: a window that moves does not have to register its region again,
//! and the tracker maps it to the screen each time it checks.
//!
//! When a tracker is unsure, it answers [`Exposure::Visible`]: hiding a
//! preview the user is looking at is worse than drawing one nobody sees.
//! Where the platform cannot tell at all, it answers [`Exposure::Unknown`],
//! and callers rely on the UI toolkit's own window visibility.
//!
//! A watch also tells the refresh rate of the display its window is on, so
//! that a preview draws no more often than that display shows
//! (ADR-0372). It is the display that holds most of that very window:
//! where the pointer is, which window has the focus and which display is
//! the primary one play no part. `None` where it cannot be known.
//!
//! Changes are delivered as in `services::scene::notify`: the watch keeps
//! the newest value, and each subscriber has a `futures` channel with one
//! slot, so bursts coalesce into one wake and nothing ever blocks.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use futures::channel::mpsc;
use futures::StreamExt;

/// For the trackers, which need no other type of the media crate.
pub use openrecord_media_core::FrameRate;

/// A native top-level window, opaque to the application layer: the `HWND`
/// on Windows, the window's number on X11, the address of the `NSView` it
/// draws in on macOS, and nothing on Wayland
/// ([`UNNAMED`](Self::UNNAMED)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeWindow(isize);

impl NativeWindow {
    /// A window its desktop gives no name, as on Wayland: a tracker can
    /// only tell what holds for the whole session.
    pub const UNNAMED: Self = Self(0);

    /// The window the platform names `raw`.
    #[must_use]
    pub const fn from_raw(raw: isize) -> Self {
        Self(raw)
    }

    /// The platform's name for the window.
    #[must_use]
    pub const fn raw(self) -> isize {
        self.0
    }
}

/// A rectangle of a window's client area, the surface the UI draws on, in
/// physical pixels from its top left corner. `right` and `bottom` are
/// exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ClientRect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge, exclusive.
    pub right: i32,
    /// Bottom edge, exclusive.
    pub bottom: i32,
}

impl ClientRect {
    /// The rectangle from (`left`, `top`) to (`right`, `bottom`).
    #[must_use]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Whether it holds no pixel.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
}

/// How much of a watched region the user can see.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Exposure {
    /// Some of the region is on a display and under no other window. Also
    /// the answer whenever the tracker is unsure.
    Visible,
    /// Other windows cover all of the region.
    Covered,
    /// The region lies outside every display.
    OffScreen,
    /// The window is minimised.
    Minimized,
    /// The window is not shown, or no longer exists.
    Hidden,
    /// The window is cloaked: on another virtual desktop, or hidden by the
    /// shell.
    Cloaked,
    /// The displays of the session are off.
    DisplayOff,
    /// The session is locked.
    SessionLocked,
    /// This platform cannot tell: rely on the window's own visibility.
    #[default]
    Unknown,
}

impl Exposure {
    /// Whether to draw for the region: when it is [`Visible`](Self::Visible)
    /// or when the tracker cannot tell ([`Unknown`](Self::Unknown)).
    #[must_use]
    pub const fn should_render(self) -> bool {
        matches!(self, Self::Visible | Self::Unknown)
    }
}

/// Watches regions of windows.
pub trait ExposureTracker: Send + Sync {
    /// Watch `region` of `window` until the returned watch is dropped. Cheap
    /// enough for the UI thread: the checks run elsewhere. The watch starts
    /// at [`Exposure::Visible`] until the first check, or at
    /// [`Exposure::Unknown`] where the platform cannot tell.
    fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch;
}

/// What one watch shares with its tracker: the window, the region and the
/// newest answer. Trackers keep it and [`publish`](Self::publish) to it.
#[derive(Debug)]
pub struct WatchedRegion {
    window: NativeWindow,
    state: Mutex<WatchState>,
}

#[derive(Debug)]
struct WatchState {
    region: ClientRect,
    exposure: Exposure,
    /// Of the display the window is on, when known.
    refresh_rate: Option<FrameRate>,
    /// One per subscriber; emptied when the watch is dropped, which ends
    /// every subscription.
    senders: Vec<mpsc::Sender<()>>,
    closed: bool,
}

impl WatchedRegion {
    fn state(&self) -> MutexGuard<'_, WatchState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The watched window.
    #[must_use]
    pub fn window(&self) -> NativeWindow {
        self.window
    }

    /// The watched region, in the window's client coordinates.
    #[must_use]
    pub fn region(&self) -> ClientRect {
        self.state().region
    }

    /// The newest answer.
    #[must_use]
    pub fn exposure(&self) -> Exposure {
        self.state().exposure
    }

    /// Whether the watch was dropped: the tracker can forget it.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.state().closed
    }

    /// Record a new answer, waking every subscriber when it differs from
    /// the previous one. Returns whether it did. Ignored once closed.
    pub fn publish(&self, exposure: Exposure) -> bool {
        let mut state = self.state();
        if state.closed || state.exposure == exposure {
            return false;
        }
        state.exposure = exposure;
        state.wake();
        true
    }

    /// The refresh rate of the display the window is on, when known.
    #[must_use]
    pub fn refresh_rate(&self) -> Option<FrameRate> {
        self.state().refresh_rate
    }

    /// Record the refresh rate of the display the window is on now, waking
    /// every subscriber when it differs from the previous one. Returns
    /// whether it did. Ignored once closed.
    pub fn publish_refresh_rate(&self, rate: Option<FrameRate>) -> bool {
        let mut state = self.state();
        if state.closed || state.refresh_rate == rate {
            return false;
        }
        state.refresh_rate = rate;
        state.wake();
        true
    }
}

impl WatchState {
    fn wake(&mut self) {
        self.senders.retain_mut(|sender| match sender.try_send(()) {
            Ok(()) => true,
            Err(error) => !error.is_disconnected(),
        });
    }
}

/// One watched region. Dropping it ends the watch.
pub struct ExposureWatch {
    shared: Arc<WatchedRegion>,
    /// Tells the tracker that the region changed or the watch ended.
    wake: Box<dyn Fn() + Send + Sync>,
}

impl fmt::Debug for ExposureWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExposureWatch")
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

impl ExposureWatch {
    /// For trackers: a watch of `region` of `window` starting at `initial`,
    /// and the side the tracker keeps. `wake` is called, on the owner's
    /// thread, whenever the region changes and once when the watch is
    /// dropped. It must not block.
    pub fn new(
        window: NativeWindow,
        region: ClientRect,
        initial: Exposure,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> (Self, Arc<WatchedRegion>) {
        let shared = Arc::new(WatchedRegion {
            window,
            state: Mutex::new(WatchState {
                region,
                exposure: initial,
                refresh_rate: None,
                senders: Vec::new(),
                closed: false,
            }),
        });
        let watch = Self {
            shared: Arc::clone(&shared),
            wake: Box::new(wake),
        };
        (watch, shared)
    }

    /// The watched window.
    #[must_use]
    pub fn window(&self) -> NativeWindow {
        self.shared.window()
    }

    /// The watched region.
    #[must_use]
    pub fn region(&self) -> ClientRect {
        self.shared.region()
    }

    /// The newest answer.
    #[must_use]
    pub fn exposure(&self) -> Exposure {
        self.shared.exposure()
    }

    /// The refresh rate of the display the window is on, when known.
    #[must_use]
    pub fn refresh_rate(&self) -> Option<FrameRate> {
        self.shared.refresh_rate()
    }

    /// Watch `region` from now on. Does nothing when it is the region
    /// already watched, so it can be called at every layout.
    pub fn set_region(&self, region: ClientRect) {
        {
            let mut state = self.shared.state();
            if state.region == region {
                return;
            }
            state.region = region;
        }
        (self.wake)();
    }

    /// A stream of changes to the answer or to the refresh rate.
    #[must_use]
    pub fn changes(&self) -> ExposureChanges {
        // A buffer of zero gives each sender one guaranteed slot, and there
        // is one sender per subscriber.
        let (sender, receiver) = mpsc::channel(0);
        let mut state = self.shared.state();
        if !state.closed {
            state.senders.push(sender);
        }
        ExposureChanges {
            receiver,
            shared: Arc::clone(&self.shared),
        }
    }
}

impl Drop for ExposureWatch {
    fn drop(&mut self) {
        {
            let mut state = self.shared.state();
            state.closed = true;
            state.senders.clear();
        }
        (self.wake)();
    }
}

/// Changes to the answer of one watch, from [`ExposureWatch::changes`].
#[derive(Debug)]
pub struct ExposureChanges {
    receiver: mpsc::Receiver<()>,
    shared: Arc<WatchedRegion>,
}

impl ExposureChanges {
    /// Wait for the answer or the refresh rate to change, and return the
    /// newest answer. Several
    /// changes since the last call wake once. `None` once the watch was
    /// dropped.
    pub async fn changed(&mut self) -> Option<Exposure> {
        self.receiver.next().await.map(|()| self.shared.exposure())
    }
}

/// The tracker of platforms that cannot tell: every watch stays
/// [`Exposure::Unknown`].
#[derive(Debug, Default, Clone, Copy)]
pub struct UnknownExposure;

impl ExposureTracker for UnknownExposure {
    fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        ExposureWatch::new(window, region, Exposure::Unknown, || {}).0
    }
}

/// A tracker whose answer is set by hand, for tests.
#[derive(Debug, Default)]
pub struct ManualExposureTracker {
    inner: Arc<Mutex<Manual>>,
}

#[derive(Debug, Default)]
struct Manual {
    exposure: Exposure,
    /// The refresh rate of the display each window is on.
    refresh_rates: HashMap<NativeWindow, Option<FrameRate>>,
    watches: Vec<Weak<WatchedRegion>>,
    wakes: usize,
}

fn lock(manual: &Mutex<Manual>) -> MutexGuard<'_, Manual> {
    manual.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ManualExposureTracker {
    /// A tracker answering `exposure` for every watch.
    #[must_use]
    pub fn new(exposure: Exposure) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Manual {
                exposure,
                ..Manual::default()
            })),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Manual> {
        lock(&self.inner)
    }

    /// Answer `exposure` for every watch from now on.
    pub fn set(&self, exposure: Exposure) {
        let mut inner = self.inner();
        inner.exposure = exposure;
        inner.watches.retain(|watch| {
            watch.upgrade().is_some_and(|watch| {
                watch.publish(exposure);
                !watch.is_closed()
            })
        });
    }

    /// Put `window` on a display of `rate`, or of one nobody knows.
    pub fn set_refresh_rate(&self, window: NativeWindow, rate: Option<FrameRate>) {
        let mut inner = self.inner();
        inner.refresh_rates.insert(window, rate);
        for watch in inner.watches.iter().filter_map(Weak::upgrade) {
            if watch.window() == window {
                watch.publish_refresh_rate(rate);
            }
        }
    }

    /// The window and region of every watch not dropped yet.
    #[must_use]
    pub fn watched(&self) -> Vec<(NativeWindow, ClientRect)> {
        self.inner()
            .watches
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|watch| !watch.is_closed())
            .map(|watch| (watch.window(), watch.region()))
            .collect()
    }

    /// How many times watches told the tracker that their region changed or
    /// that they were dropped.
    #[must_use]
    pub fn wakes(&self) -> usize {
        self.inner().wakes
    }
}

impl ExposureTracker for ManualExposureTracker {
    fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        let tracker = Arc::downgrade(&self.inner);
        let mut inner = self.inner();
        let (watch, shared) = ExposureWatch::new(window, region, inner.exposure, move || {
            if let Some(tracker) = tracker.upgrade() {
                lock(&tracker).wakes += 1;
            }
        });
        shared.publish_refresh_rate(inner.refresh_rates.get(&window).copied().flatten());
        inner.watches.push(Arc::downgrade(&shared));
        watch
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use futures::FutureExt;

    use super::*;

    const WINDOW: NativeWindow = NativeWindow::from_raw(0x1234);
    const REGION: ClientRect = ClientRect::new(10, 20, 330, 200);

    #[test]
    fn only_visible_and_unknown_are_drawn() {
        let drawn: Vec<Exposure> = [
            Exposure::Visible,
            Exposure::Covered,
            Exposure::OffScreen,
            Exposure::Minimized,
            Exposure::Hidden,
            Exposure::Cloaked,
            Exposure::DisplayOff,
            Exposure::SessionLocked,
            Exposure::Unknown,
        ]
        .into_iter()
        .filter(|exposure| exposure.should_render())
        .collect();
        assert_eq!(drawn, [Exposure::Visible, Exposure::Unknown]);
        assert_eq!(Exposure::default(), Exposure::Unknown);
    }

    #[test]
    fn a_client_rect_without_pixels_is_empty() {
        assert!(!REGION.is_empty());
        assert!(ClientRect::new(5, 5, 5, 9).is_empty());
        assert!(ClientRect::new(5, 9, 8, 2).is_empty());
        assert!(ClientRect::default().is_empty());
    }

    #[test]
    fn the_unknown_tracker_never_changes_its_answer() {
        let watch = UnknownExposure.watch(WINDOW, REGION);
        assert_eq!(watch.exposure(), Exposure::Unknown);
        assert_eq!(watch.window(), WINDOW);
        assert_eq!(watch.region(), REGION);
        let mut changes = watch.changes();
        assert_eq!(changes.changed().now_or_never(), None);
        drop(watch);
        assert_eq!(block_on(changes.changed()), None);
    }

    #[test]
    fn bursts_of_answers_wake_once_with_the_newest() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let watch = tracker.watch(WINDOW, REGION);
        let mut changes = watch.changes();
        assert_eq!(changes.changed().now_or_never(), None);
        tracker.set(Exposure::Covered);
        tracker.set(Exposure::Minimized);
        assert_eq!(block_on(changes.changed()), Some(Exposure::Minimized));
        assert_eq!(changes.changed().now_or_never(), None);
        assert_eq!(watch.exposure(), Exposure::Minimized);
    }

    #[test]
    fn the_same_answer_again_wakes_nobody() {
        let tracker = ManualExposureTracker::new(Exposure::Covered);
        let watch = tracker.watch(WINDOW, REGION);
        let mut changes = watch.changes();
        tracker.set(Exposure::Covered);
        assert_eq!(changes.changed().now_or_never(), None);
    }

    #[test]
    fn every_subscriber_is_woken() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let watch = tracker.watch(WINDOW, REGION);
        let mut first = watch.changes();
        let mut second = watch.changes();
        tracker.set(Exposure::Covered);
        assert_eq!(block_on(first.changed()), Some(Exposure::Covered));
        assert_eq!(block_on(second.changed()), Some(Exposure::Covered));
    }

    #[test]
    fn a_dropped_subscriber_is_forgotten() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let watch = tracker.watch(WINDOW, REGION);
        drop(watch.changes());
        let mut kept = watch.changes();
        tracker.set(Exposure::Covered);
        assert_eq!(block_on(kept.changed()), Some(Exposure::Covered));
        assert_eq!(watch.shared.state().senders.len(), 1);
    }

    #[test]
    fn an_unchanged_region_does_not_wake_the_tracker() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let watch = tracker.watch(WINDOW, REGION);
        watch.set_region(REGION);
        assert_eq!(tracker.wakes(), 0);
        let moved = ClientRect::new(0, 0, 640, 360);
        watch.set_region(moved);
        watch.set_region(moved);
        assert_eq!(tracker.wakes(), 1);
        assert_eq!(tracker.watched(), [(WINDOW, moved)]);
    }

    #[test]
    fn dropping_the_watch_ends_it_and_wakes_the_tracker() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let watch = tracker.watch(WINDOW, REGION);
        let mut changes = watch.changes();
        let shared = Arc::clone(&watch.shared);
        drop(watch);
        assert_eq!(tracker.wakes(), 1);
        assert!(shared.is_closed());
        assert_eq!(tracker.watched(), Vec::<(NativeWindow, ClientRect)>::new());
        assert_eq!(block_on(changes.changed()), None);
        // A closed watch takes no more answers.
        assert!(!shared.publish(Exposure::Covered));
        assert_eq!(shared.exposure(), Exposure::Visible);
    }

    #[test]
    fn publish_reports_whether_the_answer_changed() {
        let (watch, shared) = ExposureWatch::new(WINDOW, REGION, Exposure::Visible, || {});
        assert!(!shared.publish(Exposure::Visible));
        assert!(shared.publish(Exposure::Cloaked));
        assert_eq!(watch.exposure(), Exposure::Cloaked);
        assert_eq!(shared.window(), WINDOW);
        assert_eq!(shared.region(), REGION);
    }

    #[test]
    fn the_refresh_rate_is_that_of_the_window_s_own_display() {
        let other = NativeWindow::from_raw(0x5678);
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        tracker.set_refresh_rate(WINDOW, Some(FrameRate::FPS_60));
        let (first, second) = (tracker.watch(WINDOW, REGION), tracker.watch(other, REGION));
        assert_eq!(first.refresh_rate(), Some(FrameRate::FPS_60));
        assert_eq!(second.refresh_rate(), None, "not known");
        let (mut moved, mut stayed) = (first.changes(), second.changes());
        let fast = FrameRate { num: 144, den: 1 };
        tracker.set_refresh_rate(WINDOW, Some(fast));
        assert_eq!(block_on(moved.changed()), Some(Exposure::Visible));
        assert_eq!(first.refresh_rate(), Some(fast));
        assert_eq!(stayed.changed().now_or_never(), None);
        // The same rate again wakes nobody.
        tracker.set_refresh_rate(WINDOW, Some(fast));
        assert_eq!(moved.changed().now_or_never(), None);
    }

    #[test]
    fn native_windows_keep_their_raw_value() {
        assert_eq!(NativeWindow::from_raw(-7).raw(), -7);
    }
}
