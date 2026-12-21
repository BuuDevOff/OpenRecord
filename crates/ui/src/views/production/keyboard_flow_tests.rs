//! Starting and stopping from the keyboard alone (TASK.md 11.10): Tab
//! reaches Record, Enter starts a recording, Tab reaches Pause, Space and
//! Enter pause and resume it, Shift+Tab goes back to Record and Space
//! stops it; Shift+Tab reaches Go Live, Enter goes live and Enter ends it.
//! No pointer event is sent, no shortcut pressed and no focus set by the
//! test. The Production view runs in GPUI's test window (ADR-0040) at the
//! smallest tab and at 1080p, over ports that record nothing and stream
//! nowhere, nothing on screen.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::ProductionView;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// More Tab presses than the tab has stops.
const MOST_STOPS: usize = 80;
/// The tab's room at the smallest window (960 x 600, `app.rs`) less the
/// title bar and the shell's padding, and at a 1920 x 1080 window.
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1886.0, 1020.0)];

/// A recorder and a stream that answer at once, write nothing and send
/// nothing, counting what they are asked.
struct Fake {
    recording: Mutex<Option<bool>>,
    starts: AtomicUsize,
    stops: AtomicUsize,
    live: Mutex<bool>,
    live_starts: AtomicUsize,
    live_stops: AtomicUsize,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            recording: Mutex::new(None),
            starts: AtomicUsize::new(0),
            stops: AtomicUsize::new(0),
            live: Mutex::new(false),
            live_starts: AtomicUsize::new(0),
            live_stops: AtomicUsize::new(0),
        })
    }

    fn paused(&self) -> Option<bool> {
        *self.recording.lock().expect("the recorder lock")
    }

    fn set_paused(&self, to: bool) -> Result<(), RecorderError> {
        let mut recording = self.recording.lock().expect("the recorder lock");
        match recording.as_mut() {
            Some(paused) => {
                *paused = to;
                Ok(())
            }
            None => Err(RecorderError::NotRecording),
        }
    }
}

impl Recorder for Fake {
    fn status(&self) -> RecorderStatus {
        match self.paused() {
            Some(paused) => RecorderStatus::Recording {
                path: PathBuf::from("Clip.mkv"),
                recorded: Duration::ZERO,
                note: None,
                paused,
            },
            None => RecorderStatus::Ready {
                setup: "Primary display.".into(),
                last: None,
                problem: None,
            },
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        *self.recording.lock().expect("the recorder lock") = Some(false);
        Ok(PathBuf::from("Clip.mkv"))
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.set_paused(true)
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.set_paused(false)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        *self.recording.lock().expect("the recorder lock") = None;
        Ok(RecordedFile {
            path: PathBuf::from("Clip.mkv"),
            recorded: Duration::ZERO,
            bytes: 0,
            frames: 0,
            dropped: 0,
            complete: true,
        })
    }
}

impl GoLive for Fake {
    fn status(&self) -> LiveStatus {
        if *self.live.lock().expect("the live lock") {
            LiveStatus::Live { destinations: 1 }
        } else {
            LiveStatus::Ready { problem: None }
        }
    }

    fn start(&self) -> Result<usize, LiveError> {
        self.live_starts.fetch_add(1, Ordering::SeqCst);
        *self.live.lock().expect("the live lock") = true;
        Ok(1)
    }

    fn stop(&self) -> Result<(), LiveError> {
        self.live_stops.fetch_add(1, Ordering::SeqCst);
        *self.live.lock().expect("the live lock") = false;
        Ok(())
    }

    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Ok(())
    }
}

/// The Production view over `fake`, with one channel switched on, in a
/// window `width` x `height`.
fn open(fake: &Arc<Fake>, width: f32, height: f32) -> (VisualTestContext, Entity<ProductionView>) {
    let services = UiServices {
        live: Arc::clone(fake) as Arc<dyn GoLive>,
        recorder: Arc::clone(fake) as Arc<dyn Recorder>,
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
                enabled: true,
            },
            None,
        )
        .expect("the channel is added");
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
    (cx, view)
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
/// release. Then draw.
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

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press `key` (Tab or Shift+Tab) until the control `pick` gives has the
/// focus; fails if it never does.
fn move_to(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
    key: &'static str,
    pick: fn(&ProductionView) -> FocusHandle,
    what: &str,
) {
    let target = view.read_with(cx, |view, _| pick(view));
    for _ in 0..MOST_STOPS {
        if focused(cx).as_ref() == Some(&target) {
            return;
        }
        press(cx, key);
    }
    panic!("{key} never reached {what} in {MOST_STOPS} presses");
}

fn record_label(view: &Entity<ProductionView>, cx: &VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.record.shown.label.to_string())
}

fn go_live_label(view: &Entity<ProductionView>, cx: &VisualTestContext) -> &'static str {
    view.read_with(cx, |view, _| {
        view.live.shown(view.channels.enabled_count()).label
    })
}

#[test]
fn record_pause_and_go_live_start_and_stop_from_the_keyboard_alone() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let fake = Fake::new();
        let (mut cx, view) = open(&fake, width, height);
        assert_eq!(record_label(&view, &cx), "Record", "{case}");
        assert_eq!(go_live_label(&view, &cx), "Go Live", "{case}");

        // Record: Tab to it, Enter starts.
        move_to(
            &view,
            &mut cx,
            "tab",
            |v| v.transport.record.clone(),
            "Record",
        );
        press(&mut cx, "enter");
        assert_eq!(fake.starts.load(Ordering::SeqCst), 1, "{case}");
        assert_eq!(fake.paused(), Some(false), "{case}");
        assert_eq!(record_label(&view, &cx), "Stop", "{case}");

        // Pause comes next: Space pauses, Enter resumes.
        press(&mut cx, "tab");
        let on_pause = cx.update(|window, cx| {
            view.read_with(cx, |view, _| view.transport.pause.is_focused(window))
        });
        assert!(on_pause, "{case}: Tab goes from Stop to Pause");
        press(&mut cx, "space");
        assert_eq!(fake.paused(), Some(true), "{case}: Space pauses");
        press(&mut cx, "enter");
        assert_eq!(fake.paused(), Some(false), "{case}: Enter resumes");

        // Back to Stop: Space stops, once.
        press(&mut cx, "shift-tab");
        let on_record = cx.update(|window, cx| {
            view.read_with(cx, |view, _| view.transport.record.is_focused(window))
        });
        assert!(on_record, "{case}: Shift+Tab goes back to Stop");
        press(&mut cx, "space");
        assert_eq!(fake.stops.load(Ordering::SeqCst), 1, "{case}");
        assert_eq!(fake.paused(), None, "{case}");
        assert_eq!(record_label(&view, &cx), "Record", "{case}");

        // Go Live comes before Record: Enter goes live, Enter ends it.
        move_to(
            &view,
            &mut cx,
            "shift-tab",
            |v| v.transport.go_live.clone(),
            "Go Live",
        );
        press(&mut cx, "enter");
        assert_eq!(fake.live_starts.load(Ordering::SeqCst), 1, "{case}");
        assert_eq!(go_live_label(&view, &cx), "End Live", "{case}");
        press(&mut cx, "enter");
        assert_eq!(fake.live_stops.load(Ordering::SeqCst), 1, "{case}");
        assert_eq!(go_live_label(&view, &cx), "Go Live", "{case}");

        // Nothing started twice.
        assert_eq!(fake.starts.load(Ordering::SeqCst), 1, "{case}");
        assert_eq!(fake.live_starts.load(Ordering::SeqCst), 1, "{case}");
    }
}
