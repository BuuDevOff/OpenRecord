//! The shortcuts that show a scene, in the whole tab over the in-memory
//! services: given keys as the Hotkeys page does, pressed in the window
//! and from the background, while recording and in studio mode.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::{GlobalHotkeys, HotkeyId};
use openrecord_application::ports::preferences::{HotkeyOverrides, PreferencesStore};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::StudioCanvas;

use super::hotkeys::{
    set_shortcuts, shortcut_table, works_in_background, BackgroundShortcuts, Part, Standing,
};
use super::scene_shortcuts::{action, all, place};
use super::studio::StudioBar;
use super::ProductionView;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// A recorder that records all along and notes every order it is given.
#[derive(Default)]
struct Recording(Mutex<Vec<&'static str>>);

impl Recording {
    fn note(&self, order: &'static str) {
        self.0.lock().expect("the lock").push(order);
    }
}

impl Recorder for Recording {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Recording {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::ZERO,
            note: None,
            paused: false,
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.note("start");
        Err(RecorderError::NotRecording)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.note("stop");
        Err(RecorderError::NotRecording)
    }
}

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    hotkeys: Arc<InMemoryGlobalHotkeys>,
    recorder: Arc<Recording>,
    service: Arc<SceneService>,
    scenes: [SceneId; 3],
}

impl Opened {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(FRAME);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.frames(2);
    }

    /// The scene on air on the PC canvas.
    fn on_air(&self) -> Option<SceneId> {
        self.view.read_with(&self.cx, |view, cx| {
            view.studio.read(cx).service.program(StudioCanvas::Pc)
        })
    }
}

/// The identifier of the shortcut of the scene `number`, from 1.
fn id(number: usize) -> &'static str {
    all()[number - 1].0
}

/// The tab over three scenes, the first active, with a recording that
/// runs. Scenes 2, 3 and 9 have the keys Ctrl+2, Ctrl+3 and Ctrl+9.
fn open() -> Opened {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let recorder = Arc::new(Recording::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut keys = HotkeyOverrides::new();
    for (number, chosen) in [(2, "ctrl-2"), (3, "ctrl-3"), (9, "ctrl-9")] {
        assert!(keys.set(id(number), chosen));
    }
    preferences
        .save_hotkey_overrides(&keys)
        .expect("the store keeps them");
    let services = UiServices {
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        recorder: Arc::clone(&recorder) as Arc<dyn Recorder>,
        preferences,
        ..UiServices::in_memory()
    };
    let service = Arc::clone(&services.scenes.service);
    let scenes = ["Game", "Talk", "Pause"]
        .map(|name| service.add_scene(Some(name)).expect("a scene is added"));
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the view");
    let cx = VisualTestContext::from_window(window.into(), &app);
    let mut opened = Opened {
        cx,
        view,
        hotkeys,
        recorder,
        service,
        scenes,
    };
    opened.cx.run_until_parked();
    opened.frames(5);
    opened
}

#[test]
fn a_scene_shortcut_shows_the_scene_at_its_place_while_recording() {
    let mut opened = open();
    let [game, talk, pause] = opened.scenes;
    assert_eq!(opened.on_air(), Some(game));

    opened.press("ctrl-2");
    assert_eq!(opened.service.active(), Some(talk));
    assert_eq!(opened.on_air(), Some(talk));
    opened.press("ctrl-3");
    assert_eq!(opened.on_air(), Some(pause));

    // A place without a scene does nothing, nor do keys nobody chose.
    opened.press("ctrl-9");
    opened.press("ctrl-1");
    assert_eq!(opened.on_air(), Some(pause));

    // The place counts: the scene moved to the second row is shown.
    opened
        .service
        .move_scene(game, 1, None)
        .expect("the scene moves");
    opened.frames(2);
    opened.press("ctrl-2");
    assert_eq!(opened.on_air(), Some(game));
    assert!(
        opened.recorder.0.lock().expect("the lock").is_empty(),
        "the recording was not touched"
    );
}

#[test]
fn a_scene_shortcut_prepares_the_preview_in_studio_mode() {
    let mut opened = open();
    let [game, talk, _] = opened.scenes;
    let bar = opened
        .view
        .read_with(&opened.cx, |view, _| view.studio.clone());
    bar.update(&mut opened.cx, StudioBar::toggle_mode);
    opened.frames(2);
    opened.press("ctrl-2");
    let preview = bar.read_with(&opened.cx, |bar, _| bar.service.preview(StudioCanvas::Pc));
    assert_eq!(preview, Some(talk));
    assert_eq!(opened.on_air(), Some(game), "nothing goes on air yet");
}

#[test]
fn a_scene_shortcut_switched_on_works_from_the_background() {
    let mut opened = open();
    let [_, talk, _] = opened.scenes;
    let shortcuts = opened.cx.update(|_, cx| BackgroundShortcuts::get(cx));
    shortcuts.update(&mut opened.cx, |shortcuts, cx| {
        shortcuts.set(id(2), true, cx);
    });
    opened.frames(2);
    let standing = |opened: &Opened| {
        shortcuts.read_with(&opened.cx, |shortcuts, _| {
            shortcuts.standing(id(2)).cloned()
        })
    };
    assert_eq!(standing(&opened), Some(Standing::Active));

    // The press arrives through the port: a game has the focus.
    assert!(opened.hotkeys.press(HotkeyId(0)));
    opened.frames(4);
    assert_eq!(opened.on_air(), Some(talk));

    // Without keys nothing is registered; with new ones it is again.
    opened
        .cx
        .update(|_, cx| set_shortcuts(cx, &HotkeyOverrides::new()));
    opened.frames(2);
    assert!(!opened.hotkeys.is_registered());
    let mut keys = HotkeyOverrides::new();
    assert!(keys.set(id(2), "f9"));
    opened.cx.update(|_, cx| set_shortcuts(cx, &keys));
    opened.frames(2);
    assert_eq!(standing(&opened), Some(Standing::Active));
}

/// The switches saved are read again at the next start.
#[test]
fn a_scene_shortcut_saved_for_the_background_is_registered_at_start() {
    use openrecord_application::ports::preferences::BackgroundHotkeys;

    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut keys = HotkeyOverrides::new();
    assert!(keys.set(id(1), "ctrl-alt-1"));
    preferences.save_hotkey_overrides(&keys).expect("saved");
    let mut on = BackgroundHotkeys::new();
    assert!(on.insert(id(1)));
    preferences.save_background_hotkeys(&on).expect("saved");
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        preferences: preferences as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    let shortcuts = app.update(BackgroundShortcuts::get);
    app.run_until_parked();
    assert!(hotkeys.is_registered());
    assert!(shortcuts.read_with(&app, |shortcuts, _| shortcuts.is_on(id(1))));
}

#[test]
fn the_page_lists_nine_scenes_without_keys_which_may_work_in_the_background() {
    let app = TestAppContext::single();
    let table = app.read(shortcut_table);
    let listed: Vec<&str> = table.rows_of(Part::Tab).map(|(_, row)| row.id).collect();
    for (index, (id, _)) in all().into_iter().enumerate() {
        assert!(listed.contains(&id), "{id}");
        assert_eq!(table.keys(id), None, "{id}");
        assert!(works_in_background(id), "{id}");
        assert_eq!(place(id), Some(index), "{id}");
        assert!(action(id).is_some_and(|action| action.name() == id));
    }
    assert_eq!(place("production::ToggleRecord"), None);
}
