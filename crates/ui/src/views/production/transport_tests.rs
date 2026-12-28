//! The transport bar in a headless window (ADR-0040): the Production view
//! at 1440 x 900 over in-memory services and a recorder that records
//! nothing, drawn into memory, nothing on screen.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, DelayedStop, InstantDelayControl,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, OutputCounters, StreamFailure, StreamStatusPort,
};
use openrecord_application::ports::virtual_camera::{
    CameraName, SetupAvailability, SetupError, VideoFrame, VirtualCameraPort, VirtualCameraSetup,
    VirtualCameraStatus,
};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_application::services::live::NOT_IN_STREAM;
use openrecord_application::ApplicationError;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::controls::{LiveAction, RecordAction};
use super::sampling::SAMPLE_PERIOD;
use super::ProductionView;
use crate::locale::Language;
use crate::services::UiServices;
use crate::test_keys::{key_down, key_up};
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// The Record shortcut on the test platform's system.
const RECORD: &str = if cfg!(target_os = "macos") {
    "cmd-shift-r"
} else {
    "ctrl-shift-r"
};

/// A recorder that answers at once and writes nothing.
struct FakeRecorder {
    status: Mutex<RecorderStatus>,
    starts: AtomicUsize,
    stops: AtomicUsize,
}

impl FakeRecorder {
    fn with(status: RecorderStatus) -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(status),
            starts: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
        })
    }

    fn ready() -> RecorderStatus {
        RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: None,
            problem: None,
        }
    }

    fn set(&self, status: RecorderStatus) {
        *self.status.lock().expect("the status lock") = status;
    }

    fn set_paused(&self, to: bool) -> Result<(), RecorderError> {
        let mut status = self.status.lock().expect("the status lock");
        match &mut *status {
            RecorderStatus::Recording { paused, .. } => {
                *paused = to;
                Ok(())
            }
            _ => Err(RecorderError::NotRecording),
        }
    }
}

impl Recorder for FakeRecorder {
    fn status(&self) -> RecorderStatus {
        self.status.lock().expect("the status lock").clone()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        let path = PathBuf::from("Clip.mp4");
        self.set(RecorderStatus::Recording {
            path: path.clone(),
            recorded: Duration::ZERO,
            note: None,
            paused: false,
        });
        Ok(path)
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.set_paused(true)
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.set_paused(false)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.set(Self::ready());
        Ok(RecordedFile {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::ZERO,
            bytes: 0,
            frames: 0,
            dropped: 0,
            complete: true,
        })
    }
}

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
}

fn open(recorder: &Arc<FakeRecorder>) -> Opened {
    open_at(recorder, 1440.0, 900.0)
}

fn open_at(recorder: &Arc<FakeRecorder>, width: f32, height: f32) -> Opened {
    let mut app = TestAppContext::single();
    let services = UiServices {
        recorder: Arc::clone(recorder) as Arc<dyn Recorder>,
        ..UiServices::in_memory()
    };
    services.scenes.service.add_scene(None).unwrap();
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
    Opened { cx, view }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key`, as a keyboard does: a button acts on the
/// release.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Move the focus onto the Record control, then draw.
fn focus_record(view: &Entity<ProductionView>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.record.focus(window, cx));
    });
    frames(cx, 1);
    let focused = cx.update(|window, cx| {
        view.read_with(cx, |view, _| view.transport.record.is_focused(window))
    });
    assert!(focused, "Record takes the focus");
}

fn shortcut_action(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
) -> Option<RecordAction> {
    view.read_with(cx, |view, _| view.record.shortcut_action())
}

#[test]
fn the_record_shortcut_starts_and_stops_and_the_timer_shows_meanwhile() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, view } = open(&recorder);
    assert_eq!(shortcut_action(&view, &mut cx), Some(RecordAction::Start));
    assert_eq!(cx.debug_bounds("record-timer"), None);

    press(&mut cx, RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
    assert_eq!(shortcut_action(&view, &mut cx), Some(RecordAction::Stop));
    let shown = view.read_with(&cx, |view, _| view.record.shown.clone());
    assert_eq!(shown.label.as_ref(), "Stop");
    assert_eq!(shown.elapsed.as_deref(), Some("0:00"));
    assert!(
        cx.debug_bounds("record-timer").is_some(),
        "no timer while recording"
    );

    press(&mut cx, RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
    assert_eq!(shortcut_action(&view, &mut cx), Some(RecordAction::Start));
    assert_eq!(cx.debug_bounds("record-timer"), None);
}

/// The key repeats after a while, and a recording starts and stops in
/// less time than that.
#[test]
fn holding_the_record_shortcut_acts_once_until_it_is_released() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, .. } = open(&recorder);
    let done = || {
        (
            recorder.starts.load(Ordering::SeqCst),
            recorder.stops.load(Ordering::SeqCst),
        )
    };
    let hold = |cx: &mut VisualTestContext| {
        key_down(cx, RECORD, false);
        frames(cx, 30);
        for _ in 0..40 {
            key_down(cx, RECORD, true);
            frames(cx, 2);
        }
    };
    hold(&mut cx);
    assert_eq!(done(), (1, 0), "held, it starts once");
    key_up(&mut cx, RECORD);
    hold(&mut cx);
    assert_eq!(done(), (1, 1), "held again, it stops once");
    key_up(&mut cx, RECORD);
    key_down(&mut cx, RECORD, false);
    frames(&mut cx, 2);
    assert_eq!(done(), (2, 1), "and a new press starts again");
}

#[test]
fn the_record_shortcut_does_nothing_while_recording_is_unavailable() {
    let recorder = FakeRecorder::with(RecorderStatus::Unavailable {
        reason: "No encoder.".into(),
    });
    let Opened { mut cx, view } = open(&recorder);
    assert_eq!(shortcut_action(&view, &mut cx), None);
    press(&mut cx, RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 0);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 0);
}

#[test]
fn enter_on_the_focused_record_control_starts_a_recording() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, view } = open(&recorder);
    focus_record(&view, &mut cx);
    press(&mut cx, "enter");
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
}

#[test]
fn enter_on_a_disabled_control_does_nothing_and_tab_moves_on() {
    let recorder = FakeRecorder::with(RecorderStatus::Unavailable {
        reason: "No encoder.".into(),
    });
    let Opened { mut cx, view } = open(&recorder);
    focus_record(&view, &mut cx);
    press(&mut cx, "enter");
    press(&mut cx, "space");
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 0);

    // Tab moves on from Record to the next control of the bar.
    cx.simulate_keystrokes("tab");
    let moved = cx.update(|window, cx| {
        view.read_with(cx, |view, _| view.transport.camera.is_focused(window))
    });
    assert!(moved, "Tab goes from Record to the virtual camera");
}

#[test]
fn the_smallest_window_fits_the_bar_with_a_recording_running() {
    // The window's smallest size (`app.rs`), less the shell's border and
    // padding around the tab: about 926 x 540.
    // The widest time the timer shows: 99:59:59.
    let recorder = FakeRecorder::with(RecorderStatus::Recording {
        path: PathBuf::from("Clip.mp4"),
        recorded: Duration::from_secs(99 * 3_600 + 59 * 60 + 59),
        note: None,
        paused: false,
    });
    let Opened { mut cx, .. } = open_at(&recorder, 926.0, 540.0);
    assert!(
        cx.debug_bounds("record-timer").is_some(),
        "the timer is drawn"
    );
    let menu = cx
        .debug_bounds("layout-menu-button")
        .expect("the layout menu button is drawn");
    assert!(f32::from(menu.right()) <= 926.0, "{menu:?}");
    // The status line takes what is left: 25 px measured here, an
    // ellipsis. Its sentence stays in its accessible name.
    assert!(cx.debug_bounds("transport-status").is_some());
}

#[test]
fn a_tooltip_in_the_bar_opens_above_its_control() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, view } = open(&recorder);
    // The keyboard moves the focus to Replay: a key, then the focus.
    press(&mut cx, "tab");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.replay.focus(window, cx));
    });
    frames(&mut cx, 2);
    let replay = cx.debug_bounds("replay").expect("Replay is drawn");
    let tip = cx.debug_bounds("tooltip").expect("the tooltip shows");
    assert!(tip.bottom() <= replay.top(), "{tip:?} covers {replay:?}");
}

#[test]
fn show_in_folder_is_a_tab_stop_after_a_recording_and_goes_at_the_next_start() {
    let recorder = FakeRecorder::with(RecorderStatus::Ready {
        setup: "Primary display.".into(),
        last: Some(RecordedFile {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::from_secs(3),
            bytes: 1,
            frames: 90,
            dropped: 0,
            complete: true,
        }),
        problem: None,
    });
    let Opened { mut cx, view } = open(&recorder);
    assert!(
        cx.debug_bounds("show-in-folder").is_some(),
        "Show in folder is drawn after a recording"
    );

    // Tab reaches it from Record, past the other controls of the bar.
    focus_record(&view, &mut cx);
    let on_follow_up = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            view.read_with(cx, |view, _| view.transport.follow_up.is_focused(window))
        })
    };
    let mut reached = false;
    for _ in 0..12 {
        press(&mut cx, "tab");
        frames(&mut cx, 1);
        if on_follow_up(&mut cx) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab reaches Show in folder");

    // The next start takes it away; the focus comes back to the view, so
    // the Record shortcut still stops the recording.
    press(&mut cx, RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
    assert_eq!(cx.debug_bounds("show-in-folder"), None);
    press(&mut cx, RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
}

#[test]
fn the_timer_pauses_then_resumes_the_recording() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, view } = open(&recorder);
    assert!(
        cx.debug_bounds("record-timer").is_none(),
        "no timer, so no Pause, before a recording"
    );
    let record = cx.debug_bounds("record").expect("Record is drawn");
    cx.simulate_click(record.center(), Modifiers::none());
    frames(&mut cx, 2);
    let toggle = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            view.read_with(cx, |view, _| {
                view.record.shown.pause.as_ref().map(|toggle| toggle.label)
            })
        })
    };
    assert_eq!(toggle(&mut cx), Some("Pause"));
    // The timer is Pause.
    let pause = cx.debug_bounds("record-timer").expect("the timer is drawn");

    cx.simulate_click(pause.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert!(matches!(
        recorder.status(),
        RecorderStatus::Recording { paused: true, .. }
    ));
    assert_eq!(toggle(&mut cx), Some("Resume"));
    let line = cx.update(|_, cx| view.read_with(cx, |view, _| view.record.shown.idle.clone()));
    assert_eq!(line.as_deref(), Some("Paused: Clip.mp4"));

    let resume = cx.debug_bounds("record-timer").expect("the timer is drawn");
    cx.simulate_click(resume.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert!(matches!(
        recorder.status(),
        RecorderStatus::Recording { paused: false, .. }
    ));
    assert_eq!(toggle(&mut cx), Some("Pause"));
    // From the keyboard: a key, then the focus on the timer, then Enter.
    press(&mut cx, "tab");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.pause.focus(window, cx));
    });
    frames(&mut cx, 2);
    press(&mut cx, "enter");
    frames(&mut cx, 2);
    assert_eq!(toggle(&mut cx), Some("Resume"));
    // Neither press started or stopped anything.
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 0);
}

#[test]
fn a_click_on_record_starts_once_and_leaves_the_focus_where_it_was() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, view } = open(&recorder);
    let before = cx.update(|window, cx| window.focused(cx));
    let record = cx.debug_bounds("record").expect("Record is drawn");
    cx.simulate_click(record.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
    let on_record = cx.update(|window, cx| {
        view.read_with(cx, |view, _| view.transport.record.is_focused(window))
    });
    assert!(!on_record, "the press keeps the focus off Record");
    let after = cx.update(|window, cx| window.focused(cx));
    assert_eq!(before, after);
}

/// A setup that could install, and counts the attempts instead.
#[derive(Default)]
struct CountingSetup {
    installs: AtomicUsize,
}

impl VirtualCameraSetup for CountingSetup {
    fn availability(&self) -> SetupAvailability {
        SetupAvailability::Available
    }

    fn install(&self) -> Result<(), SetupError> {
        self.installs.fetch_add(1, Ordering::SeqCst);
        Err(SetupError::Declined)
    }

    fn uninstall(&self) -> Result<(), SetupError> {
        Err(SetupError::Declined)
    }
}

#[test]
fn enter_on_the_camera_control_opens_the_setup_dialog_and_escape_gives_the_keys_back() {
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let setup = Arc::new(CountingSetup::default());
    let mut app = TestAppContext::single();
    let services = UiServices {
        recorder: Arc::clone(&recorder) as Arc<dyn Recorder>,
        camera_setup: Arc::clone(&setup) as Arc<dyn VirtualCameraSetup>,
        ..UiServices::in_memory()
    };
    services.scenes.service.add_scene(None).unwrap();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    // The camera as a port reports it while its component is missing.
    // Only activating the view reads the port, so this status stays.
    view.update(&mut cx, |view, _| {
        view.camera.status = Some(VirtualCameraStatus::NotInstalled {
            reason: "The camera component is not installed.".into(),
        });
        view.camera.setup_offered = true;
    });
    frames(&mut cx, 1);

    // The control is a Tab stop; Enter on it opens the dialog, and the
    // dialog's name field takes the focus from it.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.camera.focus(window, cx));
    });
    frames(&mut cx, 1);
    press(&mut cx, "enter");
    frames(&mut cx, 4);
    let field_focused = cx.update(|window, cx| {
        view.read_with(cx, |view, cx| {
            view.camera_setup
                .as_ref()
                .map(|setup| setup.field_is_focused(window, cx))
        })
    });
    assert_eq!(
        field_focused,
        Some(true),
        "the dialog opens with its field focused"
    );
    assert_eq!(
        setup.installs.load(Ordering::SeqCst),
        0,
        "opening asks nothing"
    );

    // Escape closes it without installing, and the view takes the focus
    // back: the Record shortcut works again.
    press(&mut cx, "escape");
    frames(&mut cx, 4);
    let open = view.read_with(&cx, |view, _| view.camera_setup.is_some());
    assert!(!open, "Escape closes the dialog");
    let on_view =
        cx.update(|window, cx| view.read_with(cx, |view, _| view.focus.is_focused(window)));
    assert!(
        on_view,
        "the view takes the focus back from the closed field"
    );
    assert_eq!(setup.installs.load(Ordering::SeqCst), 0);
    press(&mut cx, RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
}

/// A running camera whose watcher gets no picture for the reason a test
/// sets.
#[derive(Default)]
struct DarkCamera {
    problem: Mutex<Option<String>>,
}

impl VirtualCameraPort for DarkCamera {
    fn status(&self) -> VirtualCameraStatus {
        VirtualCameraStatus::Running
    }

    fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn push_frame(&self, _frame: &VideoFrame) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn problem(&self) -> Option<String> {
        self.problem.lock().expect("the problem lock").clone()
    }
}

#[test]
fn a_running_camera_that_shows_no_picture_says_why_until_it_does() {
    let camera = Arc::new(DarkCamera::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        recorder: FakeRecorder::with(FakeRecorder::ready()),
        virtual_camera: Arc::clone(&camera) as Arc<dyn VirtualCameraPort>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    let said = |cx: &mut VisualTestContext, language| {
        view.read_with(cx, |view, _| {
            let trouble = view.camera.trouble()?;
            Some(trouble.said_in(language))
        })
    };
    assert_eq!(said(&mut cx, Language::English), None);

    // It broke while the view was open: no press asks for the status.
    *camera.problem.lock().unwrap() = Some("The canvas could not be made.".into());
    cx.executor().advance_clock(SAMPLE_PERIOD);
    frames(&mut cx, 1);
    assert_eq!(
        said(&mut cx, Language::English).as_deref(),
        Some("The virtual camera shows no picture: The canvas could not be made.")
    );
    let french = said(&mut cx, Language::French).expect("said in French too");
    assert!(french.starts_with("La caméra virtuelle"), "{french}");
    assert!(!french.contains("canvas could"), "{french}");

    *camera.problem.lock().unwrap() = None;
    cx.executor().advance_clock(SAMPLE_PERIOD);
    frames(&mut cx, 1);
    assert_eq!(said(&mut cx, Language::English), None);
}

/// A Go Live control that answers at once and streams nothing. A retry
/// is counted, and turns the destination to connecting in `stream`.
struct FakeLive {
    status: Mutex<LiveStatus>,
    starts: AtomicUsize,
    stops: AtomicUsize,
    retried: Mutex<Vec<DestinationId>>,
    /// Each channel stopped (`false`) or started (`true`) alone.
    switched: Mutex<Vec<(DestinationId, bool)>>,
    /// The channels the stream was not started for.
    outside: Mutex<Vec<DestinationId>>,
    stream: Arc<FakeStream>,
    /// How far behind Instant Delay keeps the viewers.
    behind: Duration,
    /// The time left once the stream was asked to play out what it holds.
    finishing: Mutex<Option<Duration>>,
}

impl FakeLive {
    fn ready() -> Arc<Self> {
        Self::with(LiveStatus::Ready { problem: None })
    }

    fn with(status: LiveStatus) -> Arc<Self> {
        Self::behind(status, Duration::ZERO)
    }

    /// With Instant Delay keeping the viewers `behind`.
    fn behind(status: LiveStatus, behind: Duration) -> Arc<Self> {
        Arc::new(Self {
            behind,
            finishing: Mutex::default(),
            status: Mutex::new(status),
            starts: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
            retried: Mutex::new(Vec::new()),
            switched: Mutex::new(Vec::new()),
            outside: Mutex::new(Vec::new()),
            stream: Arc::new(FakeStream::default()),
        })
    }

    fn switched(&self) -> Vec<(DestinationId, bool)> {
        self.switched.lock().expect("the switch lock").clone()
    }

    /// As Go Live answers for a channel its stream does not hold.
    fn inside(&self, id: DestinationId) -> Result<(), LiveError> {
        if self.outside.lock().expect("the outsiders").contains(&id) {
            return Err(LiveError::Failed(NOT_IN_STREAM.to_owned()));
        }
        Ok(())
    }

    fn retried(&self) -> Vec<DestinationId> {
        self.retried.lock().expect("the retry lock").clone()
    }

    fn set(&self, status: LiveStatus) {
        *self.status.lock().expect("the status lock") = status;
    }
}

impl InstantDelayControl for FakeLive {
    fn readout(&self) -> DelayReadout {
        DelayReadout {
            current: self.behind,
            ..DelayReadout::OFF
        }
    }

    fn command(&self, _: DelayCommand, _: bool) -> Result<(), DelayCommandError> {
        Ok(())
    }

    fn finishing(&self) -> Option<Duration> {
        *self.finishing.lock().expect("the countdown")
    }
}

impl GoLive for FakeLive {
    fn stop_delayed(
        &self,
        stop: DelayedStop,
        destination: Option<DestinationId>,
    ) -> Result<(), LiveError> {
        assert_eq!((stop, destination), (DelayedStop::Finish, None));
        *self.finishing.lock().expect("the countdown") = Some(self.behind);
        Ok(())
    }

    fn status(&self) -> LiveStatus {
        self.status.lock().expect("the status lock").clone()
    }

    fn start(&self) -> Result<usize, LiveError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        self.set(LiveStatus::Live { destinations: 1 });
        Ok(1)
    }

    fn stop(&self) -> Result<(), LiveError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.set(LiveStatus::Ready { problem: None });
        Ok(())
    }

    fn retry(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.retried
            .lock()
            .expect("the retry lock")
            .push(destination);
        self.inside(destination)?;
        self.stream.set(destination, LinkStatus::Connecting, None);
        Ok(())
    }

    fn stop_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.switched
            .lock()
            .expect("the switch lock")
            .push((destination, false));
        self.inside(destination)?;
        self.stream.set(destination, LinkStatus::Stopped, None);
        Ok(())
    }

    fn start_destination(&self, destination: DestinationId) -> Result<(), LiveError> {
        self.switched
            .lock()
            .expect("the switch lock")
            .push((destination, true));
        self.inside(destination)?;
        self.stream.set(destination, LinkStatus::Connecting, None);
        Ok(())
    }
}

/// The stream's status per destination, as a test sets it.
#[derive(Default)]
struct FakeStream {
    statuses: Mutex<Vec<DestinationStatus>>,
}

impl FakeStream {
    /// Show `status` for `destination`, live for `live_for` seconds.
    fn set(&self, destination: DestinationId, status: LinkStatus, live_for: Option<u64>) {
        let fresh = DestinationStatus {
            destination,
            status,
            counters: OutputCounters::default(),
            live_for: live_for.map(Duration::from_secs),
        };
        let mut statuses = self.statuses.lock().expect("the status lock");
        match statuses
            .iter_mut()
            .find(|status| status.destination == destination)
        {
            Some(status) => *status = fresh,
            None => statuses.push(fresh),
        }
    }
}

impl StreamStatusPort for FakeStream {
    fn statuses(&self) -> Vec<DestinationStatus> {
        self.statuses.lock().expect("the status lock").clone()
    }

    fn subscribe(&self) -> crossbeam_channel::Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

/// The view over `live`, with one channel, switched on when `enabled`.
fn open_live(live: &Arc<FakeLive>, enabled: bool) -> Opened {
    open_channels(
        live,
        &FakeRecorder::with(FakeRecorder::ready()),
        &[enabled],
        (1440.0, 900.0),
    )
    .0
}

/// The view over `live`, its stream and `recorder`, with one channel
/// per entry of `enabled`, named "Sample 1", "Sample 2" and so on, in a
/// window `size` large. Returns the channels' identifiers too.
fn open_channels(
    live: &Arc<FakeLive>,
    recorder: &Arc<FakeRecorder>,
    enabled: &[bool],
    (width, height): (f32, f32),
) -> (Opened, Vec<DestinationId>) {
    let services = UiServices {
        live: Arc::clone(live) as Arc<dyn GoLive>,
        stream_status: Arc::clone(&live.stream) as Arc<dyn StreamStatusPort>,
        recorder: Arc::clone(recorder) as Arc<dyn Recorder>,
        instant_delay: (!live.behind.is_zero())
            .then(|| Arc::clone(live) as Arc<dyn InstantDelayControl>),
        ..UiServices::in_memory()
    };
    services.scenes.service.add_scene(None).unwrap();
    let ids = enabled
        .iter()
        .enumerate()
        .map(|(index, enabled)| {
            services
                .destination_service
                .add(
                    &DestinationDraft {
                        platform: PlatformId::custom(),
                        channel: format!("Sample {}", index + 1),
                        protocol: Protocol::Rtmp,
                        ingest_url: Some("rtmp://127.0.0.1/live".to_owned()),
                        enabled: *enabled,
                    },
                    None,
                )
                .expect("the channel is added")
        })
        .collect();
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
    (Opened { cx, view }, ids)
}

fn go_live_label(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> gpui::SharedString {
    view.read_with(cx, |view, _| {
        view.live.shown(view.channels.enabled_count()).label.clone()
    })
}

#[test]
fn go_live_starts_the_stream_then_ends_it() {
    let live = FakeLive::ready();
    let Opened { mut cx, view } = open_live(&live, true);
    assert_eq!(go_live_label(&view, &mut cx), "Go Live");
    let button = cx.debug_bounds("go-live").expect("Go Live is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(live.starts.load(Ordering::SeqCst), 1);
    assert_eq!(go_live_label(&view, &mut cx), "End Live");

    // The press asks; Escape, a press elsewhere and Cancel end nothing.
    press_on(&mut cx, "go-live");
    assert!(cx.debug_bounds("end-live").is_some());
    cx.simulate_keystrokes("escape");
    frames(&mut cx, 3);
    assert_eq!(cx.debug_bounds("end-live"), None);
    for closes in ["preview", "end-live-keep"] {
        press_on(&mut cx, "go-live");
        if closes == "preview" {
            cx.simulate_click(gpui::point(px(720.0), px(300.0)), Modifiers::none());
            frames(&mut cx, 3);
        } else {
            press_on(&mut cx, closes);
        }
        assert_eq!(cx.debug_bounds("end-live"), None, "{closes}");
    }
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
    assert_eq!(go_live_label(&view, &mut cx), "End Live");

    press_on(&mut cx, "go-live");
    press_on(&mut cx, "end-live-confirm");
    assert_eq!(live.stops.load(Ordering::SeqCst), 1);
    assert_eq!(go_live_label(&view, &mut cx), "Go Live");
    assert_eq!(live.starts.load(Ordering::SeqCst), 1);
}

/// Click what `selector` names, and draw what follows.
fn press_on(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).expect(selector).center();
    cx.simulate_click(at, Modifiers::none());
    frames(cx, 3);
}

#[test]
fn a_delayed_stream_plays_out_with_a_countdown_unless_it_is_cut() {
    let minute = Duration::from_secs(60);
    let live = FakeLive::behind(LiveStatus::Live { destinations: 1 }, minute);
    let Opened { mut cx, view } = open_live(&live, true);
    cx.simulate_accessibility_activation();
    sample(&mut cx);
    press_on(&mut cx, "go-live");
    let tree = drawn(&mut cx);
    assert!(tree.contains("Viewers are 1:00 behind."), "{tree}");
    press_on(&mut cx, "end-live-confirm");
    // It plays on, and the button counts down.
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
    assert_eq!(go_live_label(&view, &mut cx), "Ends in 1:00");
    *live.finishing.lock().unwrap() = Some(Duration::from_secs(42));
    sample(&mut cx);
    assert_eq!(go_live_label(&view, &mut cx), "Ends in 0:42");

    // A press asks whether to cut; letting it finish changes nothing.
    press_on(&mut cx, "go-live");
    let tree = drawn(&mut cx);
    assert!(tree.contains("Viewers still have 0:42 to see."), "{tree}");
    press_on(&mut cx, "end-live-keep");
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
    press_on(&mut cx, "go-live");
    press_on(&mut cx, "end-live-confirm");
    assert_eq!(live.stops.load(Ordering::SeqCst), 1);
}

#[test]
fn the_question_goes_when_the_stream_ends_by_itself() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 1 });
    let Opened { mut cx, view } = open_live(&live, true);
    sample(&mut cx);
    press_on(&mut cx, "go-live");
    assert!(cx.debug_bounds("end-live").is_some());
    live.set(LiveStatus::Ready { problem: None });
    sample(&mut cx);
    assert_eq!(cx.debug_bounds("end-live"), None);
    assert_eq!(go_live_label(&view, &mut cx), "Go Live");
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
}

#[test]
fn go_live_does_nothing_with_every_channel_off() {
    let live = FakeLive::ready();
    let Opened { mut cx, view } = open_live(&live, false);
    let button = cx.debug_bounds("go-live").expect("Go Live is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(live.starts.load(Ordering::SeqCst), 0);
    let reason = view.read_with(&cx, |view, _| {
        view.live
            .shown(view.channels.enabled_count())
            .availability
            .reason
            .clone()
    });
    assert_eq!(reason.as_deref(), Some("Turn on a channel first."));
}

#[test]
fn go_live_waits_for_a_scene_and_follows_its_removal() {
    let live = FakeLive::ready();
    let Opened { mut cx, view } = open_live(&live, true);
    let scenes = cx.update(|_, cx| Arc::clone(&cx.global::<UiServices>().scenes.service));
    let press_go_live = |cx: &mut VisualTestContext| {
        let button = cx.debug_bounds("go-live").expect("Go Live is drawn");
        cx.simulate_click(button.center(), Modifiers::none());
        frames(cx, 2);
    };
    let scene = scenes.active().expect("the scene of the rig");
    scenes.remove_scene(scene).unwrap();
    cx.run_until_parked();
    frames(&mut cx, 2);
    press_go_live(&mut cx);
    assert_eq!(live.starts.load(Ordering::SeqCst), 0);
    let reason = view.read_with(&cx, |view, _| {
        view.live.shown(1).availability.reason.clone()
    });
    assert_eq!(reason.as_deref(), Some("Add a scene first."));
    scenes.add_scene(None).unwrap();
    cx.run_until_parked();
    frames(&mut cx, 2);
    press_go_live(&mut cx);
    assert_eq!(live.starts.load(Ordering::SeqCst), 1);
}

// ----- the stream's status per channel (TASK.md 9.5a) ------------------------

/// Let the sampler read the ports once more, then draw.
fn sample(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(SAMPLE_PERIOD);
    cx.run_until_parked();
    frames(cx, 2);
}

/// The accessibility tree of the last frame, as JSON.
fn drawn(cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| window.debug_a11y_tree_json())
        .expect("accessibility is on")
}

/// A selector made at run time, for `debug_bounds`.
fn selector(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn retry_of(id: DestinationId) -> &'static str {
    selector(format!("channel-retry-{}", id.get()))
}

fn live_at(kbps: u32) -> LinkStatus {
    LinkStatus::Live {
        bitrate_kbps: kbps,
        dropped_frames: 0,
        congested: false,
    }
}

fn row_detail(view: &Entity<ProductionView>, cx: &mut VisualTestContext, index: usize) -> String {
    view.read_with(cx, |view, _| view.channels.rows()[index].detail.to_string())
}

fn shown_summary(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, _| {
        view.live.summary().map(|summary| summary.label.to_string())
    })
}

#[test]
fn each_channel_draws_its_stream_status_and_the_bar_sums_them_up() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true, false], (1440.0, 900.0));
    cx.simulate_accessibility_activation();
    let (first, second) = (ids[0], ids[1]);
    live.stream.set(second, live_at(6_150), Some(65));

    let cases = [
        (
            LinkStatus::Connecting,
            None,
            "Connecting · Custom server · RTMP",
            "Live · 6.2 Mbps, on 1 of 2 channels",
        ),
        (
            live_at(2_500),
            Some(3_725),
            "Live 1:02:05 · 2.5 Mbps",
            "Live · 8.7 Mbps, on 2 of 2 channels",
        ),
        (
            LinkStatus::Reconnecting {
                attempt: 3,
                next_delay: Duration::from_secs(4),
                reason: StreamFailure::ConnectionLost,
            },
            None,
            "Reconnecting (attempt 3)",
            "Live · 6.2 Mbps, on 1 of 2 channels",
        ),
        (
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused,
            },
            None,
            "Failed: Connection refused",
            "Live · 6.2 Mbps, on 1 of 2 channels",
        ),
        (
            LinkStatus::Stopping,
            None,
            "Stopping · Custom server · RTMP",
            "Live · 6.2 Mbps, on 1 of 2 channels",
        ),
        (
            LinkStatus::Stopped,
            None,
            "Stopped · Custom server · RTMP",
            "Live · 6.2 Mbps, on 1 of 1 channel",
        ),
    ];
    for (status, live_for, row, summary) in cases {
        live.stream.set(first, status, live_for);
        sample(&mut cx);
        assert_eq!(row_detail(&view, &mut cx, 0), row, "{status:?}");
        assert_eq!(shown_summary(&view, &mut cx).as_deref(), Some(summary));
        let tree = drawn(&mut cx);
        assert!(tree.contains(&format!("\"{row}\"")), "{row:?} is not drawn");
        assert!(
            tree.contains(&format!("\"{summary}\"")),
            "{summary:?} is not drawn"
        );
        let failed = matches!(status, LinkStatus::Failed { .. });
        // Why, and what to do, is under the row of a failed channel only.
        let why: &'static str = Box::leak(format!("channel-why-{}", first.get()).into_boxed_str());
        assert_eq!(cx.debug_bounds(why).is_some(), failed, "{status:?}");
        assert_eq!(
            cx.debug_bounds(retry_of(first)).is_some(),
            failed,
            "Retry is drawn only while {status:?} is a failure"
        );
        if failed {
            assert!(
                tree.contains("Failed: the server refused the connection or could not be reached. Check the server address"),
                "the full reason is the row's description"
            );
        }
    }
    // The channel switched off is not part of the stream.
    assert_eq!(
        row_detail(&view, &mut cx, 2),
        "Offline · Custom server · RTMP"
    );
    assert!(cx.debug_bounds("live-summary").is_some());

    // The stream ends: the summary goes, the rows keep their last state.
    live.set(LiveStatus::Ready { problem: None });
    live.stream.set(second, LinkStatus::Stopped, None);
    sample(&mut cx);
    assert_eq!(shown_summary(&view, &mut cx), None);
    assert_eq!(cx.debug_bounds("live-summary"), None);
    assert_eq!(
        row_detail(&view, &mut cx, 1),
        "Stopped · Custom server · RTMP"
    );
}

#[test]
fn the_bar_reads_connecting_reconnecting_and_failed_while_none_is_live() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 1 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) = open_channels(&live, &recorder, &[true], (1440.0, 900.0));
    cx.simulate_accessibility_activation();
    let id = ids[0];
    for (status, text) in [
        (LinkStatus::Connecting, "Connecting…"),
        (
            LinkStatus::Reconnecting {
                attempt: 2,
                next_delay: Duration::from_secs(2),
                reason: StreamFailure::TimedOut,
            },
            "Reconnecting (attempt 2)",
        ),
        (
            LinkStatus::Failed {
                reason: StreamFailure::Rejected,
            },
            "Failed: Stream key rejected, on 1 channel",
        ),
    ] {
        live.stream.set(id, status, None);
        sample(&mut cx);
        assert_eq!(shown_summary(&view, &mut cx).as_deref(), Some(text));
        assert!(drawn(&mut cx).contains(&format!("\"{text}\"")), "{text:?}");
        let failed = matches!(status, LinkStatus::Failed { .. });
        assert_eq!(cx.debug_bounds("live-retry").is_some(), failed);
    }
}

#[test]
fn a_retry_connects_only_the_failed_channel_and_stops_nothing() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
    let recorder = FakeRecorder::with(RecorderStatus::Recording {
        path: PathBuf::from("Clip.mp4"),
        recorded: Duration::from_secs(12),
        note: None,
        paused: false,
    });
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true], (1440.0, 900.0));
    let (healthy, failed) = (ids[0], ids[1]);
    live.stream.set(healthy, live_at(6_000), Some(30));
    live.stream.set(
        failed,
        LinkStatus::Failed {
            reason: StreamFailure::Rejected,
        },
        None,
    );
    sample(&mut cx);
    assert_eq!(row_detail(&view, &mut cx, 1), "Failed: Stream key rejected");
    assert_eq!(cx.debug_bounds(retry_of(healthy)), None);

    let retry = cx
        .debug_bounds(retry_of(failed))
        .expect("the failed channel offers Retry");
    cx.simulate_click(retry.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(live.retried(), [failed]);
    assert_eq!(
        row_detail(&view, &mut cx, 1),
        "Connecting · Custom server · RTMP"
    );
    assert_eq!(cx.debug_bounds(retry_of(failed)), None, "Retry is gone");
    assert_eq!(row_detail(&view, &mut cx, 0), "Live 0:30 · 6.0 Mbps");
    // Nothing else was asked of the stream or the recording.
    assert_eq!(live.starts.load(Ordering::SeqCst), 0);
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 0);
    assert_eq!(go_live_label(&view, &mut cx), "End Live");
}

#[test]
fn a_retry_the_stream_refuses_says_why_until_the_next_press() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true], (1440.0, 900.0));
    live.stream.set(ids[0], live_at(6_000), Some(30));
    let failed = LinkStatus::Failed {
        reason: StreamFailure::NotConfigured,
    };
    live.stream.set(ids[1], failed, None);
    // Its canvas was turned on after the stream started.
    live.outside.lock().unwrap().push(ids[1]);
    sample(&mut cx);
    let press = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.run_retry(&[ids[1]], cx));
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            let errors = view.channels.errors().map(|error| error.to_string());
            errors.collect::<Vec<_>>()
        })
    };
    assert_eq!(
        press(&mut cx),
        ["Retry did not connect the channel. That channel is not part of this stream; it joins at the next Go Live."]
    );
    live.outside.lock().unwrap().clear();
    assert_eq!(press(&mut cx), Vec::<String>::new());
    assert_eq!(live.retried(), [ids[1], ids[1]]);
}

#[test]
fn a_channel_switched_off_while_the_stream_starts_is_stopped_too() {
    let live = FakeLive::ready();
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true], (1440.0, 900.0));
    // The start is in flight here, and may be live already.
    view.update(&mut cx, |view, cx| {
        assert!(view.live.begin(LiveAction::Start));
        view.toggle_channel(ids[1], cx);
    });
    cx.run_until_parked();
    assert_eq!(live.switched(), [(ids[1], false)]);
}

#[test]
fn a_channel_switched_while_live_stops_and_starts_alone() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true], (1440.0, 900.0));
    let (kept, toggled) = (ids[0], ids[1]);
    for id in &ids {
        live.stream.set(*id, live_at(6_000), Some(30));
    }
    sample(&mut cx);
    // The switch is saved, then the channel stops or starts; the next
    // sample shows its status.
    let flip = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.toggle_channel(toggled, cx));
        cx.run_until_parked();
        sample(cx);
    };

    flip(&mut cx);
    assert_eq!(live.switched(), [(toggled, false)]);
    assert_eq!(
        row_detail(&view, &mut cx, 1),
        "Stopped · Custom server · RTMP"
    );
    assert_eq!(row_detail(&view, &mut cx, 0), "Live 0:30 · 6.0 Mbps");
    let enabled =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.channels.rows()[1].enabled);
    assert!(!enabled(&mut cx), "the switch is saved off too");

    flip(&mut cx);
    assert_eq!(live.switched(), [(toggled, false), (toggled, true)]);
    assert_eq!(
        row_detail(&view, &mut cx, 1),
        "Connecting · Custom server · RTMP"
    );
    assert!(enabled(&mut cx));
    // Nothing else was asked of the stream or the other channel.
    assert_eq!(live.starts.load(Ordering::SeqCst), 0);
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
    assert_eq!(live.retried(), []);
    assert!(live.switched().iter().all(|(id, _)| *id != kept));
    assert_eq!(go_live_label(&view, &mut cx), "End Live");
}

#[test]
fn a_channel_the_stream_cannot_take_says_why_when_it_is_switched_on() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 1 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, false], (1440.0, 900.0));
    live.stream.set(ids[0], live_at(6_000), Some(30));
    live.outside.lock().unwrap().push(ids[1]);
    sample(&mut cx);
    let flip = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.toggle_channel(ids[1], cx));
        cx.run_until_parked();
        sample(cx);
    };
    let errors = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let errors = view.channels.errors().map(|error| error.to_string());
            errors.collect::<Vec<_>>()
        })
    };

    flip(&mut cx);
    assert_eq!(live.switched(), [(ids[1], true)]);
    assert_eq!(
        errors(&mut cx),
        ["The channel's switch is saved. That channel is not part of this stream; it joins at the next Go Live."]
    );
    view.update(&mut cx, |view, _| {
        view.channels.set_language(Language::French)
    });
    let said = errors(&mut cx);
    assert!(
        said.len() == 1 && said[0].starts_with("L’état de la chaîne est enregistré"),
        "{said:?}"
    );
    assert!(!said[0].contains("That channel"), "{said:?}");

    // Off again, it is where the user wants it: nothing to say.
    flip(&mut cx);
    assert_eq!(errors(&mut cx), Vec::<String>::new());
}

#[test]
fn a_channel_switched_while_not_live_only_saves_the_switch() {
    let live = FakeLive::ready();
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) = open_channels(&live, &recorder, &[true], (1440.0, 900.0));
    view.update(&mut cx, |view, cx| view.toggle_channel(ids[0], cx));
    cx.run_until_parked();
    frames(&mut cx, 2);
    assert_eq!(live.switched(), []);
    assert!(!view.read_with(&cx, |view, _| view.channels.rows()[0].enabled));
}

#[test]
fn the_bars_retry_connects_every_failed_channel_and_nothing_else() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 3 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view: _ }, ids) =
        open_channels(&live, &recorder, &[true, true, true], (1440.0, 900.0));
    live.stream.set(ids[0], live_at(6_000), Some(30));
    for id in &ids[1..] {
        live.stream.set(
            *id,
            LinkStatus::Failed {
                reason: StreamFailure::TimedOut,
            },
            None,
        );
    }
    sample(&mut cx);
    let retry = cx
        .debug_bounds("live-retry")
        .expect("the bar offers Retry while a channel failed");
    cx.simulate_click(retry.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(live.retried(), ids[1..]);
    assert_eq!(cx.debug_bounds("live-retry"), None);
    assert_eq!(live.stops.load(Ordering::SeqCst), 0);
}

#[test]
fn tab_goes_from_go_live_to_the_bars_retry_then_record_and_between_channel_retries() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true], (1440.0, 900.0));
    for id in &ids {
        live.stream.set(
            *id,
            LinkStatus::Failed {
                reason: StreamFailure::HostNotFound,
            },
            None,
        );
    }
    sample(&mut cx);
    let focused = |cx: &mut VisualTestContext, pick: &dyn Fn(&ProductionView) -> FocusHandle| {
        cx.update(|window, cx| view.read_with(cx, |view, _| pick(view).is_focused(window)))
    };

    // The keyboard moves the focus to Go Live, then on.
    press(&mut cx, "tab");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.go_live.focus(window, cx));
    });
    frames(&mut cx, 1);
    press(&mut cx, "tab");
    frames(&mut cx, 1);
    assert!(
        focused(&mut cx, &|view| view.transport.retry.clone()),
        "Tab goes from Go Live to the bar's Retry"
    );
    press(&mut cx, "tab");
    frames(&mut cx, 1);
    assert!(
        focused(&mut cx, &|view| view.transport.record.clone()),
        "then to Record"
    );
    press(&mut cx, "shift-tab");
    press(&mut cx, "shift-tab");
    frames(&mut cx, 1);
    assert!(
        focused(&mut cx, &|view| view.transport.go_live.clone()),
        "Shift+Tab goes back"
    );

    // Each channel's Retry is a Tab stop before its switch, in the
    // channels' order.
    let first = ids[0];
    let second = ids[1];
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.channel_focus[&first].focus(window, cx));
    });
    frames(&mut cx, 1);
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    frames(&mut cx, 1);
    assert!(
        focused(&mut cx, &|view| view.channel_focus[&second].clone()),
        "Tab goes from the first channel's Retry, past its switch, to the second's"
    );
    // Enter on it retries that channel alone.
    press(&mut cx, "enter");
    frames(&mut cx, 2);
    assert_eq!(live.retried(), [second]);
}

#[test]
fn go_live_says_to_turn_on_a_channel_even_where_streaming_is_unavailable() {
    // The in-memory services: streaming is not available in this build.
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let Opened { mut cx, view } = open(&recorder);
    cx.simulate_accessibility_activation();
    let reason = view.read_with(&cx, |view, _| {
        view.live
            .shown(view.channels.enabled_count())
            .availability
            .reason
            .clone()
    });
    assert_eq!(reason.as_deref(), Some("Turn on a channel first."));
    // On keyboard focus its tooltip says it at once.
    press(&mut cx, "tab");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.transport.go_live.focus(window, cx));
    });
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("tooltip").is_some(), "the tooltip shows");
    let tree = drawn(&mut cx);
    assert!(tree.contains("Turn on a channel first."));
    assert!(!tree.contains("Streaming is not available"));
}

#[test]
fn the_bar_fits_with_a_stream_and_a_recording_running_down_to_the_smallest_window() {
    // The window's smallest size (see the test above), the compact bar's
    // widest window, the narrowest full bar, and the narrowest window with
    // the summary's Retry.
    for (width, without_retry) in [
        (926.0, true),
        (1_199.0, true),
        (1_200.0, true),
        (1_279.0, true),
        (1_280.0, false),
        (1_359.0, false),
        (1_360.0, false),
        (1_440.0, false),
    ] {
        let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
        let recorder = FakeRecorder::with(RecorderStatus::Recording {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::from_secs(99 * 3_600 + 59 * 60 + 59),
            note: None,
            paused: false,
        });
        let (Opened { mut cx, .. }, ids) =
            open_channels(&live, &recorder, &[true, true], (width, 720.0));
        // The widest summary: the longest time and two digits of megabits.
        live.stream
            .set(ids[0], live_at(50_000), Some(99 * 3_600 + 59 * 60 + 59));
        live.stream.set(
            ids[1],
            LinkStatus::Failed {
                reason: StreamFailure::Tls,
            },
            None,
        );
        sample(&mut cx);
        let summary = cx
            .debug_bounds("live-summary")
            .expect("the summary is drawn");
        let menu = cx
            .debug_bounds("layout-menu-button")
            .expect("the layout menu button is drawn");
        assert!(f32::from(menu.right()) <= width, "{width}: {menu:?}");
        let retry = cx.debug_bounds("live-retry");
        assert_eq!(retry.is_none(), without_retry, "{width}: the bar's Retry");
        // The library's toggle from 1360 px; narrower bars open it with
        // its shortcut alone.
        assert_eq!(
            cx.debug_bounds("library-toggle").is_some(),
            width >= 1_360.0,
            "{width}: the library's toggle"
        );
        if let Some(retry) = retry {
            assert!(summary.right() <= retry.left(), "{summary:?} {retry:?}");
        }
        // The time on air is laid out in the chip; a chip narrower than
        // the time clips it (measured: whole at 1199, 1279 and 1440 px).
        let time = cx.debug_bounds("live-time").expect("the time is drawn");
        assert!(time.left() >= summary.left(), "{time:?} {summary:?}");
        println!(
            "{width} px window: summary {:.0} px wide, time on air {:.0} px, retry {:?} px, \
             layout menu ends at {:.0} px",
            f32::from(summary.size.width),
            f32::from(time.size.width),
            retry.map(|retry| f32::from(retry.size.width).round()),
            f32::from(menu.right())
        );
    }
}

// ----- the time on air (TASK.md 11.6) ----------------------------------------

/// The time on air the bar shows, if it shows one.
fn shown_on_air(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, _| {
        view.live.on_air().map(|on_air| on_air.text.to_string())
    })
}

/// The whole seconds of a time read "M:SS" or "H:MM:SS".
fn seconds_of(time: &str) -> u64 {
    time.split(':')
        .map(|part| part.parse::<u64>().expect("a number"))
        .fold(0, |total, part| total * 60 + part)
}

#[test]
fn the_time_on_air_counts_from_go_live_through_a_reconnection() {
    let live = FakeLive::ready();
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) = open_channels(&live, &recorder, &[true], (1440.0, 900.0));
    cx.simulate_accessibility_activation();
    let id = ids[0];
    assert_eq!(shown_on_air(&view, &mut cx), None, "not before Go Live");
    assert_eq!(cx.debug_bounds("live-time"), None);

    let button = cx.debug_bounds("go-live").expect("Go Live is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(shown_on_air(&view, &mut cx).as_deref(), Some("0:00"));
    // Before any channel reports, the chip shows the time alone.
    assert!(cx.debug_bounds("live-time").is_some(), "the time is drawn");
    assert!(drawn(&mut cx).contains("\"On air for 0:00\""));

    live.stream.set(id, live_at(6_000), Some(0));
    for _ in 0..3 {
        sample(&mut cx);
    }
    // The first sample may come before a whole second has passed.
    let before = seconds_of(&shown_on_air(&view, &mut cx).expect("on air"));
    assert!((2..=4).contains(&before), "{before} s after three samples");
    assert_eq!(
        shown_summary(&view, &mut cx).as_deref(),
        Some("Live · 6.0 Mbps, on 1 of 1 channel")
    );

    // The channel reconnects: the stream stays on air and its time goes
    // on, while the channel's own time starts again.
    live.stream.set(
        id,
        LinkStatus::Reconnecting {
            attempt: 1,
            next_delay: Duration::from_secs(1),
            reason: StreamFailure::ConnectionLost,
        },
        None,
    );
    sample(&mut cx);
    let reconnecting = seconds_of(&shown_on_air(&view, &mut cx).expect("on air"));
    assert_eq!(reconnecting, before + 1);
    assert_eq!(
        shown_summary(&view, &mut cx).as_deref(),
        Some("Reconnecting (attempt 1)")
    );
    live.stream.set(id, live_at(6_000), Some(0));
    sample(&mut cx);
    let back = shown_on_air(&view, &mut cx).expect("on air");
    assert_eq!(seconds_of(&back), reconnecting + 1, "not reset");
    assert_eq!(row_detail(&view, &mut cx, 0), "Live 0:00 · 6.0 Mbps");
    // Read out as a timer, with what it counts.
    let tree = drawn(&mut cx);
    assert!(tree.contains(&format!("\"On air for {back}\"")), "{tree}");

    // The stream ends: the time goes, and the next stream starts again.
    press_on(&mut cx, "go-live");
    press_on(&mut cx, "end-live-confirm");
    assert_eq!(shown_on_air(&view, &mut cx), None);
    assert_eq!(cx.debug_bounds("live-time"), None);
    live.stream.set(id, LinkStatus::Stopped, None);
    sample(&mut cx);
    let button = cx.debug_bounds("go-live").expect("Go Live is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(shown_on_air(&view, &mut cx).as_deref(), Some("0:00"));
}

#[test]
fn a_stream_found_live_counts_from_its_longest_connection() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 2 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, view }, ids) =
        open_channels(&live, &recorder, &[true, true], (1440.0, 900.0));
    live.stream.set(ids[0], live_at(3_000), Some(125));
    live.stream.set(ids[1], live_at(3_000), Some(40));
    sample(&mut cx);
    assert_eq!(shown_on_air(&view, &mut cx).as_deref(), Some("2:05"));
    // The bar sums the bitrates up; each row keeps its own time.
    assert_eq!(
        shown_summary(&view, &mut cx).as_deref(),
        Some("Live · 6.0 Mbps, on 2 of 2 channels")
    );
    assert_eq!(row_detail(&view, &mut cx, 1), "Live 0:40 · 3.0 Mbps");
}

#[test]
fn the_time_on_air_keeps_its_width_until_the_summary_is_gone() {
    let live = FakeLive::with(LiveStatus::Live { destinations: 1 });
    let recorder = FakeRecorder::with(FakeRecorder::ready());
    let (Opened { mut cx, .. }, ids) = open_channels(&live, &recorder, &[true], (1440.0, 900.0));
    live.stream.set(ids[0], live_at(50_000), Some(10 * 3_600));
    sample(&mut cx);
    let time = cx.debug_bounds("live-time").expect("the time is drawn");
    let chip = cx
        .debug_bounds("live-summary")
        .expect("the summary is drawn");
    assert!(time.left() >= chip.left() && time.right() <= chip.right());
    // "10:00:00" in tabular figures at the label size needs more than
    // 30 px with GPUI's test fonts; it is not cut to an ellipsis.
    assert!(f32::from(time.size.width) > 30.0, "{time:?}");
}
