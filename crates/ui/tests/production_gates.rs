//! The Production tab's two gates with cached views (ADR-0040, ADR-0041).
//!
//! The resource sampler (`SamplerGate`) and the preview stage's poller
//! (`ShowGate`) stop when the tab leaves the screen: each asks for a
//! redraw and stops when none follows. The scenes rail and the stage are
//! now drawn from their cache unless notified, so a frame that redraws the
//! Production view no longer redraws them by itself. This test checks
//! that both gates keep running while the tab is shown, through changes
//! of the shell, and still stop once Settings is shown: the sampler within
//! two ticks, the stage within its `HIDDEN_AFTER` (500 ms).
//!
//! The stage's gate reads the real clock, so the test waits real time
//! (about 1.5 s in all). GPUI's test window: nothing on screen.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{point, px, size, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus, ProgramPreview};
use openrecord_application::ports::resources::{ResourceMonitor, ResourceSnapshot};
use openrecord_ui::probe::{Snapshot, View};
use openrecord_ui::{Shell, Tab, ThemeSettings, UiServices};

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// Longer than the stage's `HIDDEN_AFTER`, on the real clock.
const PAST_HIDDEN: Duration = Duration::from_millis(700);

/// A preview that runs once started and counts its stops.
#[derive(Default)]
struct FakePreview {
    running: Mutex<bool>,
    stops: AtomicU64,
}

impl FakePreview {
    fn running(&self) -> std::sync::MutexGuard<'_, bool> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ProgramPreview for FakePreview {
    fn status(&self) -> PreviewStatus {
        if *self.running() {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {
        *self.running() = true;
    }

    fn stop(&self) {
        *self.running() = false;
        self.stops.fetch_add(1, Ordering::SeqCst);
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }
}

/// A resource monitor that counts its samples.
#[derive(Default)]
struct CountingMonitor {
    samples: AtomicU64,
}

impl ResourceMonitor for CountingMonitor {
    fn sample(&self) -> ResourceSnapshot {
        self.samples.fetch_add(1, Ordering::SeqCst);
        ResourceSnapshot::default()
    }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// The centre of the title-bar tab `tab`, from the layout figures of the
/// title bar (as `tests/tests/ui_render_cost.rs` computes it): the tabs
/// sit at its right end, before the window buttons on Windows (three of
/// 46 px after a 12 px gap) and a 16 px margin elsewhere; a tab is its
/// label (0.6 em a character at 13 px in the test text system) between
/// 12 px of padding, 4 px from the next; the window has a 1 px border.
fn tab_centre(tab: Tab) -> Point<Pixels> {
    let width = |tab: Tab| {
        let chars = f32::from(u8::try_from(tab.label().chars().count()).expect("a short label"));
        chars * 0.6 * 13.0 + 2.0 * 12.0
    };
    let right_room = if cfg!(target_os = "windows") {
        3.0 * 46.0 + 12.0
    } else {
        16.0
    };
    let mut right = WIDTH - 1.0 - right_room;
    for later in Tab::ALL[tab.index() + 1..].iter().rev() {
        right -= width(*later) + 4.0;
    }
    point(px(right - width(tab) / 2.0), px(30.0))
}

#[test]
fn both_gates_run_while_production_is_shown_and_stop_once_it_is_not() {
    let preview = Arc::new(FakePreview::default());
    let monitor = Arc::new(CountingMonitor::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
        resources: Arc::clone(&monitor) as Arc<dyn ResourceMonitor>,
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 60);
    assert!(*preview.running(), "the stage started the preview");

    // Shown: a change of the Production view alone (the chat drawer),
    // with no change of the shell, leaves the stage running past its
    // limit.
    let chat = if cfg!(target_os = "macos") {
        "cmd-shift-c"
    } else {
        "ctrl-shift-c"
    };
    let before = Snapshot::now();
    cx.simulate_keystrokes(chat);
    std::thread::sleep(PAST_HIDDEN);
    frames(&mut cx, 60);
    let drawn = Snapshot::now().since(&before);
    println!(
        "chat drawer: ProductionView {}, PreviewStage {}",
        drawn.renders(View::ProductionView),
        drawn.renders(View::PreviewStage)
    );
    assert!(
        drawn.renders(View::ProductionView) >= 1,
        "the drawer opened"
    );
    assert_eq!(
        preview.stops.load(Ordering::SeqCst),
        0,
        "a change of the Production view stopped the preview"
    );

    // Shown: changes of the shell keep both gates running, past the
    // stage's limit on the real clock and over several sampler ticks.
    let samples = monitor.samples.load(Ordering::SeqCst);
    for _ in 0..2 {
        shell.update(&mut cx, |_, cx| cx.notify());
        std::thread::sleep(PAST_HIDDEN);
        frames(&mut cx, 60);
    }
    assert_eq!(
        preview.stops.load(Ordering::SeqCst),
        0,
        "the stage stopped the preview while it was shown"
    );
    assert!(*preview.running());
    let shown = monitor.samples.load(Ordering::SeqCst) - samples;
    assert!(shown >= 2, "{shown} samples in 2 s shown");

    // Settings: the stage stops the preview once its limit passes, and the
    // sampler stops within two ticks.
    let at_switch = monitor.samples.load(Ordering::SeqCst);
    cx.simulate_click(tab_centre(Tab::Settings), Modifiers::none());
    frames(&mut cx, 6);
    std::thread::sleep(PAST_HIDDEN);
    frames(&mut cx, 6);
    assert_eq!(
        preview.stops.load(Ordering::SeqCst),
        1,
        "the stage stopped the preview once hidden"
    );
    frames(&mut cx, 120);
    let hidden = monitor.samples.load(Ordering::SeqCst);
    assert!(
        hidden - at_switch <= 2,
        "{} samples after Settings was shown",
        hidden - at_switch
    );
    frames(&mut cx, 180);
    assert_eq!(
        monitor.samples.load(Ordering::SeqCst),
        hidden,
        "the sampler stopped within two ticks"
    );
    assert_eq!(preview.stops.load(Ordering::SeqCst), 1);
    cx.quit();
}
