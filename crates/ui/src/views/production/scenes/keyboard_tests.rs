//! The scenes rail from the keyboard alone (TASK.md 11.10): Tab reaches
//! the scene list and the source tree; the arrow keys, Home and End move
//! through them; the rail's shortcuts rename, move, undo, open the
//! context menu and remove after the question; Left and Right fold and
//! open a group; the Add source menu adds a source and the item menu
//! hides and locks it, its entries reached with Down. After each step the
//! focus is checked to be where the keyboard can go on. No pointer event is sent and no focus set by the
//! test. Production runs in GPUI's test window (ADR-0040) at the smallest
//! tab and at 1440 x 900, over the sample scenes kept in memory, nothing
//! on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::menus::{entry_at, Command, MenuKind};
use super::model::{item_name, source_rows};
use super::{demo, keys, ScenesRail};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// More Tab presses than the tab has stops.
const MOST_STOPS: usize = 80;
/// The tab's room at the smallest window (960 x 600, `app.rs`) less the
/// title bar and the shell's padding, and a 1440 x 900 window.
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1440.0, 900.0)];

/// The sample scenes, in order, and "Main camera", the active one.
const STARTING_SOON: SceneId = SceneId::from_raw(10);
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);
const OVERLAY: SceneId = SceneId::from_raw(40);
/// The items of "Main camera": the Brand group, front-most, holding the
/// Lower third and the Logo, then the nested Overlay, then the Camera.
const BRAND: SceneItemId = SceneItemId::from_raw(23);
const LOWER_THIRD: SceneItemId = SceneItemId::from_raw(25);
const CAMERA: SceneItemId = SceneItemId::from_raw(21);

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
}

/// Production `width` x `height` over the sample scenes.
fn open(width: f32, height: f32) -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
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
    Opened { cx, rail, service }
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

/// Type `text` into the focused field, then draw.
fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    frames(cx, 1);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Which of the rail's controls has the focus, by name.
fn focus_on(rail: &Entity<ScenesRail>, cx: &mut VisualTestContext) -> &'static str {
    let now = focused(cx);
    rail.read_with(cx, |rail, cx| {
        let focus = &rail.focus;
        let field = rail
            .rename
            .as_ref()
            .map(|rename| gpui::Focusable::focus_handle(rename.input.read(cx), cx));
        let stops = [
            ("scenes", Some(&focus.scenes)),
            ("sources", Some(&focus.sources)),
            ("mobile sources", Some(&focus.mobile_sources)),
            ("add to PC", Some(&focus.add_to_pc)),
            ("add to Mobile", Some(&focus.add_to_mobile)),
            ("add scene", Some(&focus.add_scene)),
            ("more", Some(&focus.more)),
            ("add source", Some(&focus.add_source)),
            ("menu", Some(&focus.menu)),
            ("keep", Some(&focus.keep)),
            ("remove", Some(&focus.confirm)),
            ("name field", field.as_ref()),
        ];
        let found = stops
            .into_iter()
            .find(|(_, handle)| handle.is_some() && *handle == now.as_ref());
        found.map_or("elsewhere", |(name, _)| name)
    })
}

/// Press Tab until `pick` of the rail has the focus; fails if it never
/// does.
fn tab_to(
    rail: &Entity<ScenesRail>,
    cx: &mut VisualTestContext,
    pick: fn(&ScenesRail) -> FocusHandle,
    what: &str,
) {
    let target = rail.read_with(cx, |rail, _| pick(rail));
    for _ in 0..MOST_STOPS {
        if focused(cx).as_ref() == Some(&target) {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

fn scene_order(service: &SceneService) -> Vec<SceneId> {
    service
        .snapshot()
        .scenes()
        .iter()
        .map(|scene| scene.id)
        .collect()
}

fn scene_name(service: &SceneService, scene: SceneId) -> String {
    service
        .snapshot()
        .scene(scene)
        .map(|scene| scene.name.clone())
        .expect("the scene exists")
}

fn cursor(rail: &Entity<ScenesRail>, cx: &VisualTestContext) -> Option<SceneItemId> {
    rail.read_with(cx, |rail, _| rail.selection.cursor_on(StudioCanvas::Pc))
}

fn selected(rail: &Entity<ScenesRail>, cx: &VisualTestContext) -> Vec<SceneItemId> {
    rail.read_with(cx, |rail, _| rail.selection.items().to_vec())
}

/// The source tree's rows of the active scene, as drawn.
fn tree(rail: &Entity<ScenesRail>, cx: &VisualTestContext) -> Vec<SceneItemId> {
    rail.read_with(cx, |rail, _| {
        let scene = rail.scene_on(StudioCanvas::Pc).expect("a scene is active");
        source_rows(
            &rail.snapshot,
            scene,
            StudioCanvas::Pc,
            &rail.collapsed,
            &rail.selection,
        )
        .iter()
        .map(|row| row.item)
        .collect()
    })
}

fn menu_open(rail: &Entity<ScenesRail>, cx: &VisualTestContext) -> bool {
    rail.read_with(cx, |rail, _| rail.menu.is_some())
}

fn asking(rail: &Entity<ScenesRail>, cx: &VisualTestContext) -> bool {
    rail.read_with(cx, |rail, _| rail.removal.is_some())
}

/// Tab reaches the scene list; Up, End, Home and Down pick scenes, and
/// the focus stays on the list.
fn walk_the_scenes(o: &mut Opened, case: &str) {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    tab_to(rail, cx, |rail| rail.focus.scenes.clone(), "the scenes");
    press(cx, "up");
    assert_eq!(service.active(), Some(STARTING_SOON), "{case}: Up");
    press(cx, "end");
    assert_eq!(service.active(), Some(OVERLAY), "{case}: End");
    press(cx, "down");
    assert_eq!(service.active(), Some(OVERLAY), "{case}: Down at the end");
    press(cx, "home");
    assert_eq!(service.active(), Some(STARTING_SOON), "{case}: Home");
    press(cx, "down");
    assert_eq!(service.active(), Some(MAIN_CAMERA), "{case}: Down");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}");
}

/// Rename: the name is selected, typing replaces it, Enter keeps it and
/// gives the focus back to the list; Escape drops what was typed.
fn rename_the_scene(o: &mut Opened, case: &str) {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    press(cx, keys::RENAME_KEYS[0]);
    assert_eq!(focus_on(rail, cx), "name field", "{case}: rename");
    type_text(cx, "Gameplay");
    press(cx, "enter");
    assert_eq!(scene_name(service, MAIN_CAMERA), "Gameplay", "{case}");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}: after Enter");
    press(cx, keys::RENAME_KEYS[0]);
    type_text(cx, "Not kept");
    press(cx, "escape");
    assert_eq!(scene_name(service, MAIN_CAMERA), "Gameplay", "{case}");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}: after Escape");
}

/// Alt+Down moves the scene down a row; Undo and Redo replay it; Alt+Up
/// brings it back.
fn move_the_scene(o: &mut Opened, scenes: &[SceneId], case: &str) {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    press(cx, keys::MOVE_DOWN_KEYS[0]);
    assert_eq!(
        scene_order(service),
        [scenes[0], scenes[2], scenes[1], scenes[3]],
        "{case}: Alt+Down"
    );
    press(cx, keys::UNDO_KEYS[0]);
    assert_eq!(scene_order(service), scenes, "{case}: Undo");
    press(cx, keys::REDO_KEYS[0]);
    assert_eq!(scene_order(service)[2], MAIN_CAMERA, "{case}: Redo");
    press(cx, keys::MOVE_UP_KEYS[0]);
    assert_eq!(scene_order(service), scenes, "{case}: Alt+Up");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}");
}

/// The context menu: Shift+F10 opens it on Rename, Escape closes it and
/// the focus comes back; Down then Enter duplicates, which has no key of
/// its own on Windows. Returns the copy, which is active.
fn duplicate_from_the_menu(o: &mut Opened, scenes: &[SceneId], case: &str) -> SceneId {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    press(cx, keys::MENU_KEYS[0]);
    assert!(menu_open(rail, cx), "{case}: Shift+F10");
    assert_eq!(focus_on(rail, cx), "menu", "{case}");
    press(cx, "escape");
    assert!(!menu_open(rail, cx), "{case}: Escape");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}");
    press(cx, keys::MENU_KEYS[0]);
    press(cx, "down");
    press(cx, "enter");
    assert!(!menu_open(rail, cx), "{case}");
    let copy = service.active().expect("the copy is active");
    assert_ne!(copy, MAIN_CAMERA, "{case}");
    assert_eq!(scene_order(service).len(), scenes.len() + 1, "{case}");
    assert!(scene_name(service, copy).starts_with("Gameplay"), "{case}");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}: after the menu");
    copy
}

/// Remove asks first, with the focus on Keep; Escape keeps. Asked again,
/// Tab to Remove and Enter: `copy` goes; Undo restores it, Redo removes
/// it again.
fn remove_the_scene(o: &mut Opened, copy: SceneId, scenes: &[SceneId], case: &str) {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    press(cx, keys::REMOVE_KEYS[0]);
    assert!(asking(rail, cx), "{case}: Delete asks");
    assert_eq!(focus_on(rail, cx), "keep", "{case}");
    press(cx, "escape");
    assert!(!asking(rail, cx), "{case}");
    assert_eq!(scene_order(service).len(), scenes.len() + 1, "{case}");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}: kept");
    press(cx, keys::REMOVE_KEYS[0]);
    press(cx, "tab");
    assert_eq!(focus_on(rail, cx), "remove", "{case}");
    press(cx, "enter");
    assert!(!asking(rail, cx), "{case}");
    assert!(!scene_order(service).contains(&copy), "{case}: removed");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}: after removal");
    press(cx, keys::UNDO_KEYS[0]);
    assert!(scene_order(service).contains(&copy), "{case}: Undo");
    press(cx, keys::REDO_KEYS[0]);
    assert_eq!(scene_order(service).len(), scenes.len(), "{case}: Redo");
}

/// Add scene: Tab to its button, Enter adds a scene and opens its name;
/// Enter keeps the name typed, and the list has the focus.
fn add_a_scene(o: &mut Opened, scenes: &[SceneId], case: &str) {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    tab_to(rail, cx, |rail| rail.focus.add_scene.clone(), "Add scene");
    press(cx, "enter");
    assert_eq!(scene_order(service).len(), scenes.len() + 1, "{case}");
    assert_eq!(focus_on(rail, cx), "name field", "{case}: add");
    type_text(cx, "Break");
    press(cx, "enter");
    let added = service.active().expect("the new scene is active");
    assert_eq!(scene_name(service, added), "Break", "{case}");
    assert_eq!(focus_on(rail, cx), "scenes", "{case}: after adding");
}

#[test]
fn the_scene_list_is_walked_renamed_moved_and_edited_from_the_keyboard_alone() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let mut opened = open(width, height);
        let scenes = scene_order(&opened.service);
        assert_eq!(opened.service.active(), Some(MAIN_CAMERA), "{case}");
        walk_the_scenes(&mut opened, &case);
        rename_the_scene(&mut opened, &case);
        move_the_scene(&mut opened, &scenes, &case);
        let copy = duplicate_from_the_menu(&mut opened, &scenes, &case);
        remove_the_scene(&mut opened, copy, &scenes, &case);
        add_a_scene(&mut opened, &scenes, &case);
    }
}

/// Tab reaches the tree; Down starts at the first row, End and Home
/// jump, Up and Down step.
fn walk_the_tree(o: &mut Opened, rows: &[SceneItemId], case: &str) {
    let (rail, cx) = (&o.rail, &mut o.cx);
    tab_to(rail, cx, |rail| rail.focus.sources.clone(), "the sources");
    assert_eq!(cursor(rail, cx), None, "{case}");
    press(cx, "down");
    assert_eq!(selected(rail, cx), [BRAND], "{case}: Down");
    press(cx, "end");
    assert_eq!(selected(rail, cx), [CAMERA], "{case}: End");
    press(cx, "up");
    assert_eq!(cursor(rail, cx), Some(rows[3]), "{case}: Up");
    press(cx, "home");
    assert_eq!(selected(rail, cx), [BRAND], "{case}: Home");
}

/// Left folds the group, Right opens it, Right again goes to its first
/// member and Left from a member back to the group; Shift+Down widens the
/// selection and Down alone narrows it again.
fn fold_and_select(o: &mut Opened, rows: &[SceneItemId], case: &str) {
    let (rail, cx) = (&o.rail, &mut o.cx);
    press(cx, "left");
    assert_eq!(tree(rail, cx).len(), 3, "{case}: Left folds");
    press(cx, "down");
    assert_eq!(cursor(rail, cx), Some(rows[3]), "{case}: past the fold");
    press(cx, "up");
    press(cx, "right");
    assert_eq!(tree(rail, cx), rows, "{case}: Right opens");
    press(cx, "right");
    assert_eq!(selected(rail, cx), [LOWER_THIRD], "{case}: into it");
    press(cx, "left");
    assert_eq!(selected(rail, cx), [BRAND], "{case}: back out");
    press(cx, "shift-down");
    assert_eq!(selected(rail, cx).len(), 2, "{case}: Shift+Down");
    press(cx, "down");
    assert_eq!(selected(rail, cx).len(), 1, "{case}");
    assert_eq!(focus_on(rail, cx), "sources", "{case}");
}

/// Rename the camera: the name typed is kept, the focus comes back; its
/// menu opens with Shift+F10 and closes with Escape.
fn rename_the_camera(o: &mut Opened, case: &str) {
    let (rail, cx) = (&o.rail, &mut o.cx);
    press(cx, "end");
    press(cx, keys::RENAME_KEYS[0]);
    assert_eq!(focus_on(rail, cx), "name field", "{case}: rename");
    type_text(cx, "Face cam");
    press(cx, "enter");
    let named = rail.read_with(cx, |rail, _| {
        let item = rail.snapshot.item(MAIN_CAMERA, CAMERA).expect("the camera");
        item_name(&rail.snapshot, item)
    });
    assert_eq!(named, "Face cam", "{case}");
    assert_eq!(focus_on(rail, cx), "sources", "{case}: after Enter");
    press(cx, keys::MENU_KEYS[0]);
    assert!(menu_open(rail, cx), "{case}: Shift+F10");
    assert_eq!(focus_on(rail, cx), "menu", "{case}");
    press(cx, "escape");
    assert!(!menu_open(rail, cx), "{case}");
    assert_eq!(focus_on(rail, cx), "sources", "{case}: menu closed");
}

/// Remove asks, Escape keeps; asked again, Remove takes the camera away
/// and Undo brings it back.
fn remove_the_camera(o: &mut Opened, rows: &[SceneItemId], case: &str) {
    let (rail, service, cx) = (&o.rail, &o.service, &mut o.cx);
    press(cx, keys::REMOVE_KEYS[0]);
    assert!(asking(rail, cx), "{case}: Delete asks");
    assert_eq!(focus_on(rail, cx), "keep", "{case}");
    press(cx, "escape");
    assert_eq!(tree(rail, cx), rows, "{case}: kept");
    assert_eq!(focus_on(rail, cx), "sources", "{case}");
    press(cx, keys::REMOVE_KEYS[0]);
    press(cx, "tab");
    press(cx, "enter");
    assert!(!tree(rail, cx).contains(&CAMERA), "{case}: removed");
    assert_eq!(focus_on(rail, cx), "sources", "{case}: after removal");
    press(cx, keys::UNDO_KEYS[0]);
    assert_eq!(tree(rail, cx), rows, "{case}: Undo");
    assert_eq!(service.active(), Some(MAIN_CAMERA), "{case}");
}

#[test]
fn the_source_tree_is_walked_folded_renamed_and_edited_from_the_keyboard_alone() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let mut opened = open(width, height);
        let rows = tree(&opened.rail, &opened.cx);
        assert_eq!(rows.len(), 5, "{case}: {rows:?}");
        assert_eq!(rows[0], BRAND, "{case}: the group is front-most");
        walk_the_tree(&mut opened, &rows, &case);
        fold_and_select(&mut opened, &rows, &case);
        rename_the_camera(&mut opened, &case);
        remove_the_camera(&mut opened, &rows, &case);
    }
}

/// The command of the menu entry the keyboard is on, if a menu is open.
fn highlighted(rail: &Entity<ScenesRail>, cx: &VisualTestContext) -> Option<Command> {
    rail.read_with(cx, |rail, _| {
        let open = rail.menu.as_ref()?;
        let lines = rail.menu_lines(open.kind);
        entry_at(&lines, open.highlighted?).map(|entry| entry.command)
    })
}

/// Press Down in the open menu until `wanted` is highlighted, then Enter.
fn run_from_menu(
    rail: &Entity<ScenesRail>,
    cx: &mut VisualTestContext,
    wanted: impl Fn(Command) -> bool,
    what: &str,
) {
    for _ in 0..40 {
        if highlighted(rail, cx).is_some_and(&wanted) {
            press(cx, "enter");
            assert!(!menu_open(rail, cx), "Enter on {what} closes the menu");
            return;
        }
        press(cx, "down");
    }
    panic!("Down never reached {what}");
}

/// Whether `item` of "Main camera" is shown, and whether it is locked.
fn shown_and_locked(service: &SceneService, item: SceneItemId) -> (bool, bool) {
    let snapshot = service.snapshot();
    let found = snapshot.item(MAIN_CAMERA, item).expect("the item");
    (found.visible, found.locked)
}

#[test]
fn a_source_is_added_hidden_locked_and_moved_from_the_keyboard_alone() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let Opened {
            mut cx,
            rail,
            service,
        } = open(width, height);
        let cx = &mut cx;
        let rows = tree(&rail, cx);

        // Add source: Tab to the button, Enter opens its menu, Down to
        // Color and Enter adds one in front, selected, with the focus on
        // the tree.
        tab_to(
            &rail,
            cx,
            |rail| rail.focus.add_source.clone(),
            "Add source",
        );
        press(cx, "enter");
        assert!(menu_open(&rail, cx), "{case}: Enter opens Add source");
        assert_eq!(focus_on(&rail, cx), "menu", "{case}");
        run_from_menu(
            &rail,
            cx,
            |command| command == Command::AddSource(CanvasTarget::Both, SourceKindTag::Color),
            "Color",
        );
        let now = tree(&rail, cx);
        assert_eq!(now.len(), rows.len() + 1, "{case}: a source added");
        let added = now[0];
        assert!(!rows.contains(&added), "{case}: the new item is in front");
        assert_eq!(selected(&rail, cx), [added], "{case}");
        assert_eq!(focus_on(&rail, cx), "sources", "{case}: after adding");

        // Its menu hides it, then locks it.
        assert_eq!(shown_and_locked(&service, added), (true, false), "{case}");
        press(cx, keys::MENU_KEYS[0]);
        run_from_menu(
            &rail,
            cx,
            |command| matches!(command, Command::SetVisible(_, false)),
            "Hide",
        );
        assert_eq!(shown_and_locked(&service, added), (false, false), "{case}");
        assert_eq!(focus_on(&rail, cx), "sources", "{case}: after Hide");
        press(cx, keys::MENU_KEYS[0]);
        run_from_menu(
            &rail,
            cx,
            |command| matches!(command, Command::SetLocked(_, true)),
            "Lock",
        );
        assert_eq!(shown_and_locked(&service, added), (false, true), "{case}");
        assert_eq!(focus_on(&rail, cx), "sources", "{case}: after Lock");

        // Alt+Down moves it back one place, Alt+Up to the front again.
        press(cx, keys::MOVE_DOWN_KEYS[0]);
        assert_ne!(tree(&rail, cx)[0], added, "{case}: Alt+Down");
        press(cx, keys::MOVE_UP_KEYS[0]);
        assert_eq!(tree(&rail, cx)[0], added, "{case}: Alt+Up");
        assert_eq!(selected(&rail, cx), [added], "{case}");
        assert_eq!(focus_on(&rail, cx), "sources", "{case}");
    }
}

/// The list of the Mobile canvas and the Add button of each list, reached
/// with Tab alone.
#[test]
fn the_list_and_the_button_of_each_canvas_are_reached_with_the_keyboard() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let Opened {
            mut cx,
            rail,
            service,
        } = open(width, height);
        let cx = &mut cx;
        let menu = |rail: &Entity<ScenesRail>, cx: &VisualTestContext| {
            rail.read_with(cx, |rail, _| rail.menu.as_ref().map(|open| open.kind))
        };
        let pc = tree(&rail, cx);

        tab_to(&rail, cx, |rail| rail.focus.add_to_pc.clone(), "Add on PC");
        press(cx, "enter");
        let one = |canvas| Some(MenuKind::AddSource(CanvasTarget::One(canvas)));
        assert_eq!(menu(&rail, cx), one(StudioCanvas::Pc), "{case}");
        press(cx, "escape");
        assert_eq!(focus_on(&rail, cx), "add to PC", "{case}");

        tab_to(
            &rail,
            cx,
            |rail| rail.focus.add_to_mobile.clone(),
            "Add on Mobile",
        );
        press(cx, "enter");
        assert_eq!(menu(&rail, cx), one(StudioCanvas::Mobile), "{case}");
        run_from_menu(
            &rail,
            cx,
            |command| {
                command
                    == Command::AddSource(
                        CanvasTarget::One(StudioCanvas::Mobile),
                        SourceKindTag::Color,
                    )
            },
            "Color",
        );
        assert_eq!(
            focus_on(&rail, cx),
            "mobile sources",
            "{case}: after adding"
        );
        assert_eq!(tree(&rail, cx), pc, "{case}: the PC list is as it was");
        let added = rail.read_with(cx, |rail, _| {
            rail.selected_on(StudioCanvas::Mobile).to_vec()
        });
        let [added] = added[..] else {
            panic!("{case}: one item is selected: {added:?}");
        };

        press(cx, keys::MENU_KEYS[0]);
        let on = ItemOn::new(StudioCanvas::Mobile, added);
        assert_eq!(menu(&rail, cx), Some(MenuKind::Item(on)), "{case}");
        press(cx, "escape");
        assert_eq!(focus_on(&rail, cx), "mobile sources", "{case}");
        press(cx, "tab");
        tab_to(
            &rail,
            cx,
            |rail| rail.focus.mobile_sources.clone(),
            "the Mobile list",
        );
        assert!(service.snapshot().scene(MAIN_CAMERA).is_some());
    }
}
