//! The transport bar in a headless window (ADR-0040): the Production view
//! at 1440 x 900 over in-memory services and a recorder that records
//! nothing, drawn into memory, nothing on screen.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::virtual_camera::{
    SetupAvailability, SetupError, VirtualCameraSetup, VirtualCameraStatus,
};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::controls::RecordAction;
use super::ProductionView;
use crate::services::UiServices;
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
        });
        Ok(path)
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
    app.set_global(UiServices {
        recorder: Arc::clone(recorder) as Arc<dyn Recorder>,
        ..UiServices::in_memory()
    });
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

    cx.simulate_keystrokes(RECORD);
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

    cx.simulate_keystrokes(RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
    assert_eq!(shortcut_action(&view, &mut cx), Some(RecordAction::Start));
    assert_eq!(cx.debug_bounds("record-timer"), None);
}

#[test]
fn the_record_shortcut_does_nothing_while_recording_is_unavailable() {
    let recorder = FakeRecorder::with(RecorderStatus::Unavailable {
        reason: "No encoder.".into(),
    });
    let Opened { mut cx, view } = open(&recorder);
    assert_eq!(shortcut_action(&view, &mut cx), None);
    cx.simulate_keystrokes(RECORD);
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
    cx.simulate_keystrokes(RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
    assert_eq!(cx.debug_bounds("show-in-folder"), None);
    cx.simulate_keystrokes(RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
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
    app.set_global(UiServices {
        recorder: Arc::clone(&recorder) as Arc<dyn Recorder>,
        camera_setup: Arc::clone(&setup) as Arc<dyn VirtualCameraSetup>,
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
    cx.simulate_keystrokes(RECORD);
    frames(&mut cx, 2);
    assert_eq!(recorder.starts.load(Ordering::SeqCst), 1);
}

/// A Go Live control that answers at once and streams nothing.
struct FakeLive {
    status: Mutex<LiveStatus>,
    starts: AtomicUsize,
    stops: AtomicUsize,
}

impl FakeLive {
    fn ready() -> Arc<Self> {
        Arc::new(Self {
            status: Mutex::new(LiveStatus::Ready { problem: None }),
            starts: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
        })
    }

    fn set(&self, status: LiveStatus) {
        *self.status.lock().expect("the status lock") = status;
    }
}

impl GoLive for FakeLive {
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

    fn retry(&self, _destination: openrecord_domain::ids::DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }
}

/// The view over `live`, with one channel, switched on when `enabled`.
fn open_live(live: &Arc<FakeLive>, enabled: bool) -> Opened {
    let services = UiServices {
        live: Arc::clone(live) as Arc<dyn GoLive>,
        ..UiServices::in_memory()
    };
    services
        .destination_service
        .add(
            &DestinationDraft {
                platform: PlatformId::custom(),
                channel: "Sample".to_owned(),
                protocol: Protocol::Rtmp,
                ingest_url: Some("rtmp://127.0.0.1/live".to_owned()),
                enabled,
            },
            None,
        )
        .expect("the channel is added");
    let mut app = TestAppContext::single();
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
    Opened { cx, view }
}

fn go_live_label(view: &Entity<ProductionView>, cx: &mut VisualTestContext) -> &'static str {
    view.read_with(cx, |view, _| {
        view.live.shown(view.channels.enabled_count()).label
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

    let button = cx.debug_bounds("go-live").expect("End Live is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    frames(&mut cx, 2);
    assert_eq!(live.stops.load(Ordering::SeqCst), 1);
    assert_eq!(go_live_label(&view, &mut cx), "Go Live");
    assert_eq!(live.starts.load(Ordering::SeqCst), 1);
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
