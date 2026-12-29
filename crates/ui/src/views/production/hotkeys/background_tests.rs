//! Shortcuts that work while Open Record is in the background (ADR-0248),
//! over the in-memory [`InMemoryGlobalHotkeys`], which registers nothing
//! with the system: switched on, saved, registered on the keys bound now,
//! pressed, and refused in words.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Action, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::{
    Chord, ChordKey, GlobalHotkeys, HotkeyError, HotkeyId, Modifiers,
};
use openrecord_application::ports::preferences::{
    BackgroundHotkeys, HotkeyOverrides, PreferencesStore,
};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;

use super::background::{chord, offered, BackgroundShortcuts, Standing, Unfit};
use super::set_shortcuts;
use crate::media::MediaServices;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::actions::{SaveClip, ToggleChat, ToggleRecord, RECORD};
use crate::views::production::media_fakes::{file, FakeReplay};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Let the clock run without drawing a frame, as for a window behind
/// others.
fn undrawn(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

fn record_id() -> &'static str {
    ToggleRecord::name_for_type()
}

/// A recorder that counts its starts and stops and records nothing.
#[derive(Default)]
struct CountingRecorder {
    recording: Mutex<bool>,
    starts: AtomicUsize,
    stops: AtomicUsize,
}

impl Recorder for CountingRecorder {
    fn status(&self) -> RecorderStatus {
        if *self.recording.lock().expect("the lock") {
            RecorderStatus::Recording {
                path: PathBuf::from("Clip.mp4"),
                recorded: Duration::ZERO,
                note: None,
                paused: false,
            }
        } else {
            RecorderStatus::Ready {
                setup: "Primary display.".into(),
                last: None,
                problem: None,
            }
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        *self.recording.lock().expect("the lock") = true;
        Ok(PathBuf::from("Clip.mp4"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        *self.recording.lock().expect("the lock") = false;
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
    hotkeys: Arc<InMemoryGlobalHotkeys>,
    preferences: Arc<InMemoryPreferencesStore>,
    recorder: Arc<CountingRecorder>,
    replay: Arc<FakeReplay>,
}

impl Opened {
    fn shortcuts(&mut self) -> Entity<BackgroundShortcuts> {
        self.cx.update(|_, cx| BackgroundShortcuts::get(cx))
    }

    fn switch(&mut self, id: &'static str, on: bool) {
        let shortcuts = self.shortcuts();
        shortcuts.update(&mut self.cx, |shortcuts, cx| shortcuts.set(id, on, cx));
        frames(&mut self.cx, 2);
    }

    fn standing(&mut self, id: &str) -> Option<Standing> {
        let shortcuts = self.shortcuts();
        shortcuts.read_with(&self.cx, |shortcuts, _| shortcuts.standing(id).cloned())
    }

    fn starts(&self) -> usize {
        self.recorder.starts.load(Ordering::SeqCst)
    }
}

/// Record moved to `keys` in `preferences`, as a user of the Hotkeys page
/// does.
fn move_record(preferences: &InMemoryPreferencesStore, keys: &str) {
    let mut overrides = HotkeyOverrides::new();
    assert!(overrides.set(record_id(), keys));
    preferences
        .save_hotkey_overrides(&overrides)
        .expect("the store keeps them");
}

/// Production over the in-memory services with `hotkeys`, `preferences`
/// and a counting recorder. Record is on Ctrl+Shift+R: its default,
/// except on macOS, where the default holds Command, which ADR-0248 does
/// not register (`the_default_keys_work_in_the_background_except_with_command`).
fn open_with(
    hotkeys: Arc<InMemoryGlobalHotkeys>,
    preferences: Arc<InMemoryPreferencesStore>,
) -> Opened {
    move_record(&preferences, "ctrl-shift-r");
    let recorder = Arc::new(CountingRecorder::default());
    let replay = FakeReplay::answering(Ok(file("Replay 1.mp4")));
    let mut app = TestAppContext::single();
    let services = UiServices {
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        recorder: Arc::clone(&recorder) as Arc<dyn Recorder>,
        media: MediaServices {
            replay: Some(Arc::clone(&replay) as _),
            ..MediaServices::default()
        },
        ..UiServices::in_memory()
    };
    services.scenes.service.add_scene(None).unwrap();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 5);
    Opened {
        cx,
        hotkeys,
        preferences,
        recorder,
        replay,
    }
}

fn open() -> Opened {
    open_with(
        Arc::new(InMemoryGlobalHotkeys::default()),
        Arc::new(InMemoryPreferencesStore::default()),
    )
}

fn control_shift(key: ChordKey) -> Chord {
    Chord {
        modifiers: Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        },
        key,
    }
}

#[test]
fn keys_become_the_chords_the_system_registers_or_say_why_not() {
    assert_eq!(
        chord("ctrl-shift-r"),
        Ok(control_shift(ChordKey::Letter(b'R')))
    );
    assert_eq!(chord("ctrl-shift-7"), Ok(control_shift(ChordKey::Digit(7))));
    assert_eq!(
        chord("ctrl-shift-f9"),
        Ok(control_shift(ChordKey::Function(9)))
    );
    let f9 = chord("f9").expect("a function key alone");
    assert_eq!(f9.key, ChordKey::Function(9));
    if cfg!(windows) {
        assert_eq!(chord("alt-f12"), Err(Unfit::F12));
        assert_eq!(chord("cmd-shift-r"), Err(Unfit::WindowsKey));
    } else {
        assert_eq!(chord("alt-f12").unwrap().key, ChordKey::Function(12));
        assert!(chord("cmd-shift-r").unwrap().modifiers.platform);
    }
    for unfit in [
        "ctrl-shift-,",
        "escape",
        "shift-r",
        "fn-f9",
        "ctrl-shift-f25",
        "ctrl-shift-f0",
    ] {
        assert_eq!(chord(unfit), Err(Unfit::Keys), "{unfit}");
    }
}

#[test]
fn the_default_keys_work_in_the_background() {
    let mac = cfg!(target_os = "macos");
    let expected = Chord {
        modifiers: Modifiers {
            control: !mac,
            alt: false,
            shift: true,
            platform: mac,
        },
        key: ChordKey::Letter(b'R'),
    };
    assert_eq!(chord(RECORD.keys), Ok(expected));
}

#[test]
fn every_standing_but_working_is_said_in_words() {
    let keys = "ctrl-shift-r";
    assert_eq!(Standing::Active.sentence(keys), None);
    let taken = Standing::Taken.sentence(keys).expect("a sentence");
    assert!(
        taken.starts_with("Another program uses Ctrl+Shift+R"),
        "{taken}"
    );
    assert!(
        taken.contains("does not get these keys, in front or behind"),
        "{taken}"
    );
    assert!(
        !taken.contains("only while Open Record is in front"),
        "{taken}"
    );
    for standing in [
        Standing::Waiting,
        Standing::Refused,
        Standing::Unfit(Unfit::Keys),
        Standing::Unfit(Unfit::WindowsKey),
        Standing::Unfit(Unfit::F12),
        Standing::Failed(HotkeyError::Unavailable),
    ] {
        let sentence = standing.sentence(keys).expect("a sentence");
        assert!(
            sentence.ends_with('.') || sentence.ends_with('…'),
            "{sentence}"
        );
        assert!(sentence.starts_with(char::is_uppercase), "{sentence}");
    }
    assert!(Standing::Failed(HotkeyError::Unavailable)
        .sentence(keys)
        .expect("a sentence")
        .starts_with("Global shortcuts are not available here."));
}

#[test]
fn only_actions_that_run_without_the_window_are_offered() {
    assert!(offered(record_id()));
    assert!(offered("production::StudioTransition"));
    assert!(offered(SaveClip::name_for_type()));
    assert!(!offered(ToggleChat::name_for_type()));
    assert!(!offered("production::CloseDrawer"));
}

#[test]
fn a_shortcut_switched_on_is_saved_registered_and_runs_from_the_background() {
    let mut opened = open();
    assert!(!opened.hotkeys.is_registered(), "nothing on, nothing asked");

    opened.switch(record_id(), true);
    assert!(opened
        .preferences
        .background_hotkeys()
        .expect("readable")
        .contains(record_id()));
    assert!(opened.hotkeys.is_registered());
    assert_eq!(opened.standing(record_id()), Some(Standing::Active));

    // Another application has the focus: the press arrives through the
    // port, not as a key event of the window.
    assert!(opened.hotkeys.press(HotkeyId(0)));
    frames(&mut opened.cx, 4);
    assert_eq!(opened.starts(), 1, "Record started from the background");
    assert!(opened.hotkeys.press(HotkeyId(0)));
    frames(&mut opened.cx, 4);
    assert_eq!(opened.recorder.stops.load(Ordering::SeqCst), 1);

    opened.switch(record_id(), false);
    assert!(!opened.hotkeys.is_registered(), "switched off, released");
    assert!(opened
        .preferences
        .background_hotkeys()
        .expect("readable")
        .is_empty());
    assert_eq!(opened.standing(record_id()), None);
}

#[test]
fn save_clip_saves_one_replay_per_press_in_front_and_in_the_background() {
    let clip = SaveClip::name_for_type();
    let mut opened = open();
    opened.cx.simulate_keystrokes("f8");
    frames(&mut opened.cx, 4);
    assert_eq!(opened.replay.saves(), 1, "in the window");

    opened.switch(clip, true);
    assert_eq!(opened.standing(clip), Some(Standing::Active), "F8 alone");
    assert!(opened.hotkeys.press(HotkeyId(0)));
    // The window behind a game draws nothing.
    undrawn(&mut opened.cx, 4);
    assert_eq!(opened.replay.saves(), 2, "behind another program");
}

#[test]
fn a_background_press_acts_on_the_recorder_as_it_is_now_without_a_frame() {
    let mut opened = open();
    opened.switch(record_id(), true);
    // Recording starts without the window drawing again: the view has
    // not read it.
    opened
        .recorder
        .start()
        .expect("the counting recorder starts");
    assert!(opened.hotkeys.press(HotkeyId(0)));
    undrawn(&mut opened.cx, 6);
    assert_eq!(opened.recorder.stops.load(Ordering::SeqCst), 1, "stopped");
    assert_eq!(opened.starts(), 1, "not started a second time");
    assert!(opened.hotkeys.press(HotkeyId(0)));
    undrawn(&mut opened.cx, 6);
    assert_eq!(opened.starts(), 2, "started again, still undrawn");
}

#[test]
fn a_press_acts_at_once_and_none_of_a_burst_is_lost_while_a_change_is_at_work() {
    let mut opened = open();
    let shortcuts = opened.shortcuts();
    let heard = Rc::new(Cell::new(0));
    let count = Rc::clone(&heard);
    opened
        .cx
        .update(|_, cx| cx.subscribe(&shortcuts, move |_, _, _| count.set(count.get() + 1)))
        .detach();
    opened.switch(record_id(), true);

    // No timer: the clock stands still.
    assert!(opened.hotkeys.press(HotkeyId(0)));
    opened.cx.run_until_parked();
    assert_eq!(heard.get(), 1);
    assert_eq!(opened.starts(), 1);

    let held = shortcuts.read_with(&opened.cx, |shortcuts, _| shortcuts.held());
    let at_work = held.lock().unwrap();
    // As many as the queue takes.
    let mut queued = 0;
    while opened.hotkeys.press(HotkeyId(0)) {
        queued += 1;
    }
    assert!(queued > 1);
    undrawn(&mut opened.cx, 6);
    assert_eq!(heard.get(), 1, "the registration cannot be read");
    drop(at_work);
    undrawn(&mut opened.cx, 6);
    assert_eq!(heard.get(), 1 + queued);
}

#[test]
fn two_changes_of_keys_in_a_row_leave_the_last_keys_registered() {
    let mut opened = open();
    opened.switch(record_id(), true);
    let mut first = HotkeyOverrides::new();
    assert!(first.set(record_id(), "ctrl-alt-r"));
    let mut second = HotkeyOverrides::new();
    assert!(second.set(record_id(), "ctrl-alt-t"));
    // Each change is seen before the registration of the first returns.
    opened.cx.update(|_, cx| set_shortcuts(cx, &first));
    opened.cx.update(|_, cx| set_shortcuts(cx, &second));
    assert_eq!(opened.standing(record_id()), Some(Standing::Waiting));
    frames(&mut opened.cx, 3);
    assert_eq!(opened.standing(record_id()), Some(Standing::Active));
    assert!(opened.hotkeys.is_registered());
    assert!(opened.hotkeys.press(HotkeyId(0)));
    frames(&mut opened.cx, 4);
    assert_eq!(opened.starts(), 1, "the last keys work");
}

#[test]
fn keys_another_program_holds_are_said_in_words_and_never_fire() {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    hotkeys.hold_elsewhere(control_shift(ChordKey::Letter(b'R')));
    let mut opened = open_with(hotkeys, Arc::new(InMemoryPreferencesStore::default()));

    opened.switch(record_id(), true);
    let standing = opened.standing(record_id());
    assert_eq!(standing, Some(Standing::Taken));
    let sentence = standing
        .and_then(|standing| standing.sentence("ctrl-shift-r"))
        .expect("the page says why");
    assert!(
        sentence.contains("Another program uses Ctrl+Shift+R"),
        "{sentence}"
    );
    assert!(
        !opened.hotkeys.press(HotkeyId(0)),
        "a taken chord never fires"
    );
    frames(&mut opened.cx, 4);
    assert_eq!(opened.starts(), 0);
}

#[test]
fn a_change_of_keys_registers_the_new_keys_and_unfit_keys_release_them() {
    let mut opened = open();
    opened.switch(record_id(), true);
    assert_eq!(opened.hotkeys.registrations(), 1);

    let mut moved = HotkeyOverrides::new();
    assert!(moved.set(record_id(), "ctrl-alt-r"));
    opened.cx.update(|_, cx| set_shortcuts(cx, &moved));
    frames(&mut opened.cx, 2);
    assert_eq!(opened.hotkeys.registrations(), 2, "registered again");
    assert_eq!(opened.standing(record_id()), Some(Standing::Active));
    assert!(opened.hotkeys.press(HotkeyId(0)));
    frames(&mut opened.cx, 4);
    assert_eq!(opened.starts(), 1);

    // The same keys bound again ask nothing of the system.
    opened.cx.update(|_, cx| set_shortcuts(cx, &moved));
    frames(&mut opened.cx, 2);
    assert_eq!(opened.hotkeys.registrations(), 2);

    let mut unfit = HotkeyOverrides::new();
    assert!(unfit.set(record_id(), "ctrl-shift-,"));
    opened.cx.update(|_, cx| set_shortcuts(cx, &unfit));
    frames(&mut opened.cx, 2);
    assert_eq!(
        opened.standing(record_id()),
        Some(Standing::Unfit(Unfit::Keys))
    );
    assert!(!opened.hotkeys.is_registered(), "nothing left to register");
}

#[test]
fn the_switches_saved_are_registered_at_start() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut saved = BackgroundHotkeys::new();
    assert!(saved.insert(record_id()));
    assert!(
        saved.insert(ToggleChat::name_for_type()),
        "kept, not offered"
    );
    preferences
        .save_background_hotkeys(&saved)
        .expect("the store keeps them");
    let mut opened = open_with(Arc::new(InMemoryGlobalHotkeys::default()), preferences);
    let shortcuts = opened.shortcuts();
    frames(&mut opened.cx, 2);
    assert!(opened.hotkeys.is_registered());
    let (record_on, chat_on) = shortcuts.read_with(&opened.cx, |shortcuts, _| {
        (
            shortcuts.is_on(record_id()),
            shortcuts.is_on(ToggleChat::name_for_type()),
        )
    });
    assert!(record_on);
    assert!(!chat_on, "the chat is not offered in the background");
}

#[test]
fn with_no_switch_on_the_start_asks_the_system_for_nothing() {
    // Nothing saved, then only a shortcut that is not offered in the
    // background: the window opens and draws, and the adapter is never
    // asked to register, so a start registers no system-wide key.
    let mut kept = BackgroundHotkeys::new();
    assert!(kept.insert(ToggleChat::name_for_type()));
    for saved in [BackgroundHotkeys::new(), kept] {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        preferences
            .save_background_hotkeys(&saved)
            .expect("the store keeps them");
        let mut opened = open_with(Arc::new(InMemoryGlobalHotkeys::default()), preferences);
        let shortcuts = opened.shortcuts();
        frames(&mut opened.cx, 5);
        undrawn(&mut opened.cx, 5);
        assert_eq!(opened.hotkeys.registrations(), 0, "{saved:?}");
        assert!(!opened.hotkeys.is_registered());
        let on = shortcuts.read_with(&opened.cx, |shortcuts, _| {
            shortcuts.is_on(ToggleChat::name_for_type()) || shortcuts.is_on(record_id())
        });
        assert!(!on);
    }
}

#[test]
fn without_a_system_adapter_the_switch_says_global_shortcuts_are_not_available() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    move_record(&preferences, "ctrl-shift-r");
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: preferences as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 2);
    let shortcuts = cx.update(|_, cx| BackgroundShortcuts::get(cx));
    shortcuts.update(&mut cx, |shortcuts, cx| {
        shortcuts.set(record_id(), true, cx);
    });
    frames(&mut cx, 2);
    let standing =
        shortcuts.read_with(&cx, |shortcuts, _| shortcuts.standing(record_id()).cloned());
    assert_eq!(standing, Some(Standing::Failed(HotkeyError::Unavailable)));
    let sentence = standing
        .and_then(|standing| standing.sentence("ctrl-shift-r"))
        .expect("the page says why");
    assert_eq!(
        sentence,
        "Global shortcuts are not available here. It works only while Open Record is in front."
    );
}
