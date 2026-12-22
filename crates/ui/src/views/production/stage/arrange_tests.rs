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
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneItem, Transform, Vec2};
use openrecord_domain::source::{Source, SourceKind};

use super::super::scenes::keys::{REDO_KEYS, UNDO_KEYS};
use super::super::scenes::ScenesRail;
use super::super::ProductionView;
use super::PreviewStage;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
const SCENE: SceneId = SceneId::from_raw(10);
/// A 400 x 200 colour at (100, 100).
const FIRST: SceneItemId = SceneItemId::from_raw(11);
/// A 300 x 300 colour at (1000, 500).
const SECOND: SceneItemId = SceneItemId::from_raw(12);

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
            rail.clear_from_canvas(cx);
            for item in items {
                rail.toggle_from_canvas(*item, cx);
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

/// Production at 1440 x 900 over in-memory services holding one scene
/// with two colours, the undo history empty.
pub(super) fn open() -> Opened {
    let mut app = TestAppContext::single();
    let repository = Arc::new(InMemorySceneRepository::with(document()));
    let service = Arc::new(SceneService::new(repository).expect("the scenes load"));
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
fn a_locked_item_and_no_single_selection_do_not_move() {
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

    opened.select(&[SECOND, FIRST]);
    opened.focus_stage();
    tap(&mut opened.cx, "left");
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));

    opened.select(&[]);
    opened.focus_stage();
    tap(&mut opened.cx, "up");
    assert_eq!(opened.position(SECOND), (1000.0, 500.0));
    assert_eq!(opened.service.undo_depth(), depth);
}

#[test]
fn the_arrow_keys_leave_the_items_alone_when_the_stage_is_not_focused() {
    let mut opened = open();
    opened.select(&[FIRST]);
    tap(&mut opened.cx, "right");
    assert_eq!(opened.position(FIRST), (100.0, 100.0));
    assert_eq!(opened.service.undo_depth(), 0);
}
