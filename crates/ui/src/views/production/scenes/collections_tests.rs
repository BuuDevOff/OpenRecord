//! The collection menu of the scenes rail (ADR-0129) in GPUI's test
//! window (ADR-0040), over an in-memory library of scene collections and
//! a map of collection files picked through the test platform's file
//! dialogs. Every action runs by pointer and by keyboard alone; nothing is
//! on screen and nothing touches the disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemorySceneLibrary;
use openrecord_application::ports::scene_import::SceneImport;
use openrecord_application::ports::scene_report::{ImportLine, ImportState, ImportedThing};
use openrecord_application::ports::scenes::{
    CollectionKey, CollectionSummary, SceneCollectionFiles, SceneCollectionLibrary, SceneDocument,
};
use openrecord_application::services::scene::{EditLabel, SceneCollections, SceneService};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::menus::{entry_at, MenuKind, MenuLine};
use super::model::{source_rows, RowKind};
use super::{demo, Removal, RenameTarget, ScenesRail};
use crate::services::{ScenePersistence, SceneServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::import_report::{self, ImportReportView};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// More Tab presses than the tab has stops.
const MOST_STOPS: usize = 80;
/// The smallest tab (960 x 600 less the title bar and padding) and a
/// 1440 x 900 window.
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1440.0, 900.0)];

/// Ids of the sample scenes, the same in both sample collections.
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);
const OVERLAY: SceneId = SceneId::from_raw(40);
const BRAND: SceneItemId = SceneItemId::from_raw(23);

/// A library that fails to read one collection on demand, as a file
/// corrupted after it was listed would.
#[derive(Default)]
struct Library {
    inner: InMemorySceneLibrary,
    broken: Mutex<Option<CollectionKey>>,
}

impl Library {
    fn break_key(&self, key: &CollectionKey) {
        *self.broken.lock().unwrap() = Some(key.clone());
    }
}

impl SceneCollectionLibrary for Library {
    fn list(&self) -> Result<Vec<CollectionSummary>, ApplicationError> {
        self.inner.list()
    }

    fn load(&self, key: &CollectionKey) -> Result<SceneDocument, ApplicationError> {
        if self.broken.lock().unwrap().as_ref() == Some(key) {
            return Err(ApplicationError::Adapter(
                "the scene collection file is not valid".into(),
            ));
        }
        self.inner.load(key)
    }

    fn save(&self, key: &CollectionKey, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.inner.save(key, document)
    }

    fn create(&self, document: &SceneDocument) -> Result<CollectionKey, ApplicationError> {
        self.inner.create(document)
    }

    fn delete(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        self.inner.delete(key)
    }

    fn current(&self) -> Result<Option<CollectionKey>, ApplicationError> {
        self.inner.current()
    }

    fn set_current(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        self.inner.set_current(key)
    }
}

/// Collection files kept in a map: a path the map does not hold reads
/// as a file that is not a scene collection.
#[derive(Default)]
struct Files {
    files: Mutex<HashMap<PathBuf, SceneDocument>>,
}

impl Files {
    fn put(&self, path: &str, document: SceneDocument) {
        self.files.lock().unwrap().insert(path.into(), document);
    }

    fn get(&self, path: &str) -> Option<SceneDocument> {
        self.files.lock().unwrap().get(Path::new(path)).cloned()
    }
}

impl SceneCollectionFiles for Files {
    fn read(&self, path: &Path) -> Result<SceneDocument, ApplicationError> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| ApplicationError::Adapter("the file is not a scene collection".into()))
    }

    /// A file under `obs` is one of another program, with one line.
    fn read_import(&self, path: &Path) -> Result<SceneImport, ApplicationError> {
        let mut read = SceneImport::from(self.read(path)?);
        if path.starts_with("obs") {
            read.lines.push(ImportLine {
                name: "Odd".to_owned(),
                id: "some_plugin".to_owned(),
                thing: ImportedThing::Source,
                of: None,
                state: ImportState::NotSupported,
                reasons: Vec::new(),
                settings: Vec::new(),
                plugin: None,
            });
        }
        Ok(read)
    }

    fn write(&self, path: &Path, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_owned(), document.clone());
        Ok(())
    }

    fn is_there(&self, path: &Path) -> bool {
        !path.starts_with("gone")
    }

    fn suggested_directory(&self) -> Option<PathBuf> {
        Some("collections".into())
    }
}

/// The sample scenes as a collection named `name`.
fn sample(name: &str) -> SceneDocument {
    let mut document = demo::sample();
    document.collection.rename(name).expect("a valid name");
    document
}

struct Rig {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    collections: Arc<SceneCollections>,
    library: Arc<Library>,
    files: Arc<Files>,
    service: Arc<SceneService>,
    talk: CollectionKey,
    game: CollectionKey,
}

/// Production `width` x `height` over a library holding "Talk show"
/// (open) and "Game", both the sample scenes, plus whatever `extra` adds.
fn open_sized(width: f32, height: f32, extra: impl FnOnce(&Library)) -> Rig {
    let library = Arc::new(Library::default());
    let talk = library.create(&sample("Talk show")).unwrap();
    let game = library.create(&sample("Game")).unwrap();
    library.set_current(&talk).unwrap();
    extra(&library);
    let opened = SceneCollections::open(Arc::clone(&library) as Arc<dyn SceneCollectionLibrary>)
        .expect("the library opens");
    let collections = Arc::new(opened.collections);
    let service = Arc::clone(collections.service());
    let files = Arc::new(Files::default());
    let mut services = UiServices::in_memory();
    services.scenes = SceneServices::from_collections(
        Arc::clone(&collections),
        Arc::clone(&files) as Arc<dyn SceneCollectionFiles>,
        ScenePersistence::Memory,
    );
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
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.run_until_parked();
    frames(&mut cx, 30);
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    Rig {
        cx,
        rail,
        collections,
        library,
        files,
        service,
        talk,
        game,
    }
}

fn open() -> Rig {
    open_sized(1440.0, 900.0, |_| {})
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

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

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    frames(cx, 1);
}

fn click(rig: &mut Rig, selector: &str) {
    // GPUI looks debug selectors up by a static name.
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    let bounds = rig
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    rig.cx.simulate_click(bounds.center(), Modifiers::none());
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 3);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn button_focus(rig: &Rig) -> FocusHandle {
    rig.rail
        .read_with(&rig.cx, |rail, _| rail.collection.focus.clone())
}

/// Press Tab until the collection button has the focus.
fn tab_to_button(rig: &mut Rig) {
    let target = button_focus(rig);
    for _ in 0..MOST_STOPS {
        if focused(&mut rig.cx).as_ref() == Some(&target) {
            return;
        }
        press(&mut rig.cx, "tab");
    }
    panic!("Tab never reached the collection button in {MOST_STOPS} presses");
}

fn menu_kind(rig: &Rig) -> Option<MenuKind> {
    rig.rail
        .read_with(&rig.cx, |rail, _| rail.menu.as_ref().map(|open| open.kind))
}

fn lines(rig: &Rig) -> Vec<MenuLine> {
    rig.rail
        .read_with(&rig.cx, |rail, _| rail.menu_lines(MenuKind::Collections))
}

/// The entry index of `label` in the collection menu.
fn entry_index(rig: &Rig, label: &str) -> usize {
    let lines = lines(rig);
    (0..)
        .map_while(|index| entry_at(&lines, index).map(|entry| (index, entry)))
        .find(|(_, entry)| entry.label == label)
        .map_or_else(
            || panic!("the menu offers {label}: {lines:?}"),
            |(index, _)| index,
        )
}

fn entry_disabled(rig: &Rig, label: &str) -> Option<String> {
    let lines = lines(rig);
    entry_at(&lines, entry_index(rig, label)).and_then(|entry| entry.disabled.clone())
}

/// Open the collection menu by pointer and run `label`.
fn choose(rig: &mut Rig, label: &str) {
    click(rig, "scene-rail-collection");
    assert_eq!(menu_kind(rig), Some(MenuKind::Collections));
    let index = entry_index(rig, label);
    click(rig, &format!("scene-rail-menu-item-{index}"));
}

/// Open the collection menu from the keyboard and run `label`: Tab to
/// the button, Enter, Down until it is highlighted, Enter.
fn choose_by_keys(rig: &mut Rig, label: &str) {
    tab_to_button(rig);
    press(&mut rig.cx, "enter");
    assert_eq!(
        menu_kind(rig),
        Some(MenuKind::Collections),
        "Enter opens it"
    );
    let wanted = entry_index(rig, label);
    for _ in 0..MOST_STOPS {
        let highlighted = rig.rail.read_with(&rig.cx, |rail, _| {
            rail.menu.as_ref().and_then(|open| open.highlighted)
        });
        if highlighted == Some(wanted) {
            press(&mut rig.cx, "enter");
            return;
        }
        press(&mut rig.cx, "down");
    }
    panic!("Down never reached {label}");
}

fn open_name(rig: &Rig) -> String {
    rig.service.snapshot().name().to_owned()
}

fn names(rig: &Rig) -> Vec<Option<String>> {
    rig.library
        .list()
        .unwrap()
        .into_iter()
        .map(|summary| summary.name)
        .collect()
}

fn notice(rig: &Rig) -> Option<String> {
    rig.rail.read_with(&rig.cx, |rail, _| {
        rail.notice.as_ref().map(|(_, text)| text.to_string())
    })
}

fn rename_state(rig: &Rig) -> Option<(String, Option<String>)> {
    rig.rail.read_with(&rig.cx, |rail, cx| {
        rail.rename
            .as_ref()
            .filter(|rename| rename.target == RenameTarget::Collection)
            .map(|rename| {
                (
                    rename.input.read(cx).text().to_owned(),
                    rename.error.as_ref().map(ToString::to_string),
                )
            })
    })
}

#[test]
fn no_library_shows_no_collection_button() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices::in_memory());
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 5);
    assert!(cx.debug_bounds("scene-rail-collection").is_none());

    // A library whose service is not the rail's is not offered either.
    let library: Arc<dyn SceneCollectionLibrary> = Arc::new(InMemorySceneLibrary::default());
    let collections = Arc::new(SceneCollections::open(library).unwrap().collections);
    let mut scenes = SceneServices::in_memory();
    scenes.collections = Some(collections);
    assert!(scenes.library().is_none());
}

#[test]
fn the_menu_lists_the_collections_and_opens_another_by_pointer() {
    for (width, height) in SIZES {
        let mut rig = open_sized(width, height, |library| {
            library.inner.add_unreadable().unwrap();
        });
        assert!(rig.cx.debug_bounds("scene-rail-collection").is_some());
        click(&mut rig, "scene-rail-collection");
        let shown: Vec<(String, Option<&'static str>)> = {
            let lines = lines(&rig);
            (0..)
                .map_while(|index| entry_at(&lines, index))
                .map(|entry| (entry.label.clone(), entry.hint))
                .collect()
        };
        assert_eq!(shown[0], ("Talk show".to_owned(), Some("Open")));
        assert_eq!(shown[1], ("Game".to_owned(), None));
        assert!(shown.contains(&("Remove unreadable collection 1…".to_owned(), None)));
        press(&mut rig.cx, "escape");

        // Select an item and fold its group, then open "Game", whose ids
        // are the same: nothing aimed at "Talk show" survives.
        rig.rail.update(&mut rig.cx, |rail, cx| {
            rail.selection.select_only(ItemOn::pc(BRAND));
            rail.collapsed.insert(ItemOn::pc(BRAND));
            cx.notify();
        });
        let epoch = rig.rail.read_with(&rig.cx, |rail, _| rail.collection.epoch);
        click(&mut rig, "scene-rail-collection");
        let game = entry_index(&rig, "Game");
        click(&mut rig, &format!("scene-rail-menu-item-{game}"));
        assert_eq!(rig.collections.open_key(), rig.game);
        assert_eq!(open_name(&rig), "Game");
        assert_eq!(rig.service.undo_depth(), 0, "no history crosses a switch");
        rig.rail.read_with(&rig.cx, |rail, _| {
            assert!(rail.menu.is_none());
            assert_eq!(rail.selection.items(), []);
            assert!(rail.collapsed.is_empty());
            assert_eq!(
                rail.collection.epoch,
                epoch + 1,
                "drags begun before are dropped"
            );
            assert_eq!(rail.collection.open.as_ref(), Some(&rig.game));
        });
        // The nested scene and the group are in the tree of the new one.
        let kinds: Vec<RowKind> = rig.rail.read_with(&rig.cx, |rail, _| {
            let scene = rail
                .scene_on(StudioCanvas::Pc)
                .expect("Main camera is active");
            assert_eq!(scene.id, MAIN_CAMERA);
            source_rows(
                &rail.snapshot,
                scene,
                StudioCanvas::Pc,
                &rail.collapsed,
                &rail.selection,
            )
            .into_iter()
            .map(|row| row.kind)
            .collect()
        });
        assert!(kinds.contains(&RowKind::Scene));
        assert!(kinds.iter().any(|kind| matches!(
            kind,
            RowKind::Group {
                members: 2,
                expanded: true
            }
        )));
        // The library recorded it for the next start.
        assert_eq!(rig.library.current().unwrap(), Some(rig.game.clone()));
    }
}

#[test]
fn the_keyboard_opens_the_menu_moves_in_it_and_closes_it() {
    let mut rig = open();
    tab_to_button(&mut rig);
    press(&mut rig.cx, "enter");
    assert_eq!(menu_kind(&rig), Some(MenuKind::Collections));
    let highlighted = rig.rail.read_with(&rig.cx, |rail, _| {
        rail.menu.as_ref().and_then(|open| open.highlighted)
    });
    assert_eq!(highlighted, Some(0), "the first collection is highlighted");
    press(&mut rig.cx, "escape");
    assert_eq!(menu_kind(&rig), None);
    assert_eq!(
        focused(&mut rig.cx),
        Some(button_focus(&rig)),
        "the focus comes back"
    );

    choose_by_keys(&mut rig, "Game");
    assert_eq!(rig.collections.open_key(), rig.game);
    assert_eq!(focused(&mut rig.cx), Some(button_focus(&rig)));
    choose_by_keys(&mut rig, "Talk show");
    assert_eq!(rig.collections.open_key(), rig.talk);
}

#[test]
fn a_new_collection_opens_and_asks_for_its_name() {
    let mut rig = open();
    choose_by_keys(&mut rig, "New collection");
    assert_eq!(open_name(&rig), "Untitled");
    assert_eq!(rig.service.snapshot().scenes().len(), 0);
    assert_eq!(
        rename_state(&rig),
        Some(("Untitled".to_owned(), None)),
        "the field opens with the name selected"
    );
    type_text(&mut rig.cx, "Podcast");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(rename_state(&rig), None);
    assert_eq!(open_name(&rig), "Podcast");
    assert_eq!(focused(&mut rig.cx), Some(button_focus(&rig)));
    rig.service.flush().unwrap();
    assert_eq!(
        names(&rig),
        [
            Some("Talk show".to_owned()),
            Some("Game".to_owned()),
            Some("Podcast".to_owned())
        ]
    );

    // By pointer too: the next one is "Untitled" again, the name is free.
    choose(&mut rig, "New collection");
    assert_eq!(open_name(&rig), "Untitled");
    press(&mut rig.cx, "escape");
    assert_eq!(rename_state(&rig), None);
    assert_eq!(names(&rig).len(), 4);
}

#[test]
fn duplicate_copies_the_open_collection_and_opens_the_copy() {
    let mut rig = open();
    rig.service
        .rename_scene(MAIN_CAMERA, "Unsaved edit")
        .unwrap();
    choose(&mut rig, "Duplicate collection");
    let copy = rig.collections.open_key();
    assert_ne!(copy, rig.talk);
    assert_eq!(open_name(&rig), "Talk show 2");
    let snapshot = rig.service.snapshot();
    assert_eq!(snapshot.scenes().len(), 4);
    assert_eq!(snapshot.scene(MAIN_CAMERA).unwrap().name, "Unsaved edit");
    assert_eq!(rig.service.undo_depth(), 0);

    // A copy of the copy is numbered after its own name.
    choose_by_keys(&mut rig, "Duplicate collection");
    assert_eq!(open_name(&rig), "Talk show 2 2");
    assert_eq!(names(&rig).len(), 4);
}

#[test]
fn rename_takes_a_free_name_and_says_why_another_is_refused() {
    let mut rig = open();
    choose(&mut rig, "Rename collection…");
    assert_eq!(rename_state(&rig), Some(("Talk show".to_owned(), None)));

    // A name another collection has stays in the field with the reason.
    type_text(&mut rig.cx, "Game");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(
        rename_state(&rig),
        Some((
            "Game".to_owned(),
            Some("Another collection has this name.".to_owned())
        ))
    );
    assert_eq!(open_name(&rig), "Talk show");
    press(&mut rig.cx, "escape");
    assert_eq!(rename_state(&rig), None);

    // A blank name, from the keyboard.
    choose_by_keys(&mut rig, "Rename collection…");
    press(&mut rig.cx, "backspace");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(
        rename_state(&rig).and_then(|(_, error)| error),
        Some("Enter a name.".to_owned())
    );
    press(&mut rig.cx, "escape");

    // A free name is taken, and the button shows it.
    choose_by_keys(&mut rig, "Rename collection…");
    type_text(&mut rig.cx, "Morning show");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(rename_state(&rig), None);
    assert_eq!(open_name(&rig), "Morning show");
    click(&mut rig, "scene-rail-collection");
    assert_eq!(entry_index(&rig, "Morning show"), 0);
    press(&mut rig.cx, "escape");
}

/// A rename still running when another collection command starts ends as
/// usual, and so does the command: the next rename is taken.
#[test]
fn a_rename_and_another_command_run_at_once_and_the_next_rename_is_taken() {
    let mut rig = open();
    rig.rail.update(&mut rig.cx, |rail, cx| {
        rail.commit_collection_rename("Morning show".to_owned(), false, cx);
        rail.duplicate_collection(cx);
    });
    frames(&mut rig.cx, 3);
    assert!(names(&rig).contains(&Some("Morning show".to_owned())));
    assert_eq!(names(&rig).len(), 3, "the copy was made");
    rig.rail.update(&mut rig.cx, |rail, cx| {
        assert!(!rail.collection.busy);
        rail.commit_collection_rename("Evening show".to_owned(), false, cx);
    });
    frames(&mut rig.cx, 3);
    assert_eq!(open_name(&rig), "Evening show");
}

#[test]
fn undo_and_redo_reach_a_rename_but_not_across_a_switch() {
    let mut rig = open();
    choose(&mut rig, "Rename collection…");
    type_text(&mut rig.cx, "Morning show");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(open_name(&rig), "Morning show");
    assert_eq!(rig.service.undo_label(), Some(EditLabel::RenameCollection));

    // The More menu names it; its keys undo and redo from the rail.
    let more = rig
        .rail
        .read_with(&rig.cx, |rail, _| rail.menu_lines(MenuKind::SceneMore));
    assert!(more.iter().any(|line| matches!(
        line,
        MenuLine::Entry(entry) if entry.label == "Undo rename collection" && entry.disabled.is_none()
    )));
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-shift-z"
    };
    press(&mut rig.cx, undo);
    assert_eq!(open_name(&rig), "Talk show");
    press(&mut rig.cx, redo);
    assert_eq!(open_name(&rig), "Morning show");

    choose(&mut rig, "Game");
    assert_eq!(rig.service.undo_label(), None);
    press(&mut rig.cx, undo);
    assert_eq!(open_name(&rig), "Game", "nothing to undo after a switch");
    // The rename was saved with the collection it was made in.
    assert_eq!(names(&rig)[0], Some("Morning show".to_owned()));
}

#[test]
fn remove_asks_first_then_opens_another_collection() {
    let mut rig = open();
    choose(&mut rig, "Remove collection…");
    let question = rig.rail.read_with(&rig.cx, |rail, _| {
        let Some(Removal::Collection(key)) = &rail.removal else {
            panic!("a collection removal is asked");
        };
        rail.collection_question(key)
    });
    assert_eq!(
        question.as_deref(),
        Some("Remove the collection “Talk show” and its 4 scenes? “Game” opens in its place. Its file is kept aside.")
    );
    // Escape keeps it.
    press(&mut rig.cx, "escape");
    assert_eq!(names(&rig).len(), 2);
    assert_eq!(rig.collections.open_key(), rig.talk);

    // From the keyboard: the question takes the focus on Keep; Tab to
    // Remove and Enter.
    choose_by_keys(&mut rig, "Remove collection…");
    let (keep, confirm) = rig.rail.read_with(&rig.cx, |rail, _| {
        (rail.focus.keep.clone(), rail.focus.confirm.clone())
    });
    assert_eq!(focused(&mut rig.cx), Some(keep));
    press(&mut rig.cx, "tab");
    assert_eq!(focused(&mut rig.cx), Some(confirm));
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(rig.collections.open_key(), rig.game);
    assert_eq!(names(&rig), [Some("Game".to_owned())]);
    assert!(rig
        .rail
        .read_with(&rig.cx, |rail, _| rail.removal.is_none()));

    // The last one that can be opened stays.
    click(&mut rig, "scene-rail-collection");
    assert_eq!(
        entry_disabled(&rig, "Remove collection…"),
        Some("Add another collection first".to_owned())
    );
}

#[test]
fn an_unreadable_collection_is_removed_by_pointer_and_never_opened() {
    let mut unreadable = None;
    let mut rig = open_sized(1440.0, 900.0, |library| {
        unreadable = Some(library.inner.add_unreadable().unwrap());
    });
    choose(&mut rig, "Remove unreadable collection 1…");
    let question = rig.rail.read_with(&rig.cx, |rail, _| {
        rail.collection_question(unreadable.as_ref().unwrap())
    });
    assert!(question
        .unwrap()
        .starts_with("Remove this collection? It cannot be opened"));
    click(&mut rig, "scene-rail-confirm-remove");
    assert_eq!(rig.collections.open_key(), rig.talk, "the open one stays");
    assert_eq!(names(&rig).len(), 2);
    assert!(!names(&rig).contains(&None));
}

#[test]
fn a_collection_that_cannot_be_read_any_more_is_not_opened() {
    let mut rig = open();
    click(&mut rig, "scene-rail-collection");
    let game = entry_index(&rig, "Game");
    rig.library.break_key(&rig.game);
    click(&mut rig, &format!("scene-rail-menu-item-{game}"));
    assert_eq!(rig.collections.open_key(), rig.talk);
    assert_eq!(open_name(&rig), "Talk show");
    let notice = notice(&rig).expect("the refusal is said");
    assert!(notice.starts_with("Collection not opened."), "{notice}");
    assert!(
        !notice.contains('/') && !notice.contains('\\'),
        "no path: {notice}"
    );
}

#[test]
fn import_adds_a_file_as_a_new_collection_and_export_writes_the_open_one() {
    let mut rig = open();
    rig.files.put("friend.json", sample("Game"));

    // Import: the name is taken, so it is numbered; the copy opens.
    choose(&mut rig, "Import collection…");
    assert!(rig.cx.did_prompt_for_paths());
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["friend.json".into()]));
    frames(&mut rig.cx, 3);
    assert_eq!(open_name(&rig), "Game 2");
    assert_eq!(names(&rig).len(), 3);
    assert_eq!(rig.service.snapshot().scenes().len(), 4);

    // A file that is not a collection says why and adds nothing.
    choose_by_keys(&mut rig, "Import collection…");
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["garbage.json".into()]));
    frames(&mut rig.cx, 3);
    let refused = notice(&rig).expect("the reason");
    assert_eq!(
        refused,
        "Could not import the collection: the file is not a scene collection."
    );
    assert_eq!(names(&rig).len(), 3);

    // A cancelled dialog does nothing.
    choose(&mut rig, "Import collection…");
    rig.cx.simulate_path_prompt_response(|_| None);
    frames(&mut rig.cx, 3);
    assert_eq!(names(&rig).len(), 3);

    // Export writes the open collection, unsaved edits included, in the
    // folder the port suggests.
    rig.service
        .rename_scene(MAIN_CAMERA, "Just edited")
        .unwrap();
    let offered = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&offered);
    choose_by_keys(&mut rig, "Export collection…");
    assert!(rig.cx.did_prompt_for_new_path());
    rig.cx.simulate_new_path_selection(move |directory| {
        *seen.lock().unwrap() = Some(directory.to_owned());
        Some("out.json".into())
    });
    frames(&mut rig.cx, 3);
    assert_eq!(*offered.lock().unwrap(), Some(PathBuf::from("collections")));
    let written = rig
        .files
        .get("out.json")
        .expect("the collection was written");
    assert_eq!(written.collection.name(), "Game 2");
    assert_eq!(
        written.collection.scene(MAIN_CAMERA).unwrap().name,
        "Just edited"
    );
    assert!(written.collection.scene(OVERLAY).is_some());
}

#[test]
fn a_collection_of_another_program_brings_its_report() {
    let mut rig = open();
    rig.cx.update(|_, cx| ImportReportView::install(cx));
    rig.files.put("friend.json", sample("Friend"));
    rig.files.put("obs/friend.json", sample("Friend"));
    for (path, told) in [("friend.json", false), ("obs/friend.json", true)] {
        choose(&mut rig, "Import collection…");
        rig.cx
            .simulate_path_prompt_response(|_| Some(vec![path.into()]));
        frames(&mut rig.cx, 3);
        let has = rig.cx.update(|_, cx| import_report::has_last(cx));
        assert_eq!(has, told, "{path}");
    }
}

#[test]
fn an_imported_collection_names_the_sources_whose_files_are_elsewhere() {
    let service = SceneService::in_memory();
    let scene = service.add_scene(None).unwrap();
    for (name, file) in [("Logo", "here/logo.png"), ("Frame", "gone/frame.png")] {
        let kind = SourceKind::Image {
            file: Some(file.into()),
        };
        service.add_source(scene, kind, Some(name)).unwrap();
    }
    let mut document = sample("Friend");
    document.collection = (*service.snapshot()).clone();
    document.collection.rename("Friend").unwrap();
    let mut rig = open();
    rig.files.put("friend.json", document);
    choose(&mut rig, "Import collection…");
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["friend.json".into()]));
    frames(&mut rig.cx, 3);
    assert_eq!(open_name(&rig), "Friend");
    let said = notice(&rig).expect("the missing file is said");
    assert!(said.contains("Frame") && !said.contains("Logo"), "{said}");
    assert!(!said.contains("gone"), "{said}");
}

#[test]
fn a_menu_left_open_is_closed_by_a_switch_made_elsewhere() {
    let mut rig = open();
    rig.rail.update(&mut rig.cx, |rail, cx| {
        let opener = rail.focus.scenes.clone();
        rail.open_menu(
            MenuKind::Scene(MAIN_CAMERA),
            super::menus::MenuAnchor::Element,
            opener,
            cx,
        );
    });
    frames(&mut rig.cx, 2);
    assert_eq!(menu_kind(&rig), Some(MenuKind::Scene(MAIN_CAMERA)));
    // Another holder of the collections switches (the same ids exist in
    // "Game"): the rail drops the menu all the same.
    rig.collections.switch(&rig.game).unwrap();
    frames(&mut rig.cx, 3);
    assert_eq!(menu_kind(&rig), None);
    assert_eq!(
        rig.rail
            .read_with(&rig.cx, |rail, _| rail.collection.open.clone()),
        Some(rig.game.clone())
    );
}

/// Open the menu `kind` under its element and run the entry `label` by
/// pointer.
fn run_entry(rig: &mut Rig, kind: MenuKind, label: &str) {
    rig.rail.update(&mut rig.cx, |rail, cx| {
        let opener = rail.focus.rail.clone();
        rail.open_menu(kind, super::menus::MenuAnchor::Element, opener, cx);
    });
    frames(&mut rig.cx, 2);
    let lines = rig.rail.read_with(&rig.cx, |rail, _| rail.menu_lines(kind));
    let index = (0..)
        .map_while(|index| entry_at(&lines, index).map(|entry| (index, entry)))
        .find(|(_, entry)| entry.label == label && entry.disabled.is_none())
        .map_or_else(
            || panic!("{label} is offered: {lines:?}"),
            |(index, _)| index,
        );
    click(rig, &format!("scene-rail-menu-item-{index}"));
}

fn mouse(rig: &mut Rig, selector: &str, kind: &str) {
    let selector: &'static str = Box::leak(selector.to_owned().into_boxed_str());
    let at = rig
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    let button = gpui::MouseButton::Left;
    match kind {
        "down" => rig.cx.simulate_event(gpui::MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button,
            click_count: 1,
            first_mouse: false,
        }),
        "move" => rig.cx.simulate_event(gpui::MouseMoveEvent {
            position: at,
            modifiers: Modifiers::none(),
            pressed_button: Some(button),
        }),
        _ => rig.cx.simulate_event(gpui::MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button,
            click_count: 1,
        }),
    }
    frames(&mut rig.cx, 2);
}

fn order(rig: &Rig) -> Vec<SceneId> {
    rig.service
        .snapshot()
        .scenes()
        .iter()
        .map(|scene| scene.id)
        .collect()
}

#[test]
fn a_drag_begun_before_a_switch_does_not_land_in_the_new_collection() {
    let mut rig = open();
    let starting = order(&rig);
    let last = *starting.last().unwrap();
    let first = starting[0];

    // The drag works: the first scene dropped on the last moves there.
    mouse(&mut rig, &format!("scene-row-{}", first.get()), "down");
    mouse(&mut rig, &format!("scene-row-{}", last.get()), "move");
    mouse(&mut rig, &format!("scene-row-{}", last.get()), "move");
    mouse(&mut rig, &format!("scene-row-{}", last.get()), "up");
    assert_ne!(order(&rig), starting, "the drag moved the scene");

    // The same drag with a switch to "Game" (same ids) in its middle.
    let moved = order(&rig);
    let (from, to) = (moved[0], *moved.last().unwrap());
    mouse(&mut rig, &format!("scene-row-{}", from.get()), "down");
    mouse(&mut rig, &format!("scene-row-{}", to.get()), "move");
    rig.collections.switch(&rig.game).unwrap();
    frames(&mut rig.cx, 3);
    let game = order(&rig);
    mouse(&mut rig, &format!("scene-row-{}", to.get()), "move");
    mouse(&mut rig, &format!("scene-row-{}", to.get()), "up");
    assert_eq!(order(&rig), game, "the drop was dropped");
    assert_eq!(rig.service.undo_depth(), 0);
}

/// The display picker and the file dialogs name a source by its number,
/// which another collection has too.
#[test]
fn what_was_open_on_a_source_does_not_edit_another_collection() {
    use openrecord_domain::source::SourceKind;

    let image = |file: Option<&str>| SourceKind::Image {
        file: file.map(str::to_owned),
    };
    let display = SourceKind::Display {
        target: None,
        cursor: true,
    };
    let mut rig = open();
    let add = |rig: &Rig, kind: &SourceKind| {
        let added = rig.service.add_source(MAIN_CAMERA, kind.clone(), None);
        added.unwrap().0
    };

    let source = add(&rig, &display);
    frames(&mut rig.cx, 2);
    rig.rail
        .update(&mut rig.cx, |rail, cx| rail.open_picker(source, cx));
    frames(&mut rig.cx, 2);
    let picker = |rig: &Rig| rig.rail.read_with(&rig.cx, |rail, _| rail.picker.is_some());
    assert!(picker(&rig));
    rig.collections.switch(&rig.game).unwrap();
    assert_eq!(add(&rig, &display), source, "the same number");
    frames(&mut rig.cx, 3);
    assert!(!picker(&rig), "it was of the other collection");

    // A dialog open on an image, answered in the same collection, then
    // after a switch.
    for switched in [false, true] {
        let source = add(&rig, &image(None));
        frames(&mut rig.cx, 2);
        rig.rail
            .update(&mut rig.cx, |rail, cx| rail.choose_image(source, cx));
        rig.cx.run_until_parked();
        assert!(rig.cx.did_prompt_for_paths());
        if switched {
            rig.collections.switch(&rig.talk).unwrap();
            let same = (0..4).any(|_| add(&rig, &image(None)) == source);
            assert!(same, "the same number");
        }
        rig.cx
            .simulate_path_prompt_response(|_| Some(vec!["logo.png".into()]));
        frames(&mut rig.cx, 2);
        let expected = if switched { None } else { Some("logo.png") };
        let kind = rig.service.snapshot().source(source).unwrap().kind.clone();
        assert_eq!(kind, image(expected));
    }
}

/// The queue of an alert widget is its collection's (ADR-0350).
#[test]
fn a_test_alert_goes_to_the_widget_of_the_collection_shown() {
    use openrecord_domain::alert::AlertKindTag;
    use openrecord_domain::source::{AlertWidget, SourceKindTag};

    let mut rig = open();
    let alerts = rig
        .cx
        .update(|_, cx| Arc::clone(&cx.global::<UiServices>().alerts));
    let widget = |rig: &Rig| {
        let kind = SourceKindTag::AlertWidget.default_kind();
        let (source, _) = rig.service.add_source(MAIN_CAMERA, kind, None).unwrap();
        source
    };
    let former = widget(&rig);
    frames(&mut rig.cx, 2);
    let test = |rig: &mut Rig, source, kind| {
        rig.rail.update(&mut rig.cx, |rail, cx| {
            rail.test_alert(source, kind, cx);
        });
    };
    // Drawn, as the preview does: nothing is queued for nobody.
    let drawn = AlertWidget::default();
    let _before = alerts.watch((0, former), &drawn);
    // Two of a kind would wait as one.
    test(&mut rig, former, AlertKindTag::Follow);
    test(&mut rig, former, AlertKindTag::Raid);
    assert_eq!(alerts.backlog((0, former)), Some((2, 0)));

    rig.collections.switch(&rig.game).unwrap();
    assert_eq!(widget(&rig), former, "the same number");
    frames(&mut rig.cx, 2);
    let _after = alerts.watch((1, former), &drawn);
    test(&mut rig, former, AlertKindTag::Follow);
    assert_eq!(alerts.backlog((1, former)), Some((1, 0)));
}

#[test]
fn the_tree_draws_nested_scenes_and_groups_and_edits_them_from_menus() {
    let mut rig = open();
    // "Main camera": the Brand group (23) with its two members, the
    // nested Overlay (22) and the Camera (21), every row drawn.
    for row in [21, 22, 23, 24, 25] {
        assert!(
            rig.cx
                .debug_bounds(Box::leak(format!("source-row-{row}").into_boxed_str()))
                .is_some(),
            "row {row} is drawn"
        );
    }

    // Nest "Starting soon" from the Add menu.
    run_entry(
        &mut rig,
        MenuKind::AddSource(CanvasTarget::Both),
        "Starting soon",
    );
    let nested = rig
        .rail
        .read_with(&rig.cx, |rail, _| rail.selection.items().to_vec());
    assert_eq!(nested.len(), 1);
    let snapshot = rig.service.snapshot();
    let item = snapshot
        .item(MAIN_CAMERA, nested[0])
        .expect("the nested item");
    assert!(matches!(
        item.content,
        openrecord_domain::scene::ItemContent::Scene(scene) if scene == SceneId::from_raw(10)
    ));
    frames(&mut rig.cx, 2);
    assert!(rig
        .cx
        .debug_bounds(Box::leak(
            format!("source-row-{}", nested[0].get()).into_boxed_str()
        ))
        .is_some());

    // Group the Camera and the nested Overlay, then ungroup them.
    rig.rail.update(&mut rig.cx, |rail, cx| {
        rail.selection
            .select_only(ItemOn::pc(SceneItemId::from_raw(21)));
        rail.selection.toggle(ItemOn::pc(SceneItemId::from_raw(22)));
        cx.notify();
    });
    run_entry(
        &mut rig,
        MenuKind::Item(ItemOn::pc(SceneItemId::from_raw(21))),
        "Group 2 items",
    );
    let group = rig
        .rail
        .read_with(&rig.cx, |rail, _| rail.selection.items().to_vec())[0];
    let snapshot = rig.service.snapshot();
    let members: Vec<SceneItemId> = snapshot
        .item(MAIN_CAMERA, group)
        .and_then(|found| match &found.content {
            openrecord_domain::scene::ItemContent::Group(members) => {
                Some(members.iter().map(|member| member.id).collect())
            }
            _ => None,
        })
        .expect("a group");
    assert_eq!(members.len(), 2);
    assert!(members.contains(&SceneItemId::from_raw(21)));
    run_entry(&mut rig, MenuKind::Item(ItemOn::pc(group)), "Ungroup");
    assert!(rig.service.snapshot().item(MAIN_CAMERA, group).is_none());

    // The More menu's Undo entry takes the ungroup back, Redo again.
    run_entry(&mut rig, MenuKind::SceneMore, "Undo ungroup");
    assert!(rig.service.snapshot().item(MAIN_CAMERA, group).is_some());
    run_entry(&mut rig, MenuKind::SceneMore, "Redo ungroup");
    assert!(rig.service.snapshot().item(MAIN_CAMERA, group).is_none());
}
