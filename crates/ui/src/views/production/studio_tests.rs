//! Studio mode from the Production tab (TASK.md 5.7a, 5.7c): the
//! shortcuts turn it on, send the Preview to the Program on both canvases
//! or one, swap and turn it off, and a Tab and Enter reach Transition.
//! Ports that count what they are asked show that none of it opens the
//! preview again, records or streams: the Preview costs no capture and
//! no encoder. The view runs in GPUI's test window (ADR-0040), nothing on
//! screen.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::program::{
    CaptureTargets, PreviewFrame, PreviewStatus, ProgramPreview,
};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{DestinationId, SceneId};
use openrecord_domain::source::CaptureTarget;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::actions::{Shortcut, CANVAS, STUDIO_MODE, SWAP, TRANSITION};
use super::ProductionView;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// More Tab presses than the tab has stops.
const MOST_STOPS: usize = 80;
/// The tab's room at the smallest window and at a 1920 x 1080 window
/// (see `keyboard_flow_tests.rs`).
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1886.0, 1020.0)];

/// The ports that could open a capture or an encoder: the preview, the
/// recorder and the stream. Each answers at once and counts what it is
/// asked.
#[derive(Default)]
struct Counting {
    preview_running: AtomicBool,
    /// Starts of a stopped preview, which open its captures. A start
    /// while it runs only changes its size.
    preview_opens: AtomicUsize,
    preview_stops: AtomicUsize,
    record_starts: AtomicUsize,
    live_starts: AtomicUsize,
}

impl Counting {
    /// Opens, stops, recordings and streams so far.
    fn counts(&self) -> [usize; 4] {
        [
            self.preview_opens.load(Ordering::SeqCst),
            self.preview_stops.load(Ordering::SeqCst),
            self.record_starts.load(Ordering::SeqCst),
            self.live_starts.load(Ordering::SeqCst),
        ]
    }
}

impl ProgramPreview for Counting {
    fn status(&self) -> PreviewStatus {
        if self.preview_running.load(Ordering::SeqCst) {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {
        if !self.preview_running.swap(true, Ordering::SeqCst) {
            self.preview_opens.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn stop(&self) {
        if self.preview_running.swap(false, Ordering::SeqCst) {
            self.preview_stops.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        None
    }
}

impl CaptureTargets for Counting {
    fn displays(&self) -> Result<Vec<CaptureTarget>, String> {
        Ok(Vec::new())
    }

    fn windows(&self) -> Result<Vec<CaptureTarget>, String> {
        Ok(Vec::new())
    }
}

impl Recorder for Counting {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: None,
            problem: None,
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.record_starts.fetch_add(1, Ordering::SeqCst);
        Err(RecorderError::NotRecording)
    }

    fn pause(&self) -> Result<(), RecorderError> {
        Err(RecorderError::NotRecording)
    }

    fn resume(&self) -> Result<(), RecorderError> {
        Err(RecorderError::NotRecording)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

impl GoLive for Counting {
    fn status(&self) -> LiveStatus {
        LiveStatus::Ready { problem: None }
    }

    fn start(&self) -> Result<usize, LiveError> {
        self.live_starts.fetch_add(1, Ordering::SeqCst);
        Ok(0)
    }

    fn stop(&self) -> Result<(), LiveError> {
        Ok(())
    }

    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Ok(())
    }
}

/// Three scenes; Live is the active scene.
struct Scenes {
    service: Arc<SceneService>,
    live: SceneId,
    next: SceneId,
    other: SceneId,
}

/// The Production view over `ports`, with three scenes, in a window
/// `width` x `height`.
fn open(
    ports: &Arc<Counting>,
    width: f32,
    height: f32,
) -> (VisualTestContext, Entity<ProductionView>, Scenes) {
    let services = UiServices {
        preview: Arc::clone(ports) as Arc<dyn ProgramPreview>,
        capture_targets: Arc::clone(ports) as Arc<dyn CaptureTargets>,
        recorder: Arc::clone(ports) as Arc<dyn Recorder>,
        live: Arc::clone(ports) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    };
    let service = Arc::clone(&services.scenes.service);
    let scenes = Scenes {
        live: service.add_scene(Some("Live")).expect("a scene"),
        next: service.add_scene(Some("Next")).expect("a scene"),
        other: service.add_scene(Some("Other")).expect("a scene"),
        service,
    };
    assert_eq!(scenes.service.active(), Some(scenes.live));
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    (cx, view, scenes)
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key`, as a keyboard does, then draw.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 2);
}

/// Press a studio shortcut of the Production tab, from `actions.rs`.
fn press_shortcut(cx: &mut VisualTestContext, shortcut: Shortcut) {
    press(cx, shortcut.keys);
}

/// A scene picked in the scenes rail: the rail makes it the active scene.
fn pick(cx: &mut VisualTestContext, scenes: &Scenes, scene: SceneId) {
    scenes.service.set_active(scene).expect("a known scene");
    frames(cx, 2);
}

/// Programs and Previews, PC first.
fn studio(view: &Entity<ProductionView>, cx: &VisualTestContext) -> StudioState {
    view.read_with(cx, |view, cx| {
        let bar = view.studio.read(cx);
        let service = &bar.service;
        StudioState {
            enabled: service.is_enabled(),
            programs: [service.program(PC), service.program(MOBILE)],
            previews: [service.preview(PC), service.preview(MOBILE)],
            target: bar.target,
        }
    })
}

#[derive(Debug, PartialEq, Eq)]
struct StudioState {
    enabled: bool,
    programs: [Option<SceneId>; 2],
    previews: [Option<SceneId>; 2],
    target: CanvasTarget,
}

#[test]
fn the_shortcuts_run_studio_mode_on_both_canvases_and_open_nothing() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let ports = Arc::new(Counting::default());
        let (mut cx, view, scenes) = open(&ports, width, height);
        let (live, next, other) = (Some(scenes.live), Some(scenes.next), Some(scenes.other));
        let before = ports.counts();
        assert!(cx.debug_bounds("studio-bar").is_some(), "{case}");
        assert!(cx.debug_bounds("studio-transition").is_none(), "{case}");

        // On: each Preview starts as its Program.
        press_shortcut(&mut cx, STUDIO_MODE);
        let state = studio(&view, &cx);
        assert!(state.enabled, "{case}");
        assert_eq!(state.previews, [live; 2], "{case}");
        assert!(cx.debug_bounds("studio-transition").is_some(), "{case}");

        // A pick prepares both Previews; the Programs stay on air.
        pick(&mut cx, &scenes, scenes.next);
        let state = studio(&view, &cx);
        assert_eq!(state.previews, [next; 2], "{case}");
        assert_eq!(state.programs, [live; 2], "{case}");

        // Transition: both canvases together, by default.
        press_shortcut(&mut cx, TRANSITION);
        assert_eq!(studio(&view, &cx).programs, [next; 2], "{case}");

        // The PC canvas alone: a pick and a Transition leave Mobile be.
        press_shortcut(&mut cx, CANVAS);
        assert_eq!(studio(&view, &cx).target, CanvasTarget::One(PC), "{case}");
        pick(&mut cx, &scenes, scenes.other);
        press_shortcut(&mut cx, TRANSITION);
        let state = studio(&view, &cx);
        assert_eq!(state.previews, [other, next], "{case}");
        assert_eq!(state.programs, [other, next], "{case}");

        // The Mobile canvas alone: Swap sends Live on air there and puts
        // Next back in its Preview, which the stage then shows.
        press_shortcut(&mut cx, CANVAS);
        assert_eq!(
            studio(&view, &cx).target,
            CanvasTarget::One(MOBILE),
            "{case}"
        );
        pick(&mut cx, &scenes, scenes.live);
        press_shortcut(&mut cx, SWAP);
        let state = studio(&view, &cx);
        assert_eq!(state.programs, [other, live], "{case}");
        assert_eq!(state.previews, [other, next], "{case}");
        assert_eq!(scenes.service.active(), Some(scenes.next), "{case}");
        let mobile_line = view.read_with(&cx, |view, cx| view.studio.read(cx).canvas_line(MOBILE));
        assert_eq!(mobile_line, "Mobile: Preview Next, Program Live", "{case}");

        // Back to both, then off: both Programs stay on air.
        press_shortcut(&mut cx, CANVAS);
        assert_eq!(studio(&view, &cx).target, CanvasTarget::Both, "{case}");
        press_shortcut(&mut cx, STUDIO_MODE);
        let state = studio(&view, &cx);
        assert!(!state.enabled, "{case}");
        assert_eq!(state.programs, [other, live], "{case}");
        assert_eq!(state.previews, [None; 2], "{case}");

        // Out of studio mode a pick goes on air on the chosen canvases,
        // and Transition and Swap do nothing.
        pick(&mut cx, &scenes, scenes.other);
        assert_eq!(studio(&view, &cx).programs, [other; 2], "{case}");
        press_shortcut(&mut cx, TRANSITION);
        press_shortcut(&mut cx, SWAP);
        assert_eq!(studio(&view, &cx).programs, [other; 2], "{case}");

        // None of it opened the preview again, stopped it, recorded or
        // went live.
        assert_eq!(ports.counts(), before, "{case}");
    }
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press Tab until the control `pick` gives has the focus.
fn tab_to(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
    pick: fn(&super::studio::StudioFocus) -> FocusHandle,
    what: &str,
) {
    let target = view.read_with(cx, |view, cx| pick(&view.studio.read(cx).focus));
    for _ in 0..MOST_STOPS {
        if focused(cx).as_ref() == Some(&target) {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

#[test]
fn tab_and_enter_reach_the_studio_switch_and_transition() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let ports = Arc::new(Counting::default());
        let (mut cx, view, scenes) = open(&ports, width, height);
        let before = ports.counts();

        tab_to(&view, &mut cx, |focus| focus.mode.clone(), "Studio mode");
        press(&mut cx, "space");
        assert!(studio(&view, &cx).enabled, "{case}: Space turns it on");

        pick(&mut cx, &scenes, scenes.next);
        tab_to(
            &view,
            &mut cx,
            |focus| focus.transition.clone(),
            "Transition",
        );
        press(&mut cx, "enter");
        assert_eq!(
            studio(&view, &cx).programs,
            [Some(scenes.next); 2],
            "{case}: Enter sends the Preview on air"
        );

        // Right in the canvas choice picks PC alone.
        tab_to(&view, &mut cx, |focus| focus.canvas.clone(), "the canvases");
        press(&mut cx, "right");
        assert_eq!(studio(&view, &cx).target, CanvasTarget::One(PC), "{case}");

        assert_eq!(ports.counts(), before, "{case}");
    }
}
