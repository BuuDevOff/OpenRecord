//! The menu of a canvas of the stage while the scenes are away from the main
//! window, or folded in it: it opens over the canvas, and what it asks
//! for goes on in the rail, wherever that is.

use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneItem};
use openrecord_domain::source::{Source, SourceKind};

use super::*;

const SCENE: SceneId = SceneId::from_raw(10);
const ITEM: SceneItemId = SceneItemId::from_raw(11);
/// The source the item shows.
pub(super) const SOURCE: SourceId = SourceId::from_raw(1);

/// The tab over one scene, whose one colour covers the canvas.
pub(super) fn open_scene() -> (Rig, Arc<SceneService>) {
    open_scene_of(SourceKind::Color {
        rgba: 0x2040_60ff,
        size: Size::new(1920, 1080),
    })
}

/// The tab over one scene with one source of `kind`.
pub(super) fn open_scene_of(kind: SourceKind) -> (Rig, Arc<SceneService>) {
    let mut scene = Scene::new(SCENE, "Scene");
    scene.items = vec![SceneItem::new(ITEM, ItemContent::Source(SOURCE))];
    let sources = vec![Source::new(SOURCE, "Source", kind)];
    let document = SceneDocument {
        collection: SceneCollection::from_parts("Menus".to_owned(), sources, vec![scene])
            .expect("the collection is valid"),
        active: Some(SCENE),
        next_id: 100,
    };
    let repository = Arc::new(InMemorySceneRepository::with(document));
    let service = Arc::new(SceneService::new(repository).expect("the scenes load"));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    (open_with(services), service)
}

/// Right click in the middle of the PC canvas, on the colour.
fn open_menu(rig: &mut Rig) {
    open_menu_on(rig, "stage-canvas-pc");
}

/// Right click in the middle of the canvas named `canvas`.
fn open_menu_on(rig: &mut Rig, canvas: &'static str) {
    let at = rig
        .cx
        .debug_bounds(canvas)
        .expect("the canvas is drawn")
        .center();
    rig.cx
        .simulate_mouse_down(at, gpui::MouseButton::Right, Modifiers::none());
    rig.cx
        .simulate_mouse_up(at, gpui::MouseButton::Right, Modifiers::none());
    frames(&mut rig.cx, 3);
}

/// Press `key` in the main window.
fn tap(rig: &mut Rig, key: &'static str) {
    press(&mut rig.cx, key);
    frames(&mut rig.cx, 3);
}

/// The first entry of a menu of the scenes.
const FIRST: &str = "scene-rail-menu-item-0";
/// "Rename" in the menu of a colour, after the six colours it offers.
const RENAME: &str = "scene-rail-menu-item-6";

#[test]
fn the_canvas_opens_its_menu_over_itself_while_the_scenes_are_away() {
    let (mut rig, _service) = open_scene();
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    rig.cx.update(|window, _| window.activate_window());
    open_menu(&mut rig);
    assert!(
        rig.cx.debug_bounds(FIRST).is_some(),
        "over the canvas that was pressed"
    );
    frames(&mut scenes, 2);
    assert!(
        scenes.debug_bounds(FIRST).is_none(),
        "not in the scenes' window"
    );
    // It has the keyboard: Escape closes it, and only it.
    rig.drawer(PanelKind::Performance);
    open_menu(&mut rig);
    tap(&mut rig, "escape");
    assert!(rig.cx.debug_bounds(FIRST).is_none());
    assert!(rig.cx.debug_bounds("performance-drawer").is_some());
}

#[test]
fn renaming_from_the_canvas_goes_on_in_the_scenes_window() {
    let (mut rig, service) = open_scene();
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    rig.cx.update(|window, _| window.activate_window());
    open_menu(&mut rig);
    click(&mut rig.cx, RENAME);
    frames(&mut scenes, 3);
    assert!(scenes.update(|window, _| window.is_window_active()));
    scenes.simulate_input("Backdrop");
    press(&mut scenes, "enter");
    frames(&mut scenes, 2);
    let named = service.snapshot().item(SCENE, ITEM).expect("kept").clone();
    assert_eq!(named.name.as_deref(), Some("Backdrop"));
}

#[test]
fn renaming_from_the_canvas_unfolds_the_scenes_rail() {
    let (mut rig, service) = open_scene();
    click(&mut rig.cx, "layout-left-rail");
    assert!(rig.cx.debug_bounds("scenes-panel").is_none(), "folded");
    open_menu(&mut rig);
    click(&mut rig.cx, RENAME);
    assert!(rig.cx.debug_bounds("scenes-panel").is_some(), "unfolded");
    rig.cx.simulate_input("Backdrop");
    tap(&mut rig, "enter");
    let named = service.snapshot().item(SCENE, ITEM).expect("kept").clone();
    assert_eq!(named.name.as_deref(), Some("Backdrop"));
}

#[test]
fn the_mobile_canvas_opens_its_menu_and_asks_while_the_scenes_are_away() {
    use crate::views::production::scenes::keys::REMOVE_KEYS;
    use openrecord_domain::studio::StudioCanvas;

    let (mut rig, service) = open_scene();
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    rig.cx.update(|window, _| window.activate_window());
    open_menu_on(&mut rig, "stage-canvas-mobile");
    assert!(rig.cx.debug_bounds(FIRST).is_some(), "over the canvas");
    tap(&mut rig, "escape");
    tap(&mut rig, REMOVE_KEYS[0]);
    frames(&mut scenes, 3);
    assert!(scenes.update(|window, _| window.is_window_active()));
    press(&mut scenes, "tab");
    press(&mut scenes, "enter");
    frames(&mut scenes, 2);
    let snapshot = service.snapshot();
    let scene = snapshot.scene(SCENE).expect("kept");
    assert_eq!(scene.items_on(StudioCanvas::Mobile).len(), 0);
    assert_eq!(scene.items_on(StudioCanvas::Pc).len(), 1);
}
