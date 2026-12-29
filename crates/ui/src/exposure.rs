//! Whether a part of the window can be seen, so that views draw only what
//! the user can see (ADR-0034).
//!
//! GPUI's `Window::is_visible` is false only for a window that is not shown
//! or is minimised. On Windows it cannot tell a window under other windows,
//! on another virtual desktop, on a display turned off or in a locked
//! session (GPUI 0.3.0, `WindowVisibility`). [`Exposed`] adds what the
//! [`ExposureTracker`] of [`UiServices`] reports about one element's
//! bounds: a [`probe`](Exposed::probe) laid out over the element registers
//! them, and every change of the answer notifies the entity.
//!
//! Until the probe is laid out, and wherever the platform cannot tell
//! (Wayland, a window without a native handle), the answer is
//! [`Exposure::Unknown`] and [`Exposed::shows`] follows GPUI alone. When the
//! tracker is unsure it answers visible: a hidden preview the user is
//! looking at is worse than one drawn for nobody.
//!
//! It also tells the refresh rate of the display the window is on, which
//! limits how often a preview draws ([`Exposed::refresh_rate`]).
//!
//! The Production tab samples its resources only while some of the tab can
//! be seen, the preview stage pulls and draws preview frames only while some
//! of the PC canvas can, and the figures of the Performance panel and the
//! chat are read only while they can ([`ExposedInWindow`]).
//! Neither stops a recording, a stream or the program output: those run
//! whatever the window shows.
//!
//! # Use
//!
//! Gating a view's drawing on it takes three steps:
//!
//! ```ignore
//! // 1. In the view's constructor: an entity, and a redraw on every change
//! //    (a redraw is what restarts a loop that stopped).
//! let exposed = cx.new(Exposed::new);
//! subscriptions.push(cx.observe(&exposed, |view, _, cx| cx.notify()));
//!
//! // 2. In render: the probe as the last child of the element whose
//! //    bounds matter (it fills its parent and draws nothing).
//! well.child(Exposed::probe(&self.exposed))
//!
//! // 3. Wherever the view asked `window.is_visible()` before drawing:
//! let visible = self.exposed.read(cx).shows(window);
//! ```

use std::time::Duration;

use gpui::{
    canvas, prelude::*, App, Bounds, Context, Entity, Pixels, Subscription, Task, Window, WindowId,
};
use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureChanges, ExposureTracker, ExposureWatch, NativeWindow,
};
use openrecord_domain::canvas::FrameRate;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::services::UiServices;

/// Pictures a second a window presents while another has the focus.
const INACTIVE_FPS: u32 = 30;

/// The shortest time between two frames of such a window, for its
/// [`gpui::WindowOptions::inactive_frame_interval`]: GPUI's own default,
/// named so that [`presented_at`] goes with it.
pub const INACTIVE_FRAME_INTERVAL: Duration =
    Duration::from_micros(1_000_000 / INACTIVE_FPS as u64);

/// Pictures a second `window` presents now, when that is less than its
/// display shows: a preview need not draw more (ADR-0431). Not while the
/// pointer is over it, whose moves lift GPUI's limit.
pub fn presented_at(window: &Window) -> Option<FrameRate> {
    (!window.is_window_active() && !window.is_window_hovered()).then_some(FrameRate {
        num: INACTIVE_FPS,
        den: 1,
    })
}

/// Whether one element of a window can be seen. See the module
/// documentation.
pub struct Exposed {
    tracking: Tracking,
    /// Applies the tracker's changes; dropping it stops them.
    changes: Option<Task<()>>,
}

impl std::fmt::Debug for Exposed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Exposed")
            .field("tracking", &self.tracking)
            .field("applying_changes", &self.changes.is_some())
            .finish()
    }
}

impl Exposed {
    /// Nothing watched yet: [`Exposure::Unknown`] until the probe is laid
    /// out.
    pub fn new(_cx: &mut Context<'_, Self>) -> Self {
        Self {
            tracking: Tracking::default(),
            changes: None,
        }
    }

    /// The newest answer.
    pub fn exposure(&self) -> Exposure {
        self.tracking.exposure
    }

    /// The refresh rate of the display the element's own window is on, when
    /// known: more pictures a second than that cannot be seen (ADR-0372).
    pub fn refresh_rate(&self) -> Option<FrameRate> {
        self.tracking.refresh_rate
    }

    /// Whether to draw the element in `window` now: GPUI says the window is
    /// shown, and the tracker says the element can be seen or cannot tell.
    pub fn shows(&self, window: &Window) -> bool {
        window.is_visible() && self.exposure().should_render()
    }

    /// An element that fills its parent, draws nothing and takes no input,
    /// and watches the bounds it is laid out at. Make it the last child of
    /// the element whose visibility matters; give that element a size.
    pub fn probe(this: &Entity<Self>) -> impl IntoElement {
        let this = this.clone();
        canvas(
            move |bounds, window, cx| {
                this.update(cx, |exposed, cx| exposed.place(bounds, window, cx));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The probe was laid out at `bounds`.
    fn place(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let region = client_rect(
            bounds.origin.x.as_f32(),
            bounds.origin.y.as_f32(),
            bounds.size.width.as_f32(),
            bounds.size.height.as_f32(),
            window.scale_factor(),
        );
        let stand_in = test_window(cx);
        let tracker = cx.global::<UiServices>().exposure.as_ref();
        let Placed::Started {
            mut changes,
            redraw,
        } = self.tracking.place(
            region,
            || stand_in.or_else(|| native_window(window)),
            tracker,
        )
        else {
            return;
        };
        self.changes = Some(cx.spawn(async move |this, cx| {
            while let Some(exposure) = changes.changed().await {
                if this
                    .update(cx, |exposed, cx| exposed.set(exposure, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        if redraw {
            cx.notify();
        }
    }

    fn set(&mut self, exposure: Exposure, cx: &mut Context<'_, Self>) {
        if self.tracking.set(exposure) {
            cx.notify();
        }
    }
}

/// The [`Exposed`] of a view that one window draws, then another, as a panel
/// taken out of the main window: a watch stays with the window it began in.
#[derive(Default)]
pub struct ExposedInWindow {
    drawn_in: Option<(WindowId, Entity<Exposed>, Subscription)>,
}

impl ExposedInWindow {
    /// The probe to lay out as the last child of the view's element, drawn
    /// in `window` now. `changed` runs at every change of the answer.
    pub fn probe<V: 'static>(
        &mut self,
        window: &Window,
        cx: &mut Context<'_, V>,
        changed: impl Fn(&mut V, &mut Context<'_, V>) + 'static,
    ) -> impl IntoElement {
        let id = window.window_handle().window_id();
        let same = self.drawn_in.take().filter(|(drawn, ..)| *drawn == id);
        let (_, exposed, _) = self.drawn_in.insert(same.unwrap_or_else(|| {
            let exposed = cx.new(Exposed::new);
            let observed = cx.observe(&exposed, move |view, _, cx| changed(view, cx));
            (id, exposed, observed)
        }));
        Exposed::probe(exposed)
    }

    /// Whether the view can be seen, as far as the tracker can tell.
    pub fn is_seen(&self, cx: &App) -> bool {
        self.drawn_in
            .as_ref()
            .is_none_or(|(_, exposed, _)| exposed.read(cx).exposure().should_render())
    }
}

/// The part of [`Exposed`] that needs no GPUI: the watch and the newest
/// answer.
#[derive(Debug, Default)]
struct Tracking {
    /// The watch of the probe's bounds, from the first layout on.
    watch: Option<ExposureWatch>,
    /// The newest answer; [`Exposure::Unknown`] until a watch starts.
    exposure: Exposure,
    /// The refresh rate of the display the window is on, when known.
    refresh_rate: Option<FrameRate>,
}

/// What a layout of the probe asks of the entity.
enum Placed {
    /// The watched region was moved, or there is nothing to watch.
    Kept,
    /// A watch started: apply its `changes`, and redraw now if `redraw`.
    Started {
        changes: ExposureChanges,
        redraw: bool,
    },
}

impl Tracking {
    /// The probe was laid out over `region` of the window that `window`
    /// names, if it has a native handle.
    fn place(
        &mut self,
        region: ClientRect,
        window: impl FnOnce() -> Option<NativeWindow>,
        tracker: &dyn ExposureTracker,
    ) -> Placed {
        if let Some(watch) = &self.watch {
            watch.set_region(region);
            return Placed::Kept;
        }
        let Some(window) = window() else {
            return Placed::Kept;
        };
        let watch = tracker.watch(window, region);
        let changes = watch.changes();
        let initial = watch.exposure();
        self.refresh_rate = watch.refresh_rate();
        self.watch = Some(watch);
        // Laid out during a frame: redraw only if drawing must change.
        let redraw = initial.should_render() != self.exposure.should_render();
        self.exposure = initial;
        Placed::Started { changes, redraw }
    }

    /// Take the tracker's newest answer, and the display's refresh rate.
    /// Returns whether either changed, so that the views using it redraw.
    fn set(&mut self, exposure: Exposure) -> bool {
        let refresh_rate = self.watch.as_ref().and_then(ExposureWatch::refresh_rate);
        if self.exposure == exposure && self.refresh_rate == refresh_rate {
            return false;
        }
        self.exposure = exposure;
        self.refresh_rate = refresh_rate;
        true
    }
}

/// Unit tests: the native window that probes report when GPUI's test
/// window has no handle (`HandleError::NotSupported`), so that a
/// [`ManualExposureTracker`](openrecord_application::ports::exposure::ManualExposureTracker)
/// can drive views in headless windows. Set it as a global before the
/// probes are laid out.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct TestNativeWindow(pub NativeWindow);

#[cfg(test)]
impl gpui::Global for TestNativeWindow {}

/// The stand-in window of the unit tests, if one is set.
#[cfg(test)]
fn test_window(cx: &gpui::App) -> Option<NativeWindow> {
    cx.try_global::<TestNativeWindow>().map(|window| window.0)
}

/// Outside unit tests the window's own handle is always used.
#[cfg(not(test))]
fn test_window(_cx: &gpui::App) -> Option<NativeWindow> {
    None
}

/// The native handle of `window`, for the trackers that use one: the
/// `HWND` on Windows, the window's number on X11, its `NSView` on macOS.
/// Wayland names none: the tracker still tells a locked session there.
fn native_window(window: &Window) -> Option<NativeWindow> {
    // `Window` has an inherent `window_handle` too: call the trait's.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(NativeWindow::from_raw(handle.hwnd.get())),
        RawWindowHandle::Xcb(handle) => isize::try_from(handle.window.get())
            .ok()
            .map(NativeWindow::from_raw),
        RawWindowHandle::Wayland(_) => Some(NativeWindow::UNNAMED),
        RawWindowHandle::AppKit(handle) => {
            Some(NativeWindow::from_raw(handle.ns_view.as_ptr() as isize))
        }
        _ => None,
    }
}

/// An element's bounds in logical window pixels (`left`, `top`, `width`,
/// `height`) at `scale` physical pixels per logical one, as a rectangle of
/// the window's client area in physical pixels. GPUI lays out from the top
/// left of the client area on every platform (on Windows its title bar is
/// drawn inside the client area). Rounded outwards: a pixel the element
/// only partly covers counts as its own. Saturates far outside `i32`.
#[allow(clippy::cast_possible_truncation)]
fn client_rect(left: f32, top: f32, width: f32, height: f32, scale: f32) -> ClientRect {
    let physical = |value: f32| value * scale;
    // Float to int casts saturate, and NaN becomes 0.
    ClientRect::new(
        physical(left).floor() as i32,
        physical(top).floor() as i32,
        physical(left + width.max(0.0)).ceil() as i32,
        physical(top + height.max(0.0)).ceil() as i32,
    )
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Poll, Waker};

    use openrecord_application::ports::exposure::ManualExposureTracker;

    use super::*;

    const WINDOW: NativeWindow = NativeWindow::from_raw(0x2a);

    /// Poll `future` once, without waiting.
    fn poll_now<F: Future>(future: F) -> Poll<F::Output> {
        let mut future = pin!(future);
        future
            .as_mut()
            .poll(&mut std::task::Context::from_waker(Waker::noop()))
    }

    /// The change stream of a probe laid out once, at `region`.
    fn started(
        tracking: &mut Tracking,
        tracker: &ManualExposureTracker,
        region: ClientRect,
    ) -> (ExposureChanges, bool) {
        match tracking.place(region, || Some(WINDOW), tracker) {
            Placed::Started { changes, redraw } => (changes, redraw),
            Placed::Kept => panic!("the first layout must start a watch"),
        }
    }

    #[test]
    fn the_first_layout_watches_the_probe_s_region() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let mut tracking = Tracking::default();
        let region = ClientRect::new(10, 20, 310, 220);
        // Unknown and Visible both draw: no redraw needed.
        let (_changes, redraw) = started(&mut tracking, &tracker, region);
        assert!(!redraw);
        assert_eq!(tracker.watched(), vec![(WINDOW, region)]);
        assert_eq!(tracking.exposure, Exposure::Visible);
    }

    #[test]
    fn a_hidden_first_answer_redraws_at_once() {
        let tracker = ManualExposureTracker::new(Exposure::Covered);
        let mut tracking = Tracking::default();
        let (_changes, redraw) = started(&mut tracking, &tracker, ClientRect::new(0, 0, 8, 8));
        assert!(redraw);
        assert!(!tracking.exposure.should_render());
    }

    #[test]
    fn later_layouts_move_the_region_and_start_nothing() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let mut tracking = Tracking::default();
        let _changes = started(&mut tracking, &tracker, ClientRect::new(0, 0, 8, 8));
        let moved = ClientRect::new(4, 4, 12, 12);
        let placed = tracking.place(moved, || panic!("not asked again"), &tracker);
        assert!(matches!(placed, Placed::Kept));
        assert_eq!(tracker.watched(), vec![(WINDOW, moved)]);
        assert_eq!(tracker.wakes(), 1);
        // The same bounds at the next frame wake nothing.
        let _ = tracking.place(moved, || None, &tracker);
        assert_eq!(tracker.wakes(), 1);
    }

    #[test]
    fn a_window_without_a_native_handle_stays_unknown() {
        let tracker = ManualExposureTracker::new(Exposure::Covered);
        let mut tracking = Tracking::default();
        let placed = tracking.place(ClientRect::new(0, 0, 8, 8), || None, &tracker);
        assert!(matches!(placed, Placed::Kept));
        assert_eq!(tracker.watched(), Vec::<(NativeWindow, ClientRect)>::new());
        assert_eq!(tracking.exposure, Exposure::Unknown);
        assert!(tracking.exposure.should_render());
    }

    #[test]
    fn every_change_reaches_the_bridge_and_asks_for_a_redraw() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let mut tracking = Tracking::default();
        let (mut changes, _) = started(&mut tracking, &tracker, ClientRect::new(0, 0, 8, 8));
        assert_eq!(poll_now(changes.changed()), Poll::Pending);

        tracker.set(Exposure::Covered);
        let Poll::Ready(Some(covered)) = poll_now(changes.changed()) else {
            panic!("a change must be ready");
        };
        assert_eq!(covered, Exposure::Covered);
        assert!(tracking.set(covered));
        assert!(!tracking.exposure.should_render());
        // The same answer again changes nothing.
        assert!(!tracking.set(Exposure::Covered));

        // Uncovered: drawing resumes.
        tracker.set(Exposure::Visible);
        assert_eq!(
            poll_now(changes.changed()),
            Poll::Ready(Some(Exposure::Visible))
        );
        assert!(tracking.set(Exposure::Visible));
        assert!(tracking.exposure.should_render());
    }

    #[test]
    fn dropping_the_bridge_ends_the_watch_and_its_changes() {
        let tracker = ManualExposureTracker::new(Exposure::Visible);
        let mut tracking = Tracking::default();
        let (mut changes, _) = started(&mut tracking, &tracker, ClientRect::new(0, 0, 8, 8));
        drop(tracking);
        assert_eq!(tracker.watched(), Vec::<(NativeWindow, ClientRect)>::new());
        assert_eq!(poll_now(changes.changed()), Poll::Ready(None));
    }

    #[test]
    fn whole_pixels_at_scale_one_are_kept() {
        assert_eq!(
            client_rect(10.0, 20.0, 300.0, 200.0, 1.0),
            ClientRect::new(10, 20, 310, 220)
        );
    }

    #[test]
    fn logical_pixels_are_scaled_to_physical_ones() {
        assert_eq!(
            client_rect(10.0, 20.0, 300.0, 200.0, 2.0),
            ClientRect::new(20, 40, 620, 440)
        );
        assert_eq!(
            client_rect(100.0, 50.0, 800.0, 450.0, 1.5),
            ClientRect::new(150, 75, 1350, 750)
        );
    }

    #[test]
    fn partly_covered_pixels_are_rounded_outwards() {
        // 10.5 × 1.25 = 13.125 and (10.5 + 100.3) × 1.25 = 138.5.
        assert_eq!(
            client_rect(10.5, 10.5, 100.3, 100.3, 1.25),
            ClientRect::new(13, 13, 139, 139)
        );
    }

    #[test]
    fn negative_origins_are_rounded_outwards_too() {
        // An element scrolled partly out of the window.
        assert_eq!(
            client_rect(-10.4, -0.5, 20.0, 10.0, 1.0),
            ClientRect::new(-11, -1, 10, 10)
        );
    }

    #[test]
    fn negative_sizes_give_an_empty_rectangle() {
        let rect = client_rect(40.0, 40.0, -5.0, -5.0, 1.0);
        assert!(rect.is_empty());
        assert_eq!(rect, ClientRect::new(40, 40, 40, 40));
    }

    #[test]
    fn values_beyond_i32_saturate() {
        let rect = client_rect(0.0, 0.0, 1e12, f32::INFINITY, 1.0);
        assert_eq!(rect, ClientRect::new(0, 0, i32::MAX, i32::MAX));
        assert_eq!(client_rect(f32::NAN, 0.0, 1.0, 1.0, 1.0).left, 0);
    }
}
