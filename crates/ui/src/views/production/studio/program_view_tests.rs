//! The Program view beside the Preview (TASK.md 5.7a, ADR-0194): shown
//! only in studio mode, it draws the Program preview of the shared studio,
//! which the studio row drives; the stage's preview is not opened again
//! and nothing records or streams. Ports that count what they are asked
//! show it. The view runs in GPUI's test window (ADR-0040), nothing on
//! screen.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::ports::exposure::{
    Exposure, ExposureTracker, ManualExposureTracker, NativeWindow,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::{
    CaptureTargets, PreviewFrame, PreviewStatus, ProgramPreview,
};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::{CanvasSet, CanvasSetup, FrameRate};
use openrecord_domain::ids::{DestinationId, SceneId};
use openrecord_domain::source::CaptureTarget;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::super::actions::{STUDIO_MODE, TRANSITION};
use super::super::ProductionView;
use crate::exposure::TestNativeWindow;
use crate::services::{StudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// The tab's room at the smallest window and at a 1920 x 1080 window
/// (see `keyboard_flow_tests.rs`).
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1886.0, 1020.0)];

/// A preview that counts its starts, its stops and the times its frame
/// was asked for, and has one 4 x 2 frame.
#[derive(Default)]
pub(super) struct CountingPreview {
    running: AtomicBool,
    /// Starts of a stopped preview, which open its captures.
    opens: AtomicUsize,
    stops: AtomicUsize,
    reads: AtomicUsize,
    /// The refresh rate it was last told.
    refresh: Mutex<Option<FrameRate>>,
}

impl CountingPreview {
    pub(super) fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }

    pub(super) fn counts(&self) -> [usize; 2] {
        [
            self.opens.load(Ordering::SeqCst),
            self.stops.load(Ordering::SeqCst),
        ]
    }

    pub(super) fn running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl ProgramPreview for CountingPreview {
    fn shown_at(&self, refresh: Option<FrameRate>) {
        *self.refresh.lock().unwrap() = refresh;
    }

    fn status(&self) -> PreviewStatus {
        if self.running() {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {
        if !self.running.swap(true, Ordering::SeqCst) {
            self.opens.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn stop(&self) {
        if self.running.swap(false, Ordering::SeqCst) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.running().then(|| {
            Arc::new(PreviewFrame {
                width: 4,
                height: 2,
                bgra: Arc::from(vec![0x80; 32].into_boxed_slice()),
                sequence: 1,
            })
        })
    }
}

impl CaptureTargets for CountingPreview {
    fn displays(&self) -> Result<Vec<CaptureTarget>, String> {
        Ok(Vec::new())
    }

    fn windows(&self) -> Result<Vec<CaptureTarget>, String> {
        Ok(Vec::new())
    }
}

/// A recorder and a stream that count their starts.
#[derive(Default)]
pub(super) struct Outputs {
    pub(super) record_starts: AtomicUsize,
    pub(super) live_starts: AtomicUsize,
}

impl Recorder for Outputs {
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

impl GoLive for Outputs {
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

/// Makes the shared studio, or none, over the scene service.
type MakeStudio = fn(&Arc<SceneService>) -> Option<Arc<StudioService>>;

/// What a test reads back.
struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    stage: Arc<CountingPreview>,
    program: Arc<CountingPreview>,
    /// The Mobile canvas of the stage.
    prepared: Arc<CountingPreview>,
    preferences: Arc<dyn PreferencesStore>,
    outputs: Arc<Outputs>,
    /// What the window's regions answer; Visible until a test changes it.
    tracker: Arc<ManualExposureTracker>,
    studio: Option<Arc<StudioService>>,
    live: SceneId,
    next: SceneId,
}

/// The Production view, with two scenes, in a window `width` x
/// `height`; `studio` makes the shared studio over the scene service.
fn open(
    width: f32,
    height: f32,
    studio: impl FnOnce(&Arc<SceneService>) -> Option<Arc<StudioService>>,
) -> Opened {
    let stage = Arc::new(CountingPreview::default());
    let program = Arc::new(CountingPreview::default());
    let prepared = Arc::new(CountingPreview::default());
    let outputs = Arc::new(Outputs::default());
    let tracker = Arc::new(ManualExposureTracker::new(Exposure::Visible));
    let mut services = UiServices {
        exposure: Arc::clone(&tracker) as Arc<dyn ExposureTracker>,
        preview: Arc::clone(&stage) as Arc<dyn ProgramPreview>,
        capture_targets: Arc::clone(&stage) as Arc<dyn CaptureTargets>,
        recorder: Arc::clone(&outputs) as Arc<dyn Recorder>,
        live: Arc::clone(&outputs) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    };
    let scenes = Arc::clone(&services.scenes.service);
    let live = scenes.add_scene(Some("Live")).expect("a scene");
    let next = scenes.add_scene(Some("Next")).expect("a scene");
    let shared = studio(&scenes);
    services.studio = StudioServices {
        service: shared.clone(),
        program: Arc::clone(&program) as Arc<dyn ProgramPreview>,
        mobile_program: None,
        mobile_preview: Some(Arc::clone(&prepared) as Arc<dyn ProgramPreview>),
        stingers: None,
    };
    let preferences = Arc::clone(&services.preferences);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(TestNativeWindow(NativeWindow::from_raw(0x5a)));
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    Opened {
        cx,
        view,
        stage,
        program,
        prepared,
        preferences,
        outputs,
        tracker,
        studio: shared,
        live,
        next,
    }
}

pub(super) fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `keys`, as a keyboard does, then draw.
pub(super) fn press(cx: &mut VisualTestContext, keys: &'static str) {
    let keystroke = Keystroke::parse(keys).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 6);
}

/// The studio the row drives.
fn bar_studio(opened: &Opened) -> Arc<StudioService> {
    opened.view.read_with(&opened.cx, |view, cx| {
        Arc::clone(&view.studio.read(cx).service)
    })
}

#[test]
fn the_program_view_stands_beside_the_preview_in_studio_mode_only() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let mut o = open(width, height, |scenes| {
            Some(Arc::new(StudioService::new(Arc::clone(scenes))))
        });
        let shared = o.studio.clone().expect("a shared studio");
        assert!(Arc::ptr_eq(&bar_studio(&o), &shared), "{case}");
        let stage_before = o.stage.counts();
        assert!(o.stage.running(), "{case}: the stage runs its preview");
        assert!(o.cx.debug_bounds("program-well").is_none(), "{case}");
        assert_eq!(o.program.counts(), [0, 0], "{case}");

        // On: the Program view stands right of the Preview's PC canvas
        // and runs its preview.
        press(&mut o.cx, STUDIO_MODE.keys);
        assert!(shared.is_enabled(), "{case}: the shared studio is on");
        let well = o.cx.debug_bounds("program-well").expect("the Program well");
        let preview =
            o.cx.debug_bounds("preview-column")
                .expect("the Preview's column");
        assert!(
            well.origin.x >= preview.origin.x + preview.size.width,
            "{case}: {well:?} beside {preview:?}"
        );
        assert!(
            well.size.width > px(0.0) && well.size.height > px(0.0),
            "{case}"
        );
        let ratio = well.size.width / well.size.height;
        assert!((ratio - 16.0 / 9.0).abs() < 0.05, "{case}: {ratio}");
        assert_eq!(o.program.counts(), [1, 0], "{case}");

        // A pick prepares the Preview; Transition puts it on air in the
        // shared studio, which the Program view's preview follows.
        let scenes = o.view.read_with(&o.cx, |view, cx| {
            Arc::clone(view.studio.read(cx).service.scenes())
        });
        scenes.set_active(o.next).expect("a known scene");
        frames(&mut o.cx, 2);
        assert_eq!(shared.program(StudioCanvas::Pc), Some(o.live), "{case}");
        press(&mut o.cx, TRANSITION.keys);
        assert_eq!(shared.program(StudioCanvas::Pc), Some(o.next), "{case}");
        assert_eq!(o.program.counts(), [1, 0], "{case}: not opened again");

        // Off: the view leaves and its preview stops.
        press(&mut o.cx, STUDIO_MODE.keys);
        assert!(!shared.is_enabled(), "{case}");
        assert!(o.cx.debug_bounds("program-well").is_none(), "{case}");
        assert_eq!(o.program.counts(), [1, 1], "{case}");
        assert!(!o.program.running(), "{case}");

        // The stage's preview was neither opened again nor stopped, and
        // nothing recorded or streamed.
        assert_eq!(o.stage.counts(), stage_before, "{case}");
        assert_eq!(o.outputs.record_starts.load(Ordering::SeqCst), 0, "{case}");
        assert_eq!(o.outputs.live_starts.load(Ordering::SeqCst), 0, "{case}");
    }
}

#[test]
fn without_a_shared_studio_over_its_scenes_the_row_keeps_its_own_and_no_program_view() {
    let cases: [(&str, MakeStudio); 2] = [
        ("none", |_| None),
        ("another collection", |_| {
            Some(Arc::new(StudioService::new(Arc::new(
                SceneService::in_memory(),
            ))))
        }),
    ];
    for (case, studio) in cases {
        let mut o = open(SIZES[0].0, SIZES[0].1, studio);
        let own = bar_studio(&o);
        if let Some(other) = &o.studio {
            assert!(!Arc::ptr_eq(&own, other), "{case}");
        }
        press(&mut o.cx, STUDIO_MODE.keys);
        assert!(own.is_enabled(), "{case}");
        assert!(o.cx.debug_bounds("program-well").is_none(), "{case}");
        assert!(o.cx.debug_bounds("preview-column").is_none(), "{case}");
        assert!(o.cx.debug_bounds("stage-host").is_some(), "{case}");
        assert_eq!(o.program.counts(), [0, 0], "{case}");
    }
}

#[test]
fn the_program_view_stops_its_preview_while_its_well_cannot_be_seen() {
    let mut o = open(SIZES[1].0, SIZES[1].1, |scenes| {
        Some(Arc::new(StudioService::new(Arc::clone(scenes))))
    });
    press(&mut o.cx, STUDIO_MODE.keys);
    assert_eq!(o.program.counts(), [1, 0]);
    let watched = o.tracker.watched().len();
    assert!(
        watched >= 2,
        "the stage and the Program well are watched: {watched}"
    );

    // Minimised, a display turned off, a locked session: the Program's
    // preview stops, which closes the captures only it read, and stays
    // stopped; seen again, it starts again.
    for (round, hidden) in (1..).zip([
        Exposure::Minimized,
        Exposure::DisplayOff,
        Exposure::SessionLocked,
        Exposure::Covered,
    ]) {
        o.tracker.set(hidden);
        frames(&mut o.cx, 40);
        assert_eq!(o.program.counts(), [round, round], "{hidden:?} stopped it");
        assert!(!o.program.running(), "{hidden:?}");
        frames(&mut o.cx, 60);
        assert_eq!(
            o.program.counts(),
            [round, round],
            "{hidden:?}: stayed stopped"
        );

        o.tracker.set(Exposure::Visible);
        frames(&mut o.cx, 40);
        assert_eq!(
            o.program.counts(),
            [round + 1, round],
            "seen again after {hidden:?}"
        );
        assert!(o.program.running());
    }
    // Nothing recorded or streamed meanwhile.
    assert_eq!(o.outputs.record_starts.load(Ordering::SeqCst), 0);
    assert_eq!(o.outputs.live_starts.load(Ordering::SeqCst), 0);
}

/// Studio mode put back at startup (ADR-0273): a shared studio already in
/// studio mode when the window opens shows the Program view at once and
/// each canvas's Preview and Program as they were kept, and nothing
/// records or streams.
#[test]
fn a_studio_put_back_in_studio_mode_shows_its_program_view_at_once() {
    let (width, height) = SIZES[1];
    let mut o = open(width, height, |scenes| {
        let studio = Arc::new(StudioService::new(Arc::clone(scenes)));
        let next = scenes
            .snapshot()
            .scenes()
            .iter()
            .find(|scene| scene.name == "Next")
            .map(|scene| scene.id)
            .expect("the Next scene");
        // What restoring the kept studio does.
        studio.enter();
        studio
            .set_preview(CanvasTarget::One(StudioCanvas::Pc), next)
            .expect("a known scene");
        Some(studio)
    });
    frames(&mut o.cx, 2);
    assert!(o.cx.debug_bounds("program-well").is_some());
    assert_eq!(o.program.counts(), [1, 0]);
    let lines = o.view.read_with(&o.cx, |view, cx| {
        let bar = view.studio.read(cx);
        [
            bar.canvas_line(StudioCanvas::Pc),
            bar.canvas_line(StudioCanvas::Mobile),
        ]
    });
    assert_eq!(
        lines,
        [
            "PC: Preview Next, Program Live",
            "Mobile: Preview Live, Program Live"
        ]
    );
    assert_eq!(o.outputs.record_starts.load(Ordering::SeqCst), 0);
    assert_eq!(o.outputs.live_starts.load(Ordering::SeqCst), 0);
}

#[test]
fn the_mobile_canvas_of_the_stage_draws_while_it_is_in_use_and_switched_on() {
    let mut o = open(1886.0, 1020.0, |scenes| {
        Some(Arc::new(StudioService::new(Arc::clone(scenes))))
    });
    let studio = o.studio.clone().expect("a shared studio");
    // Out of studio mode, the standard canvases have a Mobile one.
    assert_eq!(o.prepared.counts(), [1, 0]);
    let well = o.cx.debug_bounds("stage-canvas-mobile").expect("the well");
    let inside =
        o.cx.debug_bounds("stage-mobile-preview")
            .expect("the picture's room");
    assert!(well.contains(&inside.center()), "{inside:?} in {well:?}");
    let stage = o.stage.counts();

    // Its switch, in the stage's header, turns it off and on again.
    assert!(o.cx.debug_bounds("preview-switch-mobile").is_some());
    studio.set_preview_on(StudioCanvas::Mobile, false);
    frames(&mut o.cx, 6);
    assert_eq!(o.prepared.counts(), [1, 1]);
    studio.set_preview_on(StudioCanvas::Mobile, true);
    frames(&mut o.cx, 6);
    assert_eq!(o.prepared.counts(), [2, 1]);

    // PC only, in Settings: it stops, and comes back with the canvas.
    let mut pc_only = CanvasSet::standard();
    pc_only.apply_setup(CanvasSetup::PcOnly).unwrap();
    o.preferences.save_canvas_set(Some(&pc_only)).unwrap();
    frames(&mut o.cx, 12);
    assert_eq!(o.prepared.counts(), [2, 2]);
    assert!(!o.prepared.running());
    o.preferences.save_canvas_set(None).unwrap();
    frames(&mut o.cx, 12);
    assert_eq!(o.prepared.counts(), [3, 2]);

    // Studio mode keeps it, for the scene being prepared.
    press(&mut o.cx, STUDIO_MODE.keys);
    assert_eq!(o.prepared.counts(), [3, 2]);
    assert_eq!(o.stage.counts(), stage, "the PC canvas is not opened again");

    // Covered, it stops with the stage.
    o.tracker.set(Exposure::Covered);
    frames(&mut o.cx, 60);
    assert!(!o.prepared.running());
}

#[test]
fn the_program_and_the_mobile_views_are_told_their_display_s_refresh_rate() {
    let mut o = open(SIZES[1].0, SIZES[1].1, |scenes| {
        Some(Arc::new(StudioService::new(Arc::clone(scenes))))
    });
    press(&mut o.cx, STUDIO_MODE.keys);
    let rate = Some(FrameRate { num: 144, den: 1 });
    o.tracker
        .set_refresh_rate(NativeWindow::from_raw(0x5a), rate);
    frames(&mut o.cx, 6);
    for (name, preview) in [("program", &o.program), ("mobile", &o.prepared)] {
        if preview.running() {
            assert_eq!(*preview.refresh.lock().unwrap(), rate, "{name}");
        }
    }
    assert!(o.program.running());
}
