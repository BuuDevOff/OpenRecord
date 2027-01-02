//! Open Record without its window (`TASK.md` 18.5, ADR-0391): the icon's
//! menu, and what closing the main window does. In GPUI's test window
//! (nothing on screen) over a notification area in memory.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::clips::NoClips;
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::notification_area::AreaCommand;
use openrecord_application::ports::preferences::{ClipPreferences, PreferencesStore};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::second_start::{SecondStart, SecondStartSender, SecondStarts};
use openrecord_application::ports::source_recordings::{InMemorySourceRecordings, SourceRecording};
use openrecord_application::ports::system_quit::SystemQuit;
use openrecord_application::services::source_recordings::{CaptureRates, SourceRecordings};
use openrecord_domain::ids::{DestinationId, SceneId};
use openrecord_domain::source_recording::SourceTarget;

use super::Shell;
use crate::media::MediaServices;
use crate::native::background::fakes::{services, FakeArea};
use crate::native::background::{begin, is_hidden};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::production::media_fakes::FakeReplay;
use crate::views::production::yet_to_see;

/// A Record control, a Go Live control and a delay that say what they are
/// told to, and do nothing.
struct Air {
    recorder: Mutex<RecorderStatus>,
    live: Mutex<LiveStatus>,
    behind: Mutex<Duration>,
}

impl Air {
    fn off() -> Arc<Self> {
        Arc::new(Self {
            recorder: Mutex::new(nothing_recorded()),
            live: Mutex::new(LiveStatus::Ready { problem: None }),
            behind: Mutex::default(),
        })
    }

    fn records(&self, status: RecorderStatus) {
        *self.recorder.lock().unwrap() = status;
    }

    fn streams(&self, status: LiveStatus) {
        *self.live.lock().unwrap() = status;
    }
}

impl Recorder for Air {
    fn status(&self) -> RecorderStatus {
        self.recorder.lock().unwrap().clone()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.records(recording(false));
        Ok(PathBuf::from("recording.mp4"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.records(nothing_recorded());
        Err(RecorderError::NotRecording)
    }
}

impl GoLive for Air {
    fn status(&self) -> LiveStatus {
        self.live.lock().unwrap().clone()
    }

    fn start(&self) -> Result<usize, LiveError> {
        unreachable!("no stream starts here")
    }

    fn stop(&self) -> Result<(), LiveError> {
        unreachable!("the end of the run stops the stream")
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        unreachable!("no channel failed")
    }
}

impl InstantDelayControl for Air {
    fn readout(&self) -> DelayReadout {
        DelayReadout {
            current: *self.behind.lock().unwrap(),
            ..DelayReadout::OFF
        }
    }

    fn command(&self, _: DelayCommand, _: bool) -> Result<(), DelayCommandError> {
        Ok(())
    }
}

fn nothing_recorded() -> RecorderStatus {
    RecorderStatus::Ready {
        setup: String::new(),
        last: None,
        problem: None,
    }
}

fn recording(paused: bool) -> RecorderStatus {
    RecorderStatus::Recording {
        path: PathBuf::from("recording.mp4"),
        recorded: Duration::from_secs(5),
        note: None,
        paused,
    }
}

/// What the Dock of macOS has to ask.
type MayQuit = Box<dyn FnMut() -> bool>;

thread_local! {
    static MAY_QUIT: RefCell<Option<MayQuit>> = const { RefCell::new(None) };
}

/// The Dock of macOS, which keeps it on the thread of the interface.
struct Dock;

impl SystemQuit for Dock {
    fn ask_first(&self, may_quit: MayQuit) {
        MAY_QUIT.set(Some(may_quit));
    }
}

struct Opened {
    cx: VisualTestContext,
    area: Arc<FakeArea>,
    preferences: Arc<InMemoryPreferencesStore>,
    replay: Arc<FakeReplay>,
    air: Arc<Air>,
    starts: SecondStartSender,
}

/// The main window, started `by_system` or by the user, with clips on and
/// kept without the window if `stays`.
fn open(stays: bool, by_system: bool) -> Opened {
    open_with(stays, by_system, |_| {})
}

/// [`open`], with the services `change` makes of those of Windows.
fn open_with(stays: bool, by_system: bool, change: impl FnOnce(&mut UiServices)) -> Opened {
    let area = FakeArea::new();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences.save_clipping(stays).unwrap();
    preferences
        .save_clip_preferences(&ClipPreferences {
            in_background: stays,
            ..ClipPreferences::default()
        })
        .unwrap();
    let replay = FakeReplay::answering(Ok(PathBuf::from("clip.mp4")));
    let air = Air::off();
    let (starts, second) = SecondStarts::channel();
    let mut ui = UiServices {
        preferences: Arc::clone(&preferences) as _,
        recorder: Arc::clone(&air) as _,
        live: Arc::clone(&air) as _,
        instant_delay: Some(Arc::clone(&air) as _),
        media: MediaServices {
            replay: Some(Arc::clone(&replay) as _),
            clips: Some(Arc::new(NoClips)),
            ..MediaServices::none()
        },
        ..UiServices::in_memory()
    };
    let mut background = services(&area, None);
    background.started_by_system = by_system;
    ui.startup.background = Some(background);
    ui.startup.second_starts = Some(Arc::new(second));
    change(&mut ui);
    let mut app = TestAppContext::single();
    app.set_global(ui);
    app.update(begin);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.deactivate_window();
    cx.run_until_parked();
    Opened {
        cx,
        area,
        preferences,
        replay,
        air,
        starts,
    }
}

impl Opened {
    fn choose(&mut self, command: AreaCommand) {
        self.area.user.post(command);
        self.cx.run_until_parked();
    }

    fn is_hidden(&mut self) -> bool {
        self.cx.update(|_, cx| is_hidden(cx))
    }

    fn is_active(&mut self) -> bool {
        self.cx.update(|window, _| window.is_window_active())
    }

    /// Close the main window, as its button and the system's keys do.
    /// Whether it closed without a question.
    fn close(&mut self) -> bool {
        let closes = self.cx.simulate_close();
        self.cx.run_until_parked();
        assert!(!closes || !self.asks(), "it asks and closes");
        closes
    }

    fn asks(&mut self) -> bool {
        self.cx.debug_bounds("leave-question").is_some()
    }

    fn press(&mut self, button: &'static str) {
        let at = self.cx.debug_bounds(button).expect("the button").center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Press and release `keys` in turn: a button acts on the release.
    fn keys(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            let keystroke = Keystroke::parse(key).expect("a key name");
            self.cx.simulate_event(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            });
            if !self.is_closed() {
                self.cx.simulate_event(KeyUpEvent { keystroke });
            }
            self.cx.run_until_parked();
        }
    }

    fn is_closed(&self) -> bool {
        self.cx.windows().is_empty()
    }
}

#[test]
fn closing_the_window_ends_open_record_unless_clips_go_on_without_it() {
    let mut opened = open(false, false);
    assert!(opened.cx.simulate_close(), "off by default");

    let mut opened = open(true, false);
    assert!(!opened.cx.simulate_close(), "it hides");
    assert_eq!(opened.area.hidden(), [true]);
    assert!(opened.is_hidden());

    opened.choose(AreaCommand::Open);
    assert_eq!(opened.area.hidden(), [true, false]);
    assert!(!opened.is_hidden() && opened.is_active());

    opened.area.shown.store(false, Ordering::SeqCst);
    assert!(opened.cx.simulate_close(), "nothing would bring it back");
    opened.area.shown.store(true, Ordering::SeqCst);
    opened.preferences.save_clipping(false).unwrap();
    assert!(opened.cx.simulate_close(), "no clips to keep");
    assert_eq!(opened.area.hidden(), [true, false]);
}

#[test]
fn closing_asks_first_while_something_records_or_streams() {
    for stays in [false, true] {
        let mut opened = open(stays, false);
        opened.air.records(recording(false));
        assert!(!opened.close() && opened.asks());
        assert!(!opened.close() && opened.asks(), "one question");
        opened.press("leave-keep");
        assert!(!opened.asks() && !opened.is_closed(), "asked once");
        assert!(opened.area.hidden().is_empty(), "nothing hides on air");

        assert!(!opened.close() && opened.asks(), "it asks again");
        opened.press("leave-keep");
        opened.air.records(nothing_recorded());
        assert_eq!(opened.close(), !stays, "as before off air");
        assert!(!opened.asks());
    }
}

#[test]
fn closing_asks_on_the_systems_without_a_notification_area() {
    let mut opened = open_with(false, false, |ui| ui.startup.background = None);
    opened.air.streams(LiveStatus::Live { destinations: 1 });
    assert!(!opened.close() && opened.asks());
    opened.press("leave-end");
    assert!(opened.is_closed());

    let mut opened = open_with(false, false, |ui| ui.startup.background = None);
    assert!(opened.close(), "off air");
}

#[test]
fn a_paused_recording_and_a_stream_that_connects_are_on_air() {
    let mut opened = open(false, false);
    for status in [RecorderStatus::Starting, recording(false), recording(true)] {
        opened.air.records(status.clone());
        assert!(!opened.close() && opened.asks(), "{status:?}");
        opened.press("leave-keep");
    }
    // What ends already is finished by the end of the run.
    let path = PathBuf::from("recording.mp4");
    opened.air.records(RecorderStatus::Stopping { path });
    assert!(opened.close());
    opened.air.records(nothing_recorded());
    // Channels that connect, or connect again, are live for the control.
    for status in [LiveStatus::Starting, LiveStatus::Live { destinations: 2 }] {
        opened.air.streams(status.clone());
        assert!(!opened.close() && opened.asks(), "{status:?}");
        opened.press("leave-keep");
    }
    opened.air.streams(LiveStatus::Stopping);
    assert!(opened.close());
}

#[test]
fn the_recording_of_a_source_alone_is_on_air() {
    let sources = SourceRecordings::new(
        Arc::new(InMemorySourceRecordings::default()),
        Arc::new(|_: &_| Air::off() as _),
        CaptureRates::default(),
    );
    let mut opened = open_with(false, false, |ui| {
        ui.source_recordings = Some(Arc::clone(&sources));
    });
    assert!(opened.close());
    let scene = SourceTarget::Scene(SceneId::from_raw(1));
    let id = sources
        .add(|id| SourceRecording::new(id, "Camera", scene, None))
        .unwrap();
    sources.start(id).unwrap();
    // The main one closing its file changes nothing for it.
    let path = PathBuf::from("recording.mp4");
    opened.air.records(RecorderStatus::Stopping { path });
    assert!(!opened.close() && opened.asks());
}

#[test]
fn the_question_says_what_the_viewers_would_not_see() {
    let mut opened = open(false, false);
    opened.air.streams(LiveStatus::Live { destinations: 1 });
    let said = |opened: &mut Opened| {
        opened.cx.update(|_, cx| {
            let services = cx.global::<UiServices>();
            yet_to_see(services)
        })
    };
    assert_eq!(said(&mut opened), None);
    *opened.air.behind.lock().unwrap() = Duration::from_secs(90);
    assert_eq!(said(&mut opened).as_deref(), Some("1:30"));
    opened.air.streams(LiveStatus::Ready { problem: None });
    assert_eq!(said(&mut opened), None, "nothing streams");
}

#[test]
fn the_keyboard_answers_the_question_and_enter_ends_nothing() {
    let mut opened = open(false, false);
    opened.air.records(recording(false));
    for keys in ["escape", "enter", "tab tab enter"] {
        assert!(!opened.close() && opened.asks());
        opened.keys(keys);
        assert!(!opened.asks() && !opened.is_closed(), "{keys}");
    }
    assert!(!opened.close() && opened.asks());
    opened.keys("tab enter");
    assert!(opened.is_closed());
}

#[test]
fn quitting_from_the_icon_asks_in_front_while_something_records_or_streams() {
    let mut opened = open(true, false);
    assert!(!opened.close(), "it hides");
    opened.air.records(recording(false));
    opened.choose(AreaCommand::Quit);
    assert!(opened.asks());
    assert!(!opened.is_hidden() && opened.is_active());
    opened.choose(AreaCommand::Quit);
    assert!(!opened.close() && opened.asks(), "one question for both");

    opened.press("leave-end");
    assert!(opened.is_closed());
}

#[test]
fn a_system_that_quits_without_closing_the_window_asks_too() {
    let mut opened = open_with(false, false, |ui| {
        ui.startup.background = None;
        ui.startup.system_quit = Some(Arc::new(Dock));
    });
    let mut quits = MAY_QUIT.take().expect("it asks");
    assert!(quits(), "off air");
    opened.air.records(recording(true));
    assert!(!quits() && !quits());
    opened.cx.run_until_parked();
    assert!(opened.asks());
    opened.press("leave-end");
    assert!(opened.is_closed());
    assert!(quits(), "the recording is finished by the end of the run");
}

#[test]
fn a_second_start_brings_the_hidden_window_back() {
    let mut opened = open(true, false);
    assert!(!opened.cx.simulate_close());
    opened.starts.post(SecondStart::new(false, || {}));
    opened.cx.run_until_parked();
    assert_eq!(opened.area.hidden(), [true, false]);
    assert!(opened.is_active());
}

#[test]
fn the_menu_saves_clips_and_keeps_them_ready() {
    let mut opened = open(false, false);
    let menu = opened.area.menu();
    assert_eq!(menu.save_clip, "Save a clip");
    assert_eq!(menu.clipping, Some(false));
    opened.choose(AreaCommand::SaveClip);
    assert_eq!(opened.replay.saves(), 1);
    opened.choose(AreaCommand::KeepClips(true));
    assert!(opened.preferences.clipping().unwrap());
    assert_eq!(opened.area.menu().clipping, Some(true));
    let menus = opened.area.menus.lock().unwrap();
    assert!(
        menus.windows(2).all(|pair| pair[0] != pair[1]),
        "said again only when it changes"
    );
}

#[test]
fn a_start_by_the_system_is_hidden_only_where_clips_go_on_without_the_window() {
    assert!(open(true, true).is_hidden());
    assert!(!open(false, true).is_hidden());
    assert!(!open(true, false).is_hidden(), "the user started it");
}

#[test]
fn a_hidden_start_without_an_icon_shows_the_window() {
    let mut opened = open(true, true);
    opened.area.shown.store(false, Ordering::SeqCst);
    opened.cx.executor().advance_clock(Duration::from_secs(61));
    opened.cx.run_until_parked();
    assert!(!opened.is_hidden() && opened.is_active());

    let mut opened = open(true, true);
    opened.cx.executor().advance_clock(Duration::from_secs(61));
    opened.cx.run_until_parked();
    assert!(opened.is_hidden(), "the icon is there");
}
