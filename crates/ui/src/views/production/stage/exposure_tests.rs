//! The preview stage gated on `Exposed` (ADR-0034, TASK.md 13.2d), in a
//! headless window: the Production view at 1440 x 900 over in-memory
//! services, nothing on screen.
//!
//! GPUI's test window has no native handle, so the probes report the
//! stand-in window of `TestNativeWindow`, and two manual trackers answer
//! for them: one for the Production tab's probe (the whole window), one
//! for the stage's (the PC canvas). The whole path runs: the probe's
//! watch, the task that applies the tracker's changes, the notify, the
//! stage's observer, its render and its poller.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker, ExposureWatch, ManualExposureTracker, NativeWindow,
};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus, ProgramPreview};
use openrecord_application::ports::resources::{ResourceMonitor, ResourceSnapshot};
use openrecord_domain::canvas::FrameRate;

use super::super::ProductionView;
use crate::exposure::TestNativeWindow;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// The stand-in native window.
const WINDOW: NativeWindow = NativeWindow::from_raw(0x2a);
/// Most frames a change may take to show: two seconds.
const PATIENCE: u32 = 120;

/// A preview that runs once started and counts its starts and stops.
#[derive(Default)]
struct FakePreview {
    running: Mutex<bool>,
    starts: AtomicU64,
    stops: AtomicU64,
    /// The refresh rate it was last told.
    refresh: Mutex<Option<FrameRate>>,
    /// The most its window presents, as it was last told.
    presented: Mutex<Option<FrameRate>>,
}

impl FakePreview {
    fn is_running(&self) -> bool {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn starts(&self) -> u64 {
        self.starts.load(Ordering::SeqCst)
    }

    fn stops(&self) -> u64 {
        self.stops.load(Ordering::SeqCst)
    }
}

impl ProgramPreview for FakePreview {
    fn shown_at(&self, refresh: Option<FrameRate>) {
        *self.refresh.lock().unwrap_or_else(PoisonError::into_inner) = refresh;
    }

    fn presented_at(&self, limit: Option<FrameRate>) {
        *self
            .presented
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = limit;
    }

    fn status(&self) -> PreviewStatus {
        if self.is_running() {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if !*running {
            self.starts.fetch_add(1, Ordering::SeqCst);
        }
        *running = true;
    }

    fn stop(&self) {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.stops.fetch_add(1, Ordering::SeqCst);
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }
}

/// A resource monitor that counts its samples: the Production tab's own
/// loop, which must not stop with the canvas.
#[derive(Default)]
struct CountingMonitor {
    samples: AtomicU64,
}

impl CountingMonitor {
    fn samples(&self) -> u64 {
        self.samples.load(Ordering::SeqCst)
    }
}

impl ResourceMonitor for CountingMonitor {
    fn sample(&self) -> ResourceSnapshot {
        self.samples.fetch_add(1, Ordering::SeqCst);
        ResourceSnapshot::default()
    }
}

/// Two manual trackers: `tab` answers for the probe over the whole
/// window (the Production tab's, laid out at its top left corner),
/// `canvas` for every other probe (the stage's, over the PC canvas).
struct SplitTracker {
    tab: ManualExposureTracker,
    canvas: ManualExposureTracker,
}

impl SplitTracker {
    fn new() -> Self {
        Self {
            tab: ManualExposureTracker::new(Exposure::Visible),
            canvas: ManualExposureTracker::new(Exposure::Visible),
        }
    }
}

impl ExposureTracker for SplitTracker {
    fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        if region.left == 0 && region.top == 0 {
            self.tab.watch(window, region)
        } else {
            self.canvas.watch(window, region)
        }
    }
}

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    preview: Arc<FakePreview>,
    monitor: Arc<CountingMonitor>,
    tracker: Arc<SplitTracker>,
}

/// The Production view alone in a 1440 x 900 window, its probes watched
/// by a split tracker answering Visible.
fn open() -> Opened {
    let preview = Arc::new(FakePreview::default());
    let monitor = Arc::new(CountingMonitor::default());
    let tracker = Arc::new(SplitTracker::new());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
        resources: Arc::clone(&monitor) as Arc<dyn ResourceMonitor>,
        exposure: Arc::clone(&tracker) as Arc<dyn ExposureTracker>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(TestNativeWindow(WINDOW));
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    Opened {
        cx,
        view,
        preview,
        monitor,
        tracker,
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(FRAME);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        frame(cx);
    }
}

/// Draw frames until `done` holds, at most [`PATIENCE`] of them. Returns
/// whether it held.
fn frames_until(cx: &mut VisualTestContext, done: impl Fn() -> bool) -> bool {
    for _ in 0..PATIENCE {
        if done() {
            return true;
        }
        frame(cx);
    }
    done()
}

/// The stage's answer, as its `Exposed` holds it.
fn stage_exposure(opened: &mut Opened) -> Exposure {
    let cx = &mut opened.cx;
    let stage = opened.view.read_with(cx, |view, _| view.stage.clone());
    let exposed = stage.read_with(cx, |stage, _| stage.exposed.clone());
    exposed.read_with(cx, |exposed, _| exposed.exposure())
}

#[test]
fn each_probe_watches_its_own_region_of_the_window() {
    let mut opened = open();
    frames(&mut opened.cx, 30);
    let tab = opened.tracker.tab.watched();
    let canvas = opened.tracker.canvas.watched();
    assert_eq!(tab.len(), 1, "the tab's probe: {tab:?}");
    assert_eq!(canvas.len(), 1, "the canvas's probe: {canvas:?}");
    let (window, region) = canvas[0];
    assert_eq!(window, WINDOW);
    let whole = tab[0].1;
    assert!(!region.is_empty());
    assert!(
        region.left > whole.left
            && region.top > whole.top
            && region.right < whole.right
            && region.bottom < whole.bottom,
        "the PC canvas {region:?} lies inside the window {whole:?}"
    );
    assert_eq!(stage_exposure(&mut opened), Exposure::Visible);
}

#[test]
fn a_covered_canvas_stops_the_preview_and_an_uncovered_one_starts_it_again() {
    let mut opened = open();
    let preview = Arc::clone(&opened.preview);
    assert!(
        frames_until(&mut opened.cx, || preview.is_running()),
        "the stage started the preview"
    );
    assert_eq!((preview.starts(), preview.stops()), (1, 0));

    // Other windows cover all of the PC canvas: the next poll stops the
    // preview, and it stays stopped while the canvas is covered.
    opened.tracker.canvas.set(Exposure::Covered);
    assert!(
        frames_until(&mut opened.cx, || preview.stops() == 1),
        "a covered canvas stopped the preview"
    );
    assert!(!preview.is_running());
    assert_eq!(stage_exposure(&mut opened), Exposure::Covered);
    // The tab can still be seen: its own loop keeps sampling, the
    // recorder's and the stream's status with it.
    let before = opened.monitor.samples();
    frames(&mut opened.cx, 150);
    assert_eq!(
        (preview.starts(), preview.stops()),
        (1, 1),
        "the preview stayed stopped while covered"
    );
    assert!(!preview.is_running());
    let sampled = opened.monitor.samples() - before;
    assert!(sampled >= 2, "{sampled} samples in 2.5 s with the tab seen");

    // Uncovered: the change redraws the stage, which starts it again.
    opened.tracker.canvas.set(Exposure::Visible);
    assert!(
        frames_until(&mut opened.cx, || preview.is_running()),
        "an uncovered canvas started the preview again"
    );
    assert_eq!((preview.starts(), preview.stops()), (2, 1));
    frames(&mut opened.cx, 60);
    assert_eq!(
        (preview.starts(), preview.stops()),
        (2, 1),
        "the preview kept running once uncovered"
    );
}

#[test]
fn every_hidden_answer_stops_the_preview() {
    let mut opened = open();
    let preview = Arc::clone(&opened.preview);
    assert!(frames_until(&mut opened.cx, || preview.is_running()));
    let hidden = [
        Exposure::Covered,
        Exposure::OffScreen,
        Exposure::Minimized,
        Exposure::Hidden,
        Exposure::Cloaked,
        Exposure::DisplayOff,
        Exposure::SessionLocked,
    ];
    for (stopped, exposure) in (1..).zip(hidden) {
        opened.tracker.canvas.set(exposure);
        assert!(
            frames_until(&mut opened.cx, || preview.stops() == stopped),
            "{exposure:?} stopped the preview"
        );
        assert!(!preview.is_running(), "{exposure:?}");
        // Unknown draws, as Visible does.
        let answer = if stopped % 2 == 0 {
            Exposure::Unknown
        } else {
            Exposure::Visible
        };
        opened.tracker.canvas.set(answer);
        assert!(
            frames_until(&mut opened.cx, || preview.is_running()),
            "{answer:?} after {exposure:?} started the preview again"
        );
    }
}

#[test]
fn the_preview_is_told_the_refresh_rate_of_its_window_s_display() {
    let mut opened = open();
    let preview = Arc::clone(&opened.preview);
    assert!(frames_until(&mut opened.cx, || preview.is_running()));
    let told = || {
        *preview
            .refresh
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    };
    assert_eq!(told(), None);
    for num in [60, 144] {
        let rate = Some(FrameRate { num, den: 1 });
        opened.tracker.canvas.set_refresh_rate(WINDOW, rate);
        assert!(frames_until(&mut opened.cx, || told() == rate), "{num}");
    }
    assert_eq!((preview.starts(), preview.stops()), (1, 0));
}

#[test]
fn the_preview_is_told_when_its_window_presents_less() {
    let mut opened = open();
    let preview = Arc::clone(&opened.preview);
    opened.cx.update(|window, _| window.activate_window());
    assert!(frames_until(&mut opened.cx, || preview.is_running()));
    let told = || {
        *preview
            .presented
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    };
    frames(&mut opened.cx, 10);
    assert_eq!(told(), None);
    opened.cx.deactivate_window();
    let thirty = Some(FrameRate { num: 30, den: 1 });
    assert!(frames_until(&mut opened.cx, || told() == thirty));
    // The focus again: every picture the display shows.
    opened.cx.update(|window, _| window.activate_window());
    assert!(frames_until(&mut opened.cx, || told().is_none()));
    assert_eq!((preview.starts(), preview.stops()), (1, 0));
}
