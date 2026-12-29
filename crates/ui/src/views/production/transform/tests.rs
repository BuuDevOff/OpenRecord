//! The transform editor in a headless window (ADR-0272): the Production
//! view at 1440 x 900 over in-memory services holding two colour
//! sources, nothing on screen. Ctrl+E, typing, the arrow keys, Tab,
//! Escape and the undo keys go through GPUI's dispatch; presses through
//! the drawn buttons. The checks read the scene from the service.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{
    BoundsFit, ItemContent, Scene, SceneCollection, SceneItem, Transform, Vec2,
};
use openrecord_domain::source::{Source, SourceKind};

mod mobile_tests;
mod scale_tests;

use super::model::Field;
use super::{EditTransform, TransformEditor, EDIT_KEYS};
use crate::locale::{self, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::scenes::keys::{REDO_KEYS, UNDO_KEYS};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
const SCENE: SceneId = SceneId::from_raw(10);
/// A 400 x 200 colour at (100, 100).
const FIRST: SceneItemId = SceneItemId::from_raw(11);
/// A 300 x 300 colour at (1000, 500).
const SECOND: SceneItemId = SceneItemId::from_raw(12);

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    service: Arc<SceneService>,
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press `key` and hold it for `repeats` auto-repeats, then release it.
fn hold(rig: &mut Rig, key: &'static str, repeats: u32) {
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    for held in 0..=repeats {
        rig.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: held > 0,
            prefer_character_input: false,
        });
        rig.cx.run_until_parked();
    }
    rig.cx.simulate_event(KeyUpEvent { keystroke });
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 1);
}

fn tap(rig: &mut Rig, key: &'static str) {
    hold(rig, key, 0);
}

/// Replace the text of the focused field with `text`.
fn retype(rig: &mut Rig, text: &str) {
    tap(rig, select_all());
    rig.cx.simulate_input(text);
    frames(&mut rig.cx, 1);
}

#[cfg(target_os = "macos")]
fn select_all() -> &'static str {
    "cmd-a"
}

#[cfg(not(target_os = "macos"))]
fn select_all() -> &'static str {
    "ctrl-a"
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

fn document() -> SceneDocument {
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

/// Production over in-memory services holding one scene with two
/// colours, the undo history empty.
fn open() -> Rig {
    open_sized(900.0)
}

/// [`open`] in a window `height` high.
fn open_sized(height: f32) -> Rig {
    let mut app = TestAppContext::single();
    let repository = Arc::new(InMemorySceneRepository::with(document()));
    let service = Arc::new(SceneService::new(repository).expect("the scenes load"));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(height)), |_, cx| {
        ProductionView::new(cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 3);
    Rig { cx, view, service }
}

impl Rig {
    fn editor(&mut self) -> Entity<TransformEditor> {
        self.view
            .read_with(&self.cx, |view, _| view.transform.clone())
    }

    /// Select `items` in the rail, as presses on the canvas do, and give
    /// Production the focus.
    fn select(&mut self, items: &[SceneItemId]) {
        let rail = self.view.read_with(&self.cx, |view, _| view.scenes.clone());
        rail.update(&mut self.cx, |rail, cx| {
            rail.clear_from_canvas(openrecord_domain::studio::StudioCanvas::Pc, cx);
            for item in items {
                rail.toggle_from_canvas(ItemOn::pc(*item), cx);
            }
        });
        let focus = self.view.read_with(&self.cx, |view, _| view.focus.clone());
        self.cx.update(|window, cx| window.focus(&focus, cx));
        frames(&mut self.cx, 2);
    }

    /// Open the editor with its keys.
    fn open_editor(&mut self) {
        tap(self, EDIT_KEYS[0]);
        frames(&mut self.cx, 2);
        assert!(self.is_open(), "the edit key opens the editor");
    }

    fn is_open(&mut self) -> bool {
        let editor = self.editor();
        editor.read_with(&self.cx, |editor, _| editor.is_open())
    }

    fn transform(&self, item: SceneItemId) -> Transform {
        self.service
            .snapshot()
            .item(SCENE, item)
            .expect("the item is in the scene")
            .transform
    }

    fn position(&self, item: SceneItemId) -> (f32, f32) {
        let position = self.transform(item).position;
        (position.x, position.y)
    }

    /// The text of `field`.
    fn text(&mut self, field: Field) -> String {
        let editor = self.editor();
        editor.read_with(&self.cx, |editor, cx| {
            editor.inputs[&field].read(cx).text().to_owned()
        })
    }

    /// The field that has the focus.
    fn focused(&mut self) -> Option<Field> {
        let editor = self.editor();
        self.cx.update(|window, cx| {
            let editor = editor.read(cx);
            Field::ALL.into_iter().find(|field| {
                gpui::Focusable::focus_handle(editor.inputs[field].read(cx), cx).is_focused(window)
            })
        })
    }

    fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
        frames(&mut self.cx, 2);
    }

    /// Whether the editor's Close button has the focus.
    fn close_focused(&mut self) -> bool {
        let editor = self.editor();
        self.cx.update(|window, cx| {
            editor
                .read(cx)
                .stops
                .get(&super::Stop::Close)
                .is_some_and(|focus| focus.is_focused(window))
        })
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }
}

#[test]
fn production_opens_with_the_editor_closed_and_its_fields_unmade() {
    let mut rig = open();
    let editor = rig.editor();
    let (open, fields) =
        editor.read_with(&rig.cx, |editor, _| (editor.is_open(), editor.inputs.len()));
    assert!(!open);
    assert_eq!(fields, 0, "nothing is made before the editor opens");
    assert!(!rig.drawn("transform"));
}

#[test]
fn typed_values_move_and_size_the_item_one_undo_step_each() {
    let mut rig = open();
    rig.select(&[FIRST]);
    rig.open_editor();
    assert!(rig.drawn("transform"));
    assert_eq!(rig.focused(), Some(Field::X));
    assert_eq!(rig.text(Field::X), "100");
    assert_eq!(rig.text(Field::Width), "400");

    retype(&mut rig, "250");
    tap(&mut rig, "enter");
    assert_eq!(rig.position(FIRST), (250.0, 100.0));
    tap(&mut rig, "tab");
    assert_eq!(rig.focused(), Some(Field::Y));
    retype(&mut rig, "40.5 px");
    tap(&mut rig, "enter");
    assert_eq!(rig.position(FIRST), (250.0, 40.5));
    assert_eq!(rig.text(Field::Y), "40.5");
    tap(&mut rig, "tab");
    assert_eq!(rig.focused(), Some(Field::Width));
    retype(&mut rig, "800");
    tap(&mut rig, "enter");
    assert_eq!(rig.transform(FIRST).scale, Vec2::new(2.0, 1.0));
    assert_eq!(rig.text(Field::Width), "800");
    assert_eq!(rig.service.undo_depth(), 3);
    assert_eq!(
        rig.position(SECOND),
        (1000.0, 500.0),
        "the other item stays"
    );

    // The undo keys work from inside a field, one step at a time.
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(rig.transform(FIRST).scale, Vec2::new(1.0, 1.0));
    assert_eq!(rig.text(Field::Width), "400");
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(rig.position(FIRST), (250.0, 100.0));
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
    tap(&mut rig, REDO_KEYS[0]);
    assert_eq!(rig.position(FIRST), (250.0, 100.0));
}

#[test]
fn a_held_arrow_key_steps_a_field_as_one_undo_step() {
    let mut rig = open();
    rig.select(&[FIRST]);
    rig.open_editor();
    hold(&mut rig, "up", 4);
    assert_eq!(rig.position(FIRST), (105.0, 100.0));
    assert_eq!(rig.text(Field::X), "105");
    hold(&mut rig, "shift-down", 1);
    assert_eq!(rig.position(FIRST), (85.0, 100.0));
    assert_eq!(rig.service.undo_depth(), 2);
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(rig.position(FIRST), (105.0, 100.0));
    tap(&mut rig, UNDO_KEYS[0]);
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
}

#[test]
fn a_word_is_refused_without_a_change_and_escape_puts_back_then_closes() {
    let mut rig = open();
    rig.select(&[FIRST]);
    rig.open_editor();
    retype(&mut rig, "left");
    tap(&mut rig, "enter");
    assert!(rig.drawn("transform-notice"));
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
    assert_eq!(rig.service.undo_depth(), 0);
    // A value the item cannot take is refused too.
    tap(&mut rig, "tab");
    tap(&mut rig, "tab");
    retype(&mut rig, "0");
    tap(&mut rig, "enter");
    assert_eq!(rig.transform(FIRST).scale, Vec2::new(1.0, 1.0));
    assert_eq!(rig.service.undo_depth(), 0);
    tap(&mut rig, "escape");
    assert_eq!(rig.text(Field::Width), "400");
    assert!(rig.is_open());
    tap(&mut rig, "escape");
    assert!(!rig.is_open());
}

#[test]
fn values_are_written_and_read_in_french() {
    let mut rig = open();
    rig.cx.update(|_, cx| {
        locale::choose(LanguageChoice::Fixed(Language::French), cx);
    });
    rig.select(&[FIRST]);
    rig.open_editor();
    retype(&mut rig, "12,5");
    tap(&mut rig, "enter");
    assert_eq!(rig.position(FIRST), (12.5, 100.0));
    assert_eq!(rig.text(Field::X), "12,5");
    // A dot is read too; the field writes a comma back.
    retype(&mut rig, "7.25");
    tap(&mut rig, "enter");
    assert_eq!(rig.text(Field::X), "7,25");
    // Back to English: the fields are written again.
    rig.cx.update(|_, cx| {
        locale::choose(LanguageChoice::Fixed(Language::English), cx);
    });
    frames(&mut rig.cx, 2);
    assert_eq!(rig.text(Field::X), "7.25");
}

#[test]
fn several_items_move_stretch_and_align_together_one_step_each() {
    let mut rig = open();
    rig.select(&[FIRST, SECOND]);
    rig.open_editor();
    // Their extent: (100, 100) to (1300, 800).
    assert_eq!(rig.text(Field::X), "100");
    assert_eq!(rig.text(Field::Width), "1200");
    assert_eq!(rig.text(Field::Height), "700");

    retype(&mut rig, "0");
    tap(&mut rig, "enter");
    assert_eq!(rig.position(FIRST), (0.0, 100.0));
    assert_eq!(rig.position(SECOND), (900.0, 500.0));
    assert_eq!(rig.service.undo_depth(), 1);

    tap(&mut rig, "tab");
    tap(&mut rig, "tab");
    assert_eq!(rig.focused(), Some(Field::Width));
    retype(&mut rig, "600");
    tap(&mut rig, "enter");
    assert_eq!(rig.transform(FIRST).scale, Vec2::new(0.5, 1.0));
    assert_eq!(rig.transform(SECOND).scale, Vec2::new(0.5, 1.0));
    assert_eq!(rig.text(Field::Width), "600");
    assert_eq!(rig.service.undo_depth(), 2);

    // Left edges: the second item comes to the first's left edge.
    rig.click("transform-align-0");
    assert_eq!(rig.position(SECOND).0, 0.0);
    assert_eq!(rig.service.undo_depth(), 3);
    for _ in 0..3 {
        tap(&mut rig, UNDO_KEYS[0]);
    }
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
    assert_eq!(rig.position(SECOND), (1000.0, 500.0));
    assert_eq!(rig.transform(SECOND).scale, Vec2::new(1.0, 1.0));
}

#[test]
fn a_locked_item_stays_while_the_others_move() {
    let mut rig = open();
    rig.service
        .set_item_locked(SCENE, SECOND, true)
        .expect("the item locks");
    let depth = rig.service.undo_depth();
    rig.select(&[FIRST, SECOND]);
    rig.open_editor();
    retype(&mut rig, "300");
    tap(&mut rig, "enter");
    assert_eq!(rig.position(FIRST), (300.0, 100.0));
    assert_eq!(rig.position(SECOND), (1000.0, 500.0));
    assert_eq!(rig.service.undo_depth(), depth + 1);
}

#[test]
fn alignment_bounds_canvas_alignment_and_reset_are_presses() {
    let mut rig = open();
    rig.select(&[FIRST]);
    rig.open_editor();
    // Pinned at its centre, it stays where it is.
    rig.click("transform-pin-4");
    let centred = rig.transform(FIRST);
    assert_eq!(centred.position, Vec2::new(300.0, 200.0));
    // Bounds that fit it: their own size and alignment appear.
    assert!(!rig.drawn("transform-bounds-width"));
    rig.click("transform-fit-2");
    let bounds = rig.transform(FIRST).bounds.expect("bounds");
    assert_eq!(bounds.fit, BoundsFit::Contain);
    assert_eq!(bounds.size, Vec2::new(400.0, 200.0));
    assert!(rig.drawn("transform-bounds-width"));
    rig.click("transform-bounds-pin-0");
    assert_eq!(
        rig.transform(FIRST).bounds.expect("bounds").align,
        openrecord_domain::scene::Alignment::TopLeft
    );
    // Right edge on the canvas's right edge.
    let panel = rig.cx.debug_bounds("transform").expect("the panel");
    let reset = rig.cx.debug_bounds("transform-reset").expect("Reset");
    assert!(
        reset.bottom() <= panel.bottom(),
        "the whole panel shows: {reset:?} in {panel:?}"
    );
    rig.click("transform-align-2");
    assert_eq!(rig.transform(FIRST).position.x, 1920.0 - 200.0);
    rig.click("transform-reset");
    assert_eq!(rig.transform(FIRST), Transform::IDENTITY);
    assert_eq!(rig.service.undo_depth(), 5);
    for _ in 0..5 {
        tap(&mut rig, UNDO_KEYS[0]);
    }
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
    assert_eq!(rig.transform(FIRST).bounds, None);
}

#[test]
fn the_editor_follows_the_selection_and_the_scene() {
    let mut rig = open();
    rig.select(&[FIRST]);
    rig.open_editor();
    assert_eq!(rig.text(Field::X), "100");
    // A change made elsewhere shows.
    let mut moved = rig.transform(FIRST);
    moved.position = Vec2::new(640.0, 360.0);
    rig.service
        .set_item_transform(SCENE, FIRST, moved, None)
        .expect("the item moves");
    frames(&mut rig.cx, 2);
    assert_eq!(rig.text(Field::X), "640");
    // Another selection: its numbers, even over typed text.
    retype(&mut rig, "9");
    rig.select(&[SECOND]);
    assert_eq!(rig.text(Field::X), "1000");
    rig.select(&[]);
    assert_eq!(rig.text(Field::X), "");
    // The edit key closes it again.
    tap(&mut rig, EDIT_KEYS[0]);
    assert!(!rig.is_open());
}

#[test]
fn the_item_menu_entry_opens_the_editor_in_the_inspector_place() {
    let mut rig = open();
    rig.select(&[SECOND]);
    // What "Edit transform…" sends from the item menu.
    rig.cx.dispatch_action(EditTransform);
    frames(&mut rig.cx, 2);
    assert!(rig.is_open());
    assert_eq!(rig.text(Field::X), "1000");
    // Sent again, it stays open on the selection.
    rig.cx.dispatch_action(EditTransform);
    frames(&mut rig.cx, 2);
    assert!(rig.is_open());
}

#[test]
fn a_locked_item_or_no_selection_gives_the_focus_to_close_and_escape_closes() {
    let mut rig = open();
    rig.service
        .set_item_locked(SCENE, FIRST, true)
        .expect("the item locks");
    rig.select(&[FIRST]);
    rig.open_editor();
    assert_eq!(rig.focused(), None, "a locked item's fields take no focus");
    assert!(rig.close_focused());
    tap(&mut rig, "escape");
    assert!(!rig.is_open());

    rig.select(&[]);
    rig.open_editor();
    assert!(rig.close_focused());
    // Unlocking an item later does not pull the focus into a field.
    rig.service
        .set_item_locked(SCENE, FIRST, false)
        .expect("the item unlocks");
    rig.select(&[FIRST]);
    assert_eq!(rig.focused(), None);
    tap(&mut rig, EDIT_KEYS[0]);
    assert!(!rig.is_open());
}

#[test]
fn a_number_typed_and_left_is_applied_and_a_word_is_put_back() {
    let mut rig = open();
    // GPUI tells a focus leaving only in an active window.
    rig.cx.update(|window, _| window.activate_window());
    frames(&mut rig.cx, 1);
    rig.select(&[FIRST]);
    rig.open_editor();
    retype(&mut rig, "320");
    tap(&mut rig, "tab");
    assert_eq!(rig.position(FIRST), (320.0, 100.0));
    assert_eq!(rig.service.undo_depth(), 1);
    retype(&mut rig, "high");
    tap(&mut rig, "tab");
    assert_eq!(rig.text(Field::Y), "100");
    assert_eq!(rig.service.undo_depth(), 1);
    // The fields follow the scene again.
    let mut moved = rig.transform(FIRST);
    moved.position.y = 42.0;
    rig.service
        .set_item_transform(SCENE, FIRST, moved, None)
        .expect("the item moves");
    frames(&mut rig.cx, 2);
    assert_eq!(rig.text(Field::Y), "42");
}

/// A press on the canvas gives the stage the focus and selects the item
/// under it at once, before the field left is told: the number typed goes
/// to the item it was typed for, as one undo step.
#[test]
fn a_number_typed_goes_to_its_item_when_another_is_pressed() {
    let mut rig = open();
    rig.cx.update(|window, _| window.activate_window());
    frames(&mut rig.cx, 1);
    rig.select(&[FIRST]);
    rig.open_editor();
    retype(&mut rig, "300");
    let (rail, focus) = rig
        .view
        .read_with(&rig.cx, |view, _| (view.scenes.clone(), view.focus.clone()));
    rig.cx.update(|window, cx| {
        window.focus(&focus, cx);
        rail.update(cx, |rail, cx| {
            rail.select_from_canvas(ItemOn::pc(SECOND), cx);
        });
    });
    frames(&mut rig.cx, 2);
    assert_eq!(rig.position(FIRST), (300.0, 100.0));
    assert_eq!(rig.position(SECOND), (1000.0, 500.0));
    assert_eq!(rig.text(Field::X), "1000");
    assert_eq!(rig.service.undo_depth(), 1);
}

#[test]
fn in_a_short_window_the_panel_fits_and_tab_brings_a_control_into_view() {
    let mut rig = open_sized(560.0);
    rig.select(&[FIRST]);
    rig.open_editor();
    let panel = rig.cx.debug_bounds("transform").expect("the panel");
    assert!(f32::from(panel.bottom()) <= 560.0, "{panel:?}");
    // Shift+Tab from X: Close, then round to Reset at the bottom.
    tap(&mut rig, "shift-tab");
    assert!(rig.close_focused());
    tap(&mut rig, "shift-tab");
    frames(&mut rig.cx, 2);
    let panel = rig.cx.debug_bounds("transform").expect("the panel");
    let reset = rig.cx.debug_bounds("transform-reset").expect("Reset");
    assert!(
        reset.bottom() <= panel.bottom() && reset.top() >= panel.top(),
        "{reset:?} shows in {panel:?}"
    );
}

#[test]
fn every_stop_of_the_editor_has_a_role_and_a_name() {
    use crate::views::a11y_audit::{tree, walk_tab_stops};

    for items in [&[FIRST][..], &[FIRST, SECOND][..]] {
        let mut rig = open();
        rig.cx.simulate_accessibility_activation();
        frames(&mut rig.cx, 2);
        rig.select(items);
        rig.open_editor();
        let walk = walk_tab_stops(&mut rig.cx, "Transform editor");
        let minimum = if items.len() == 1 { 32 } else { 12 };
        assert!(walk.stops.len() >= minimum, "{:?}", walk.stops);
        let mut problems = walk.problems;
        problems.extend(tree(&mut rig.cx).unnamed_controls());
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}
