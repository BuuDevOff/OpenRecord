//! Arranging items on the PC canvas from the keyboard and the pointer
//! (ADR-0029), in a headless window: the Production view at 1440 x 900
//! over in-memory services holding two colour sources, nothing on screen.
//!
//! The keys go through GPUI's dispatch from the focused stage, so the
//! bindings, the stage's actions, its gestures and the scene service's
//! undo history are all exercised. Nothing is painted: what the overlay
//! draws is checked through what the stage hands it.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::preferences::HotkeyOverrides;
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneItem, Transform, Vec2};
use openrecord_domain::source::{Source, SourceKind};
use openrecord_domain::studio::StudioCanvas;

use super::super::scenes::keys::{MENU_KEYS, REDO_KEYS, UNDO_KEYS};
use super::super::scenes::ScenesRail;
use super::super::ProductionView;
use super::PreviewStage;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
pub(super) const SCENE: SceneId = SceneId::from_raw(10);
/// A 400 x 200 colour at (100, 100).
pub(super) const FIRST: SceneItemId = SceneItemId::from_raw(11);
/// A 300 x 300 colour at (1000, 500).
pub(super) const SECOND: SceneItemId = SceneItemId::from_raw(12);

pub(super) struct Opened {
    pub(super) cx: VisualTestContext,
    pub(super) view: Entity<ProductionView>,
    pub(super) service: Arc<SceneService>,
}

impl Opened {
    pub(super) fn stage(&mut self) -> Entity<PreviewStage> {
        self.view.read_with(&self.cx, |view, _| view.stage.clone())
    }

    pub(super) fn rail(&mut self) -> Entity<ScenesRail> {
        self.view.read_with(&self.cx, |view, _| view.scenes.clone())
    }

    /// Select `items` in the rail, as presses on the canvas do.
    pub(super) fn select(&mut self, items: &[SceneItemId]) {
        let rail = self.rail();
        rail.update(&mut self.cx, |rail, cx| {
            rail.clear_from_canvas(StudioCanvas::Pc, cx);
            for item in items {
                rail.toggle_from_canvas(ItemOn::pc(*item), cx);
            }
        });
        frames(&mut self.cx, 2);
    }

    /// Give the stage the focus, as a press on the canvas does.
    pub(super) fn focus_stage(&mut self) {
        let stage = self.stage();
        self.cx.update(|window, cx| {
            let focus = stage.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        frames(&mut self.cx, 1);
    }

    pub(super) fn transform(&self, item: SceneItemId) -> Transform {
        self.service
            .snapshot()
            .item(SCENE, item)
            .expect("the item is in the scene")
            .transform
    }

    pub(super) fn position(&self, item: SceneItemId) -> (f32, f32) {
        let position = self.transform(item).position;
        (position.x, position.y)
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

/// Press `key` (a GPUI keystroke such as "shift-left") and hold it for
/// `repeats` auto-repeats, without releasing it.
pub(super) fn key_down(cx: &mut VisualTestContext, key: &'static str, repeats: u32) {
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    for held in 0..=repeats {
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: held > 0,
            prefer_character_input: false,
        });
    }
    cx.run_until_parked();
}

pub(super) fn key_up(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    cx.simulate_event(KeyUpEvent { keystroke });
    cx.run_until_parked();
}

/// Press and release `key`.
pub(super) fn tap(cx: &mut VisualTestContext, key: &'static str) {
    key_down(cx, key, 0);
    key_up(cx, key);
}

fn color(id: u64, width: u32, height: u32) -> Source {
    Source::new(
        SourceId::from_raw(id),
        "Color",
        SourceKind::Color {
            rgba: 0x2040_60ff,
            size: Size::new(width, height),
        },
    )
}

fn placed(item: SceneItemId, source: u64, x: f32, y: f32) -> SceneItem {
    let mut item = SceneItem::new(item, ItemContent::Source(SourceId::from_raw(source)));
    item.transform.position = Vec2::new(x, y);
    item
}

pub(super) fn document() -> SceneDocument {
    let mut scene = Scene::new(SCENE, "Scene");
    scene.items = vec![
        placed(FIRST, 1, 100.0, 100.0),
        placed(SECOND, 2, 1000.0, 500.0),
    ];
    SceneDocument {
        collection: SceneCollection::from_parts(
            "Arrange".to_owned(),
            vec![color(1, 400, 200), color(2, 300, 300)],
            vec![scene],
        )
        .expect("the collection is valid"),
        active: Some(SCENE),
        next_id: 100,
    }
}

/// Production at 1440 x 900 over in-memory services holding one scene
/// with two colours, the undo history empty.
pub(super) fn open() -> Opened {
    open_with(&HotkeyOverrides::new())
}

/// As [`open`], in an app started with the shortcuts of `saved`.
pub(super) fn open_with(saved: &HotkeyOverrides) -> Opened {
    open_over(document(), |services| {
        services
            .preferences
            .save_hotkey_overrides(saved)
            .expect("the shortcuts are saved");
    })
}

/// As [`open`], over the scenes of `document` and the services as
/// `prepare` leaves them.
pub(super) fn open_over(document: SceneDocument, prepare: impl FnOnce(&mut UiServices)) -> Opened {
    let mut app = TestAppContext::single();
    let repository = Arc::new(InMemorySceneRepository::with(document));
    let service = Arc::new(SceneService::new(repository).expect("the scenes load"));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    prepare(&mut services);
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
    frames(&mut cx, 3);
    Opened { cx, view, service }
}

#[test]
fn arrow_keys_move_the_selected_item_by_one_pixel_and_shift_by_ten() {
    let mut opened = open();
    opened.select(&[FIRST]);
    opened.focus_stage();

    tap(&mut opened.cx, "right");
    assert_eq!(opened.position(FIRST), (101.0, 100.0));
    tap(&mut opened.cx, "down");
    assert_eq!(opened.position(FIRST), (101.0, 101.0));
    tap(&mut opened.cx, "shift-left");
    assert_eq!(opened.position(FIRST), (91.0, 101.0));
    tap(&mut opened.cx, "shift-up");
    assert_eq!(opened.position(FIRST), (91.0, 91.0));
    // The other item stays.
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));
    // Four presses, four entries; undo walks them back.
    assert_eq!(opened.service.undo_depth(), 4);
    for _ in 0..4 {
        tap(&mut opened.cx, UNDO_KEYS[0]);
    }
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
}

#[test]
fn a_held_arrow_key_is_one_undo_entry() {
    let mut opened = open();
    opened.select(&[FIRST]);
    opened.focus_stage();

    key_down(&mut opened.cx, "right", 9);
    assert_eq!(opened.position(FIRST), (110.0, 100.0));
    key_up(&mut opened.cx, "right");
    key_down(&mut opened.cx, "shift-down", 2);
    key_up(&mut opened.cx, "shift-down");
    assert_eq!(opened.position(FIRST), (110.0, 130.0));
    assert_eq!(opened.service.undo_depth(), 2);

    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.position(FIRST), (110.0, 100.0));
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    tap(&mut opened.cx, REDO_KEYS[0]);
    assert_eq!(opened.position(FIRST), (110.0, 100.0));
}

#[test]
fn a_locked_item_stays_and_no_selection_moves_nothing() {
    let mut opened = open();
    opened
        .service
        .set_item_locked(SCENE, FIRST, true)
        .expect("the item locks");
    let depth = opened.service.undo_depth();
    opened.select(&[FIRST]);
    opened.focus_stage();
    tap(&mut opened.cx, "right");
    assert_eq!(opened.position(FIRST), (100.0, 100.0));

    // Selected with another, it stays while the other moves (ADR-0272).
    opened.select(&[SECOND, FIRST]);
    opened.focus_stage();
    tap(&mut opened.cx, "left");
    assert_eq!(opened.position(SECOND), (999.0, 500.0));
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.service.undo_depth(), depth + 1);

    opened.select(&[]);
    opened.focus_stage();
    tap(&mut opened.cx, "up");
    assert_eq!(opened.position(SECOND), (999.0, 500.0));
    assert_eq!(opened.service.undo_depth(), depth + 1);
}

#[test]
fn the_arrow_keys_leave_the_items_alone_when_the_stage_is_not_focused() {
    let mut opened = open();
    opened.select(&[FIRST]);
    tap(&mut opened.cx, "right");
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.service.undo_depth(), 0);
}

// ---------------------------------------------------------------------
// Menus and safe areas (ADR-0119)
// ---------------------------------------------------------------------

impl Opened {
    /// The window point of the canvas point `(x, y)`, as the overlay last
    /// drew the PC canvas.
    pub(super) fn on_screen(&mut self, x: f64, y: f64) -> gpui::Point<gpui::Pixels> {
        let stage = self.stage();
        let view = stage
            .read_with(&self.cx, |stage, _| {
                stage.surface(StudioCanvas::Pc).screen.get()
            })
            .expect("the overlay drew the PC canvas");
        view.screen(openrecord_domain::scene::PointF::new(x, y))
    }

    fn right_click(&mut self, x: f64, y: f64) {
        let at = self.on_screen(x, y);
        self.cx
            .simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
        self.cx
            .simulate_mouse_up(at, gpui::MouseButton::Right, gpui::Modifiers::none());
        frames(&mut self.cx, 2);
    }

    pub(super) fn menu_is_open(&mut self) -> bool {
        let rail = self.rail();
        rail.read_with(&self.cx, |rail, _| rail.menu_open())
    }

    fn safe_areas(&mut self) -> bool {
        let rail = self.rail();
        rail.read_with(&self.cx, |rail, _| rail.safe_areas())
    }

    fn selected(&mut self) -> Vec<SceneItemId> {
        let rail = self.rail();
        rail.read_with(&self.cx, |rail, _| {
            rail.selected_on(StudioCanvas::Pc).to_vec()
        })
    }
}

#[test]
fn a_right_click_on_an_item_selects_it_and_opens_its_menu() {
    let mut opened = open();
    opened.select(&[FIRST]);
    assert!(!opened.menu_is_open());
    // The middle of the second colour, 300 x 300 at (1000, 500).
    opened.right_click(1150.0, 650.0);
    assert!(opened.menu_is_open());
    assert_eq!(opened.selected(), vec![SECOND]);
    // Escape closes it and gives the focus back to the stage, whose
    // arrow keys move the item the menu was for.
    tap(&mut opened.cx, "escape");
    frames(&mut opened.cx, 2);
    assert!(!opened.menu_is_open());
    tap(&mut opened.cx, "right");
    assert_eq!(opened.position(SECOND), (1001.0, 500.0));
}

#[test]
fn a_right_click_on_a_selected_item_keeps_the_selection() {
    let mut opened = open();
    opened.select(&[FIRST, SECOND]);
    opened.right_click(300.0, 200.0);
    assert!(opened.menu_is_open());
    assert_eq!(opened.selected(), vec![FIRST, SECOND]);
}

#[test]
fn the_canvas_menu_shows_and_hides_the_safe_areas() {
    let mut opened = open();
    assert!(!opened.safe_areas());
    // Empty canvas, below both colours.
    opened.right_click(800.0, 1000.0);
    assert!(opened.menu_is_open());
    assert_eq!(opened.selected(), Vec::new());
    tap(&mut opened.cx, "down");
    tap(&mut opened.cx, "enter");
    frames(&mut opened.cx, 2);
    assert!(opened.safe_areas());
    assert!(!opened.menu_is_open());
    // The same entry now hides them.
    opened.right_click(800.0, 1000.0);
    tap(&mut opened.cx, "down");
    tap(&mut opened.cx, "enter");
    frames(&mut opened.cx, 2);
    assert!(!opened.safe_areas());
    // Showing them changes no scene.
    assert_eq!(opened.service.undo_depth(), 0);
}

#[test]
fn the_menu_keys_open_the_menu_of_the_selected_item_or_of_the_canvas() {
    let mut opened = open();
    opened.select(&[FIRST]);
    opened.focus_stage();
    tap(&mut opened.cx, MENU_KEYS[0]);
    frames(&mut opened.cx, 2);
    assert!(opened.menu_is_open());
    assert_eq!(opened.selected(), vec![FIRST]);
    tap(&mut opened.cx, "escape");
    frames(&mut opened.cx, 2);
    assert!(!opened.menu_is_open());

    opened.select(&[]);
    opened.focus_stage();
    tap(&mut opened.cx, MENU_KEYS[0]);
    frames(&mut opened.cx, 2);
    assert!(opened.menu_is_open());
    tap(&mut opened.cx, "down");
    tap(&mut opened.cx, "enter");
    frames(&mut opened.cx, 2);
    assert!(opened.safe_areas());
}

// ---------------------------------------------------------------------
// Turning by the knob and snapping to the safe areas, with the pointer
// ---------------------------------------------------------------------

impl Opened {
    /// Screen pixels per canvas pixel, as the overlay last drew the PC
    /// canvas.
    fn scale(&mut self) -> f64 {
        let origin = self.on_screen(0.0, 0.0);
        let far = self.on_screen(1000.0, 0.0);
        f64::from((far.x - origin.x).as_f32()) / 1000.0
    }

    pub(super) fn press_at(&mut self, x: f64, y: f64) {
        let at = self.on_screen(x, y);
        self.cx
            .simulate_mouse_down(at, gpui::MouseButton::Left, gpui::Modifiers::none());
        frames(&mut self.cx, 1);
    }

    pub(super) fn drag_to(&mut self, x: f64, y: f64, modifiers: gpui::Modifiers) {
        let at = self.on_screen(x, y);
        self.cx
            .simulate_mouse_move(at, Some(gpui::MouseButton::Left), modifiers);
        frames(&mut self.cx, 2);
    }

    pub(super) fn release_at(&mut self, x: f64, y: f64) {
        let at = self.on_screen(x, y);
        self.cx
            .simulate_mouse_up(at, gpui::MouseButton::Left, gpui::Modifiers::none());
        frames(&mut self.cx, 2);
    }

    /// The centre of `item`'s box on the canvas, from its transform: a
    /// colour's box is its size, turned about its top-left position.
    fn centre(&self, item: SceneItemId, half: (f64, f64)) -> (f64, f64) {
        let transform = self.transform(item);
        let (sin, cos) = f64::from(transform.rotation_deg).to_radians().sin_cos();
        (
            f64::from(transform.position.x) + cos * half.0 - sin * half.1,
            f64::from(transform.position.y) + sin * half.0 + cos * half.1,
        )
    }
}

/// Where the knob of FIRST is, unturned: above the middle of its top
/// edge, and the point a quarter turn clockwise from it about the
/// centre, (300, 200).
fn knob_and_quarter(opened: &mut Opened) -> ((f64, f64), (f64, f64)) {
    let offset = super::super::arrange::KNOB_OFFSET / opened.scale();
    let knob = (300.0, 100.0 - offset);
    let quarter = (300.0 + 100.0 + offset, 200.0);
    (knob, quarter)
}

#[test]
fn dragging_the_knob_turns_the_item_about_its_centre_as_one_entry() {
    let mut opened = open();
    opened.select(&[FIRST]);
    let ((kx, ky), (qx, qy)) = knob_and_quarter(&mut opened);
    opened.press_at(kx, ky);
    opened.drag_to(
        f64::midpoint(kx, qx) + 30.0,
        f64::midpoint(ky, qy) - 30.0,
        gpui::Modifiers::none(),
    );
    opened.drag_to(qx, qy, gpui::Modifiers::none());
    opened.release_at(qx, qy);
    let turned = opened.transform(FIRST).rotation_deg;
    // The pointer lands on whole screen pixels.
    assert!((turned - 90.0).abs() < 2.0, "turned {turned}");
    let (cx, cy) = opened.centre(FIRST, (200.0, 100.0));
    assert!((cx - 300.0).abs() < 0.01 && (cy - 200.0).abs() < 0.01);
    assert_eq!(opened.service.undo_depth(), 1);
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.transform(FIRST).rotation_deg, 0.0);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
}

#[test]
fn shift_turns_by_steps_and_escape_undoes_the_turn() {
    let mut opened = open();
    opened.select(&[FIRST]);
    let ((kx, ky), (qx, qy)) = knob_and_quarter(&mut opened);
    opened.press_at(kx, ky);
    opened.drag_to(qx, qy + 5.0, gpui::Modifiers::shift());
    assert_eq!(opened.transform(FIRST).rotation_deg, 90.0);
    let (cx, cy) = opened.centre(FIRST, (200.0, 100.0));
    assert!((cx - 300.0).abs() < 0.01 && (cy - 200.0).abs() < 0.01);
    tap(&mut opened.cx, "escape");
    frames(&mut opened.cx, 2);
    assert_eq!(opened.transform(FIRST).rotation_deg, 0.0);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.service.undo_depth(), 0);
    opened.release_at(qx, qy);
    assert_eq!(opened.service.undo_depth(), 0);
}

#[test]
fn a_drag_snaps_to_title_safe_only_while_the_safe_areas_are_shown() {
    let mut opened = open();
    opened.select(&[FIRST]);
    // FIRST's left edge from 100 to 98.5, by its middle: no line within
    // reach, so it lands where it is dragged.
    opened.press_at(300.0, 200.0);
    opened.drag_to(298.5, 200.0, gpui::Modifiers::none());
    opened.release_at(298.5, 200.0);
    let unsnapped = opened.position(FIRST).0;
    assert!(unsnapped < 100.0 && unsnapped > 96.0, "{unsnapped}");
    tap(&mut opened.cx, UNDO_KEYS[0]);

    // Shown, title safe's left edge, at 96, is within reach.
    opened.right_click(800.0, 1000.0);
    tap(&mut opened.cx, "down");
    tap(&mut opened.cx, "enter");
    frames(&mut opened.cx, 2);
    assert!(opened.safe_areas());
    opened.select(&[FIRST]);
    opened.press_at(300.0, 200.0);
    opened.drag_to(298.5, 200.0, gpui::Modifiers::none());
    opened.release_at(298.5, 200.0);
    assert_eq!(opened.position(FIRST), (96.0, 100.0));
}

/// Identifiers are per collection (ADR-0129): Talk reuses the scene and
/// item numbers of Arrange. A drag begun in Arrange makes no edit in Talk
/// after a switch, and its moves made before the switch stay in Arrange.
#[test]
fn a_drag_begun_before_a_collection_switch_does_not_land_in_the_new_collection() {
    use openrecord_application::in_memory::InMemorySceneLibrary;
    use openrecord_application::ports::scenes::SceneCollectionLibrary;
    use openrecord_application::services::scene::SceneCollections;

    let library = Arc::new(InMemorySceneLibrary::default());
    let arrange = library.create(&document()).expect("Arrange is added");
    let mut talk = document();
    talk.collection
        .rename("Talk")
        .expect("the collection is renamed");
    let talk = library.create(&talk).expect("Talk is added");
    let collections = SceneCollections::open(library)
        .expect("the library opens")
        .collections;
    assert_eq!(collections.open_key(), arrange);

    let mut app = TestAppContext::single();
    let service = Arc::clone(collections.service());
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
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
    frames(&mut cx, 3);
    let mut opened = Opened { cx, view, service };

    opened.select(&[FIRST]);
    opened.press_at(300.0, 200.0);
    opened.drag_to(340.0, 220.0, gpui::Modifiers::none());
    let moved = opened.position(FIRST);
    assert_ne!(moved, (100.0, 100.0));

    collections.switch(&talk).expect("Talk opens");
    frames(&mut opened.cx, 2);
    opened.drag_to(500.0, 400.0, gpui::Modifiers::none());
    opened.release_at(500.0, 400.0);
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.service.undo_depth(), 0);

    collections.switch(&arrange).expect("Arrange opens again");
    assert_eq!(opened.position(FIRST), moved);
}
