//! Arranging items on the Mobile canvas of the stage (ADR-0419), with the
//! real presses, moves and keys of the headless window of `arrange_tests`:
//! what the PC canvas does, on the other list, in portrait pixels, with the
//! PC picture left as it was.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use gpui::{CursorStyle, Modifiers, MouseButton, Pixels, Point};
use openrecord_application::ports::program::{
    DrawnFrame, PreviewFrame, PreviewStatus, ProgramPreview,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::{CanvasSet, CanvasSetup, Size};
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::scene::{PointF, Scene, SceneItem, Transform, Vec2};
use openrecord_domain::source::{ChatWidget, PortraitPlace, SourceKind};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::arrange_tests::{
    document, frames, key_down, key_up, open, open_over, tap, Opened, FIRST, SCENE, SECOND,
};
use super::overlay::Painted;
use super::PreviewStage;
use crate::locale::{self, Language, LanguageChoice};
use crate::views::production::arrange::{Placed, KNOB_OFFSET};
use crate::views::production::scenes::keys::{
    FIT_KEYS, MENU_KEYS, REDO_KEYS, REMOVE_KEYS, UNDO_KEYS,
};
use crate::views::production::selection::ItemOn;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
/// The first entry of a menu of the scenes.
const MENU: &str = "scene-rail-menu-item-0";

impl Opened {
    /// The window point of the point `(x, y)` of `canvas`.
    fn point_on(&mut self, canvas: StudioCanvas, x: f64, y: f64) -> Point<Pixels> {
        self.stage()
            .read_with(&self.cx, |stage, _| stage.surface(canvas).screen.get())
            .expect("the overlay drew the canvas")
            .screen(PointF::new(x, y))
    }

    /// Screen pixels per pixel of `canvas`.
    fn zoom(&mut self, canvas: StudioCanvas) -> f64 {
        let (from, to) = (
            self.point_on(canvas, 0.0, 0.0),
            self.point_on(canvas, 1000.0, 0.0),
        );
        f64::from((to.x - from.x).as_f32()) / 1000.0
    }

    fn press_on(&mut self, canvas: StudioCanvas, (x, y): (f64, f64), modifiers: Modifiers) {
        let at = self.point_on(canvas, x, y);
        self.cx
            .simulate_mouse_down(at, MouseButton::Left, modifiers);
        frames(&mut self.cx, 1);
    }

    fn move_on(&mut self, canvas: StudioCanvas, (x, y): (f64, f64), modifiers: Modifiers) {
        let at = self.point_on(canvas, x, y);
        self.cx
            .simulate_mouse_move(at, Some(MouseButton::Left), modifiers);
        frames(&mut self.cx, 2);
    }

    fn release_on(&mut self, canvas: StudioCanvas, (x, y): (f64, f64)) {
        let at = self.point_on(canvas, x, y);
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        frames(&mut self.cx, 2);
    }

    /// Press at `from` on the Mobile canvas, drag to `to` and let go.
    fn drag(&mut self, from: (f64, f64), to: (f64, f64), modifiers: Modifiers) {
        self.press_on(MOBILE, from, modifiers);
        self.move_on(MOBILE, (f64::midpoint(from.0, to.0), from.1), modifiers);
        self.move_on(MOBILE, to, modifiers);
        self.release_on(MOBILE, to);
    }

    fn click_on(&mut self, canvas: StudioCanvas, at: (f64, f64), modifiers: Modifiers) {
        self.press_on(canvas, at, modifiers);
        self.release_on(canvas, at);
    }

    fn right_click_on(&mut self, canvas: StudioCanvas, (x, y): (f64, f64)) {
        let at = self.point_on(canvas, x, y);
        self.cx
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        frames(&mut self.cx, 2);
    }

    fn selected_on(&mut self, canvas: StudioCanvas) -> Vec<SceneItemId> {
        self.rail()
            .read_with(&self.cx, |rail, _| rail.selected_on(canvas).to_vec())
    }

    fn items_on(&self, canvas: StudioCanvas) -> Vec<SceneItem> {
        let snapshot = self.service.snapshot();
        snapshot
            .scene(SCENE)
            .expect("the scene")
            .items_on(canvas)
            .to_vec()
    }

    fn follows(&self) -> bool {
        !self
            .service
            .snapshot()
            .scene(SCENE)
            .expect("the scene")
            .has_own_mobile_items()
    }

    /// The `index`th item of the Mobile canvas, laid out as it is now.
    fn mobile(&mut self, index: usize) -> Placed {
        let id = self.items_on(MOBILE)[index].id;
        self.stage().read_with(&self.cx, |stage, cx| {
            stage
                .layout_on(MOBILE, cx)
                .item(id)
                .expect("laid out")
                .clone()
        })
    }

    fn corner(&mut self, index: usize, unit: (f64, f64)) -> (f64, f64) {
        let at = self.mobile(index).point(unit);
        (at.x, at.y)
    }

    fn painted_on(&mut self, canvas: StudioCanvas) -> Painted {
        self.stage()
            .read_with(&self.cx, |stage, _| {
                stage.surface(canvas).painted.borrow().clone()
            })
            .expect("the overlay painted")
    }

    fn active_canvas(&mut self) -> Option<StudioCanvas> {
        self.stage()
            .read_with(&self.cx, PreviewStage::active_canvas)
    }
}

/// The transforms of `items`.
fn transforms(items: &[SceneItem]) -> Vec<Transform> {
    items.iter().map(|item| item.transform).collect()
}

/// Within the screen pixel a pointer lands on.
fn close(got: f64, wanted: f64) -> bool {
    (got - wanted).abs() < 6.0
}

/// A preview of `canvas` that draws the active scene as it is, or keeps the
/// frame it drew last while it is `held`.
#[derive(Debug)]
struct Drawing {
    service: Arc<SceneService>,
    canvas: StudioCanvas,
    /// The size of every source.
    size: Size,
    running: AtomicBool,
    sequence: AtomicU64,
}

impl Drawing {
    fn new(service: &Arc<SceneService>, canvas: StudioCanvas, size: Size) -> Arc<Self> {
        Arc::new(Self {
            service: Arc::clone(service),
            canvas,
            size,
            running: AtomicBool::new(false),
            sequence: AtomicU64::new(0),
        })
    }
}

impl ProgramPreview for Drawing {
    fn status(&self) -> PreviewStatus {
        if self.running.load(Ordering::SeqCst) {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {
        self.running.store(true, Ordering::SeqCst);
    }

    fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        self.drawn().map(|drawn| drawn.frame)
    }

    fn source_sizes(&self) -> Arc<HashMap<SourceId, Size>> {
        let snapshot = self.service.snapshot();
        Arc::new(
            snapshot
                .sources()
                .iter()
                .map(|source| (source.id, self.size))
                .collect(),
        )
    }

    fn drawn(&self) -> Option<DrawnFrame> {
        if !self.running.load(Ordering::SeqCst) {
            return None;
        }
        let revision = self.service.revision();
        let (width, height) = match self.canvas {
            StudioCanvas::Pc => (16, 9),
            StudioCanvas::Mobile => (9, 16),
        };
        Some(DrawnFrame {
            frame: Arc::new(PreviewFrame {
                width,
                height,
                bgra: Arc::from(vec![0x80; 16 * 9 * 4].into_boxed_slice()),
                sequence: self.sequence.fetch_add(1, Ordering::SeqCst),
            }),
            collection: self.service.snapshot(),
            scene: self.service.active(),
            sizes: self.source_sizes(),
            revision,
        })
    }
}

/// The PC preview off, the Mobile one drawing.
fn open_drawing() -> Opened {
    open_over(document(), |services| {
        let service = &services.scenes.service;
        let drawing = Drawing::new(service, MOBILE, Size::new(400, 200));
        services.studio.service = Some(Arc::new(StudioService::new(Arc::clone(service))));
        services.studio.mobile_preview = Some(drawing);
    })
}

fn open_studio() -> (Opened, Arc<StudioService>) {
    let mut kept = None;
    let opened = open_over(document(), |services| {
        let studio = Arc::new(StudioService::new(Arc::clone(&services.scenes.service)));
        services.studio.service = Some(Arc::clone(&studio));
        kept = Some(studio);
    });
    (opened, kept.expect("made"))
}

#[test]
fn a_click_selects_on_the_mobile_canvas_and_in_its_list() {
    let mut o = open();
    assert_eq!(o.active_canvas(), None);
    let middle = o.corner(0, (0.5, 0.5));
    o.click_on(MOBILE, middle, Modifiers::none());
    assert_eq!(o.selected_on(MOBILE), [FIRST]);
    assert_eq!(o.selected_on(PC), []);
    assert_eq!(o.active_canvas(), Some(MOBILE));
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 1);
    assert_eq!(o.painted_on(PC).outlines.len(), 0, "under the same number");
    assert!(o.follows(), "a click edits nothing");
    assert_eq!(o.service.undo_depth(), 0);

    // From the list to the canvas.
    let rail = o.rail();
    rail.update(&mut o.cx, |rail, cx| {
        rail.select_from_canvas(ItemOn::new(MOBILE, SECOND), cx);
    });
    frames(&mut o.cx, 2);
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 1);

    // The other canvas takes the one selection; empty space clears it.
    o.click_on(PC, (300.0, 200.0), Modifiers::none());
    assert_eq!(o.active_canvas(), Some(PC));
    assert_eq!(o.selected_on(MOBILE), []);
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 0);
    o.click_on(MOBILE, (540.0, 1800.0), Modifiers::none());
    assert_eq!(o.selected_on(PC), []);
    assert_eq!(o.active_canvas(), None);
    // The menu keys open the menu of the canvas clicked last.
    let on = o.stage().read_with(&o.cx, PreviewStage::keyboard_canvas);
    assert_eq!(on, MOBILE);
}

#[test]
fn the_first_drag_makes_the_mobile_list_and_undo_follows_the_pc_again() {
    let mut o = open();
    let pc = o.items_on(PC);
    let from = o.corner(0, (0.5, 0.5));
    let before = o.mobile(0).transform.position;
    o.press_on(MOBILE, from, Modifiers::none());
    for step in 1..=4 {
        let by = f64::from(step) * 25.0;
        o.move_on(MOBILE, (from.0 + by, from.1 + 4.0 * by), Modifiers::none());
    }
    o.release_on(MOBILE, (from.0 + 100.0, from.1 + 400.0));

    assert!(!o.follows());
    assert_eq!(o.items_on(PC), pc, "the PC picture is as it was");
    let after = o.mobile(0);
    assert_ne!(after.id, FIRST, "the list has its own numbers");
    let x = f64::from(after.transform.position.x - before.x);
    let y = f64::from(after.transform.position.y - before.y);
    assert!(close(x, 100.0) && close(y, 400.0), "{x} {y}");
    assert_eq!(o.selected_on(MOBILE), [after.id], "still selected");
    assert_eq!(o.service.undo_depth(), 1, "one gesture");

    tap(&mut o.cx, UNDO_KEYS[0]);
    frames(&mut o.cx, 1);
    assert!(o.follows());
    assert_eq!(o.selected_on(MOBILE), [FIRST], "as undone on the PC canvas");
    assert_eq!(o.selected_on(PC), []);
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 1);
    assert_eq!(o.items_on(PC), pc);
    tap(&mut o.cx, REDO_KEYS[0]);
    frames(&mut o.cx, 1);
    assert!(!o.follows());
    assert_eq!(o.selected_on(MOBILE), [after.id]);
}

#[test]
fn escape_cancels_the_drag_that_made_the_list() {
    let mut o = open();
    let from = o.corner(0, (0.5, 0.5));
    o.press_on(MOBILE, from, Modifiers::none());
    o.move_on(MOBILE, (from.0 + 80.0, from.1 + 300.0), Modifiers::none());
    assert!(!o.follows());
    tap(&mut o.cx, "escape");
    frames(&mut o.cx, 2);
    assert!(o.follows());
    assert_eq!(o.service.undo_depth(), 0);
    assert_eq!(o.selected_on(MOBILE), [FIRST], "as on the PC canvas");
    // The rest of the drag does nothing.
    o.move_on(MOBILE, (from.0, from.1 + 500.0), Modifiers::none());
    o.release_on(MOBILE, (from.0, from.1 + 500.0));
    assert!(o.follows());
    assert_eq!(o.service.undo_depth(), 0);
}

#[test]
fn a_press_with_no_move_then_escape_undoes_no_other_edit() {
    let mut o = open();
    o.service
        .rename_scene(SCENE, "Renamed")
        .expect("the scene is renamed");
    let depth = o.service.undo_depth();
    let from = o.corner(0, (0.5, 0.5));
    o.press_on(MOBILE, from, Modifiers::none());
    o.move_on(MOBILE, from, Modifiers::none());
    tap(&mut o.cx, "escape");
    frames(&mut o.cx, 1);
    assert_eq!(o.service.undo_depth(), depth);
    assert!(o.follows());
}

#[test]
fn corners_resize_alt_and_a_side_crop_and_the_knob_turns() {
    let mut o = open();
    let pc = o.items_on(PC);
    let middle = o.corner(0, (0.5, 0.5));
    o.click_on(MOBILE, middle, Modifiers::none());
    // Away from the top edge, where the knob has no room above.
    o.drag(middle, (middle.0, middle.1 + 600.0), Modifiers::none());
    let start = o.mobile(0).transform;

    let corner = o.corner(0, (1.0, 1.0));
    o.drag(
        corner,
        (corner.0 + 200.0, corner.1 + 100.0),
        Modifiers::none(),
    );
    let sized = o.mobile(0).transform;
    assert!(sized.scale.x > start.scale.x, "{sized:?}");
    assert_eq!(sized.position, start.position, "from the other corner");

    let side = o.corner(0, (1.0, 0.5));
    o.drag(side, (side.0 - 90.0, side.1), Modifiers::alt());
    let cropped = o.mobile(0).transform;
    assert!(cropped.crop.right > 0, "{cropped:?}");
    assert_eq!(cropped.scale, sized.scale);

    let top = o.corner(0, (0.5, 0.0));
    let centre = o.corner(0, (0.5, 0.5));
    let offset = KNOB_OFFSET / o.zoom(MOBILE);
    let reach = centre.1 - top.1 + offset;
    o.drag(
        (top.0, top.1 - offset),
        (centre.0 + reach, centre.1),
        Modifiers::none(),
    );
    let turned = f64::from(o.mobile(0).transform.rotation_deg);
    assert!((turned - 90.0).abs() < 3.0, "{turned}");

    assert_eq!(o.service.undo_depth(), 4);
    assert_eq!(o.items_on(PC), pc);
}

#[test]
fn a_drag_snaps_to_the_middle_of_the_portrait_canvas() {
    let mut o = open();
    let from = o.corner(0, (0.5, 0.5));
    o.press_on(MOBILE, from, Modifiers::none());
    o.move_on(MOBILE, (538.0, 1400.0), Modifiers::none());
    assert_ne!(o.painted_on(MOBILE).guides.len(), 0);
    assert_eq!(o.painted_on(PC).guides.len(), 0);
    o.release_on(MOBILE, (538.0, 1400.0));
    let x = o.corner(0, (0.5, 0.5)).0;
    assert!((x - 540.0).abs() < 0.01, "{x}");
    assert_eq!(o.painted_on(MOBILE).guides.len(), 0);
}

#[test]
fn held_arrows_are_one_entry_even_when_they_make_the_list() {
    let mut o = open();
    let pc = o.items_on(PC);
    let middle = o.corner(0, (0.5, 0.5));
    o.click_on(MOBILE, middle, Modifiers::none());
    let start = o.mobile(0).transform.position;
    key_down(&mut o.cx, "right", 9);
    key_up(&mut o.cx, "right");
    assert_eq!(o.mobile(0).transform.position.x, start.x + 10.0);
    assert_eq!(o.service.undo_depth(), 1);
    tap(&mut o.cx, "shift-down");
    assert_eq!(o.mobile(0).transform.position.y, start.y + 10.0);
    assert_eq!(o.items_on(PC), pc);
    tap(&mut o.cx, UNDO_KEYS[0]);
    tap(&mut o.cx, UNDO_KEYS[0]);
    assert!(o.follows());
}

#[test]
fn several_items_move_together_on_the_mobile_canvas() {
    let mut o = open();
    let pc = o.items_on(PC);
    let first = o.corner(0, (0.5, 0.5));
    let second = o.corner(1, (0.1, 0.5));
    o.click_on(MOBILE, first, Modifiers::none());
    let toggle = o.cx.update(|_, cx| Modifiers::secondary_key(cx));
    o.click_on(MOBILE, second, toggle);
    assert_eq!(o.selected_on(MOBILE), [FIRST, SECOND]);
    let before = [o.mobile(0).transform, o.mobile(1).transform];
    o.press_on(MOBILE, first, Modifiers::none());
    o.move_on(MOBILE, (first.0, first.1 + 150.0), Modifiers::none());
    o.move_on(MOBILE, (first.0, first.1 + 310.0), Modifiers::none());
    o.release_on(MOBILE, (first.0, first.1 + 310.0));
    let after = [o.mobile(0).transform, o.mobile(1).transform];
    let by = after[0].position.y - before[0].position.y;
    assert!(close(f64::from(by), 310.0), "{by}");
    assert!((after[1].position.y - before[1].position.y - by).abs() < 0.01);
    assert_eq!(o.service.undo_depth(), 1);
    assert_eq!(o.selected_on(MOBILE).len(), 2);
    assert_eq!(o.items_on(PC), pc);
}

#[test]
fn remove_asks_then_takes_the_item_off_the_mobile_canvas_alone() {
    let mut o = open();
    let pc = o.items_on(PC);
    let middle = o.corner(0, (0.5, 0.5));
    o.click_on(MOBILE, middle, Modifiers::none());
    tap(&mut o.cx, REMOVE_KEYS[0]);
    frames(&mut o.cx, 2);
    assert_eq!(o.items_on(MOBILE).len(), 2, "it asks first");
    tap(&mut o.cx, "tab");
    tap(&mut o.cx, "enter");
    frames(&mut o.cx, 2);
    assert_eq!(o.items_on(MOBILE).len(), 1);
    assert_eq!(o.items_on(PC), pc);
}

#[test]
fn the_item_menu_opens_from_the_mobile_canvas_and_acts_there() {
    let mut o = open();
    let pc = o.items_on(PC);
    let middle = o.corner(0, (0.5, 0.5));
    o.right_click_on(MOBILE, middle);
    assert!(o.menu_is_open());
    assert!(o.cx.debug_bounds(MENU).is_some());
    assert_eq!(o.selected_on(MOBILE), [FIRST]);
    assert_eq!(o.selected_on(PC), []);
    tap(&mut o.cx, "escape");
    frames(&mut o.cx, 2);
    assert!(!o.menu_is_open());
    tap(&mut o.cx, MENU_KEYS[0]);
    frames(&mut o.cx, 2);
    assert!(o.menu_is_open(), "at the item, from the keyboard");
    tap(&mut o.cx, "escape");
    frames(&mut o.cx, 2);

    // Fit is to the portrait canvas: 1080 wide, in its middle.
    tap(&mut o.cx, FIT_KEYS[0]);
    frames(&mut o.cx, 1);
    let (left, right) = (o.corner(0, (0.0, 0.5)), o.corner(0, (1.0, 0.5)));
    assert!(
        (right.0 - left.0 - 1080.0).abs() < 0.5,
        "{left:?} {right:?}"
    );
    assert!((left.1 - 960.0).abs() < 0.5);
    assert_eq!(o.items_on(PC), pc);

    // On empty space, the canvas's own menu.
    o.right_click_on(MOBILE, (540.0, 1850.0));
    assert!(o.menu_is_open());
}

#[test]
fn a_locked_item_stays_on_the_mobile_canvas() {
    let mut o = open();
    o.service
        .set_item_locked_on(SCENE, MOBILE, FIRST, true)
        .expect("the item locks");
    frames(&mut o.cx, 2);
    let before = transforms(&o.items_on(MOBILE));
    let depth = o.service.undo_depth();
    let middle = o.corner(0, (0.5, 0.5));
    o.drag(middle, (middle.0, middle.1 + 300.0), Modifiers::none());
    tap(&mut o.cx, "right");
    assert_eq!(transforms(&o.items_on(MOBILE)), before);
    assert_eq!(o.service.undo_depth(), depth);
}

/// The two canvases are drawn at different scales: a drag of the same
/// screen distance is a longer way on the smaller one, and one that leaves
/// its canvas goes on in its pixels.
#[test]
fn each_canvas_reads_the_pointer_at_its_own_zoom() {
    let mut o = open();
    let (pc, mobile) = (o.zoom(PC), o.zoom(MOBILE));
    assert!((pc - mobile).abs() > 0.01, "{pc} {mobile}");
    for canvas in StudioCanvas::ALL {
        let zoom = o.zoom(canvas);
        let position = o.items_on(canvas)[0].transform.position;
        let from = (f64::from(position.x) + 200.0, f64::from(position.y) + 100.0);
        let before = o.items_on(canvas)[0].transform.position;
        o.press_on(canvas, from, Modifiers::none());
        let to = (from.0 + 31.0 / zoom, from.1 + 47.0 / zoom);
        o.move_on(canvas, to, Modifiers::alt());
        o.release_on(canvas, to);
        let after = o.items_on(canvas)[0].transform.position;
        let moved = f64::from(after.y - before.y) * zoom;
        assert!((moved - 47.0).abs() < 8.0, "{canvas:?} {moved}");
    }

    // Over the PC canvas, still a drag of the Mobile one.
    let pc = o.items_on(PC);
    let from = o.corner(0, (0.5, 0.5));
    o.press_on(MOBILE, from, Modifiers::none());
    let over = o.point_on(PC, 960.0, 540.0);
    o.cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::none());
    frames(&mut o.cx, 2);
    o.cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
    frames(&mut o.cx, 2);
    assert_eq!(o.items_on(PC), pc);
    let origin = o.point_on(MOBILE, 0.0, 0.0);
    let wanted = f64::from((over.x - origin.x).as_f32()) / mobile;
    let x = o.corner(0, (0.5, 0.5)).0;
    assert!((x - wanted).abs() < 12.0 / mobile, "{x} {wanted}");
}

#[test]
fn a_canvas_that_is_off_is_not_arranged() {
    let mut o = open_over(document(), |services| {
        let mut set = CanvasSet::standard();
        set.apply_setup(CanvasSetup::PcOnly).expect("PC only");
        services
            .preferences
            .save_canvas_set(Some(&set))
            .expect("saved");
    });
    assert!(o
        .stage()
        .read_with(&o.cx, |stage, _| stage.surface(MOBILE).screen.get())
        .is_none());
    o.click_on(PC, (300.0, 200.0), Modifiers::none());
    assert_eq!(o.selected_on(PC), [FIRST]);
    assert_eq!(o.active_canvas(), None, "nothing to tell apart");
    assert!(o.follows());
}

/// The sizes are those the Mobile preview draws at, and the outline is
/// where the frame shows the item, through the edit that renames it.
#[test]
fn the_outline_follows_the_mobile_picture_through_the_first_drag() {
    let mut o = open_drawing();
    frames(&mut o.cx, 30);
    let middle = o.corner(0, (0.5, 0.5));
    o.press_on(MOBILE, middle, Modifiers::none());
    frames(&mut o.cx, 10);
    assert!(o
        .stage()
        .read_with(&o.cx, |stage, cx| stage.drawn_on(MOBILE, cx).is_some()));
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 1);
    for step in 1..=5 {
        let by = f64::from(step) * 40.0;
        o.move_on(MOBILE, (middle.0, middle.1 + by), Modifiers::none());
        assert_eq!(o.painted_on(MOBILE).outlines.len(), 1, "step {step}");
    }
    o.release_on(MOBILE, (middle.0, middle.1 + 200.0));
    frames(&mut o.cx, 10);
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 1);
    assert_eq!(o.service.undo_depth(), 1);
}

#[test]
fn in_studio_mode_the_scene_prepared_for_mobile_is_arranged() {
    let (mut o, studio) = open_studio();
    let other = o.service.add_scene(Some("Other")).expect("a scene");
    o.service
        .add_source(
            other,
            SourceKind::Color {
                rgba: 0x2040_60ff,
                size: Size::new(400, 200),
            },
            None,
        )
        .expect("a colour");
    o.service.set_active(SCENE).expect("the scene is shown");
    assert!(studio.enter());
    studio
        .set_preview(CanvasTarget::One(MOBILE), other)
        .expect("prepared for Mobile");
    frames(&mut o.cx, 6);
    let depth = o.service.undo_depth();
    let live = o.items_on(PC);
    let placed = o.stage().read_with(&o.cx, |stage, cx| {
        assert_eq!(stage.scene_on(MOBILE, cx), Some(other));
        stage.layout_on(MOBILE, cx).items()[0].clone()
    });
    let at = placed.point((0.5, 0.5));
    o.drag((at.x, at.y), (at.x, at.y + 250.0), Modifiers::none());
    let snapshot = o.service.snapshot();
    assert!(snapshot
        .scene(other)
        .is_some_and(Scene::has_own_mobile_items));
    assert!(o.follows(), "the scene on air is as it was");
    assert_eq!(o.items_on(PC), live);
    assert_eq!(o.service.undo_depth(), depth + 1);

    // Another scene prepared in the middle of a drag ends it.
    let at = o.stage().read_with(&o.cx, |stage, cx| {
        stage.layout_on(MOBILE, cx).items()[0].point((0.5, 0.5))
    });
    o.press_on(MOBILE, (at.x, at.y), Modifiers::none());
    studio
        .set_preview(CanvasTarget::One(MOBILE), SCENE)
        .expect("prepared for Mobile");
    frames(&mut o.cx, 2);
    assert!(!o.stage().read_with(&o.cx, |stage, _| stage.dragging()));
    let depth = o.service.undo_depth();
    o.move_on(MOBILE, (at.x, at.y + 100.0), Modifiers::none());
    assert_eq!(o.service.undo_depth(), depth);
}

#[test]
fn the_program_views_of_studio_mode_are_not_arranged() {
    let (mut o, studio) = open_studio();
    assert!(studio.enter());
    frames(&mut o.cx, 6);
    let depth = o.service.undo_depth();
    let mut seen = 0;
    for well in ["program-well", "program-well-mobile"] {
        let Some(bounds) = o.cx.debug_bounds(well) else {
            continue;
        };
        seen += 1;
        let at = bounds.center();
        let to = gpui::point(at.x, bounds.bottom());
        o.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        frames(&mut o.cx, 1);
        o.cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        o.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        frames(&mut o.cx, 2);
    }
    assert!(seen > 0, "a Program view is drawn");
    assert_eq!(o.selected_on(PC), []);
    assert_eq!(o.selected_on(MOBILE), []);
    assert_eq!(o.service.undo_depth(), depth);
}

/// A chat with a portrait place is drawn there while the Mobile canvas
/// follows: a drag starts from that place, and its PC place stays.
#[test]
fn a_chat_is_dragged_from_its_portrait_place() {
    let mut o = open();
    let widget = ChatWidget {
        portrait: Some(PortraitPlace::Bottom),
        ..ChatWidget::default()
    };
    o.service
        .add_source(SCENE, SourceKind::ChatWidget(widget), None)
        .expect("a chat");
    frames(&mut o.cx, 2);
    let pc = o.items_on(PC);
    let depth = o.service.undo_depth();
    let place = o.mobile(2);
    assert_ne!(place.transform.position, pc[2].transform.position);
    let middle = o.corner(2, (0.5, 0.5));
    o.press_on(MOBILE, middle, Modifiers::none());
    o.move_on(MOBILE, middle, Modifiers::none());
    assert!(o.follows(), "not moved yet");
    o.move_on(MOBILE, (middle.0, middle.1 - 150.0), Modifiers::none());
    o.release_on(MOBILE, (middle.0, middle.1 - 150.0));
    let moved = o.corner(2, (0.5, 0.5));
    assert!(close(moved.1, middle.1 - 150.0), "{moved:?} {middle:?}");
    assert_eq!(o.items_on(PC), pc);
    assert_eq!(o.service.undo_depth(), depth + 1);
}

#[test]
fn the_header_says_what_a_drag_does_to_what_is_selected() {
    // A preview that cannot run says why there instead.
    let mut o = open_over(document(), |services| {
        let service = &services.scenes.service;
        services.preview = Drawing::new(service, PC, Size::new(400, 200));
    });
    frames(&mut o.cx, 30);
    let hint = |o: &mut Opened| {
        let service = Arc::clone(&o.service);
        o.stage()
            .read_with(&o.cx, |stage, cx| stage.hint(&service.snapshot(), cx))
            .map_or_default(|hint| hint.sentence.to_string())
    };
    assert_eq!(hint(&mut o), "Click a source, on PC or on Mobile.");
    let drawn = o.cx.debug_bounds("stage-hint").expect("in the header");
    assert!(drawn.size.width.as_f32() > 0.0);
    let middle = o.corner(0, (0.5, 0.5));
    o.click_on(MOBILE, middle, Modifiers::none());
    let one = hint(&mut o);
    assert!(one.starts_with("Color on Mobile: drag to move"), "{one}");
    o.service
        .set_item_locked_on(SCENE, MOBILE, FIRST, true)
        .expect("the item locks");
    frames(&mut o.cx, 2);
    assert_eq!(hint(&mut o), "Color is locked on Mobile.");
}

/// In both languages and at any width, the header says a whole sentence or a
/// few words, never the start of a sentence.
#[test]
fn a_sentence_too_long_for_the_header_gives_way_to_a_few_words() {
    for (language, words) in [
        (Language::English, "Color, on Mobile"),
        (Language::French, "Color, sur Mobile"),
    ] {
        let mut o = open();
        o.cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(language), cx));
        let middle = o.corner(0, (0.5, 0.5));
        o.click_on(MOBILE, middle, Modifiers::none());
        let service = Arc::clone(&o.service);
        let hint = o
            .stage()
            .read_with(&o.cx, |stage, cx| stage.hint(&service.snapshot(), cx))
            .expect("something is selected");
        let (narrow, wide) = o.cx.update(|window, _| {
            (
                hint.clone().fitting(700.0, false, window),
                hint.clone().fitting(2_000.0, false, window),
            )
        });
        assert_eq!(narrow, words);
        assert_eq!(wide, hint.sentence);
    }
}

/// A camera has no size until a preview draws it, and only the Mobile
/// preview draws one that is on the Mobile canvas alone.
#[test]
fn a_camera_on_mobile_alone_is_measured_by_the_mobile_preview() {
    let mut o = open_drawing();
    let camera = SourceKind::VideoDevice {
        device: None,
        mode: None,
    };
    o.service
        .add_source_to(SCENE, CanvasTarget::One(MOBILE), camera, None)
        .expect("a camera");
    frames(&mut o.cx, 30);
    let index = o.items_on(MOBILE).len() - 1;
    let id = o.items_on(MOBILE)[index].id;
    let (from, to) = (o.corner(index, (0.0, 0.0)), o.corner(index, (1.0, 0.0)));
    assert!(to.0 > from.0, "{from:?} {to:?}");
    let middle = o.corner(index, (0.5, 0.5));
    o.click_on(MOBILE, middle, Modifiers::none());
    assert_eq!(o.selected_on(MOBILE), [id]);
    assert_eq!(o.painted_on(MOBILE).outlines.len(), 1);
    let pc = o.items_on(PC);
    o.drag(middle, (middle.0, middle.1 + 200.0), Modifiers::none());
    assert_ne!(o.corner(index, (0.5, 0.5)), middle);
    assert_eq!(o.items_on(PC), pc);
}

#[test]
fn edit_transform_opens_from_the_menu_of_the_mobile_canvas() {
    let mut o = open();
    let middle = o.corner(0, (0.5, 0.5));
    o.right_click_on(MOBILE, middle);
    // After the six colours, Rename, Duplicate, Hide and Lock.
    let entry =
        o.cx.debug_bounds("scene-rail-menu-item-10")
            .expect("the entry")
            .center();
    o.cx.simulate_click(entry, Modifiers::none());
    frames(&mut o.cx, 3);
    assert!(o.cx.debug_bounds("transform").is_some());
    let editor = o.view.read_with(&o.cx, |view, _| view.transform.clone());
    let title = editor.read_with(&o.cx, |editor, _| editor.title());
    assert_eq!(title.as_deref(), Some("Color, on Mobile"));
}

#[test]
fn the_mobile_canvas_alone_is_arranged() {
    let mut o = open_over(document(), |services| {
        let mut set = CanvasSet::standard();
        set.apply_setup(CanvasSetup::MobileOnly)
            .expect("Mobile only");
        services
            .preferences
            .save_canvas_set(Some(&set))
            .expect("saved");
    });
    let pc = o.items_on(PC);
    let middle = o.corner(0, (0.5, 0.5));
    o.drag(middle, (middle.0, middle.1 + 300.0), Modifiers::none());
    assert!(!o.follows());
    assert_eq!(o.items_on(PC), pc);
}

#[test]
fn the_mobile_canvas_shows_its_cursors_and_safe_areas() {
    let mut o = open();
    let middle = o.corner(0, (0.5, 0.5));
    o.press_on(MOBILE, middle, Modifiers::none());
    o.move_on(MOBILE, (middle.0, middle.1 + 100.0), Modifiers::none());
    assert_eq!(o.painted_on(MOBILE).dragging, Some(CursorStyle::ClosedHand));
    assert_eq!(o.painted_on(PC).dragging, None);
    o.release_on(MOBILE, (middle.0, middle.1 + 100.0));

    // A handle asks for its cursor where it is.
    let corner = o.corner(0, (1.0, 1.0));
    let at = o.point_on(MOBILE, corner.0, corner.1);
    o.cx.simulate_mouse_move(at, None, Modifiers::none());
    let painted = o.painted_on(MOBILE);
    let cursor = o.cx.update(|window, _| {
        let under = painted.cursors.iter().rev();
        under
            .map(|(reach, cursor)| (reach.is_hovered(window), *cursor))
            .find(|(hovered, _)| *hovered)
    });
    assert_eq!(
        cursor.map(|(_, cursor)| cursor),
        Some(CursorStyle::ResizeUpLeftDownRight)
    );

    assert_eq!(o.painted_on(MOBILE).safe_areas.len(), 0);
    o.right_click_on(MOBILE, (540.0, 1850.0));
    tap(&mut o.cx, "down");
    tap(&mut o.cx, "enter");
    frames(&mut o.cx, 2);
    for canvas in StudioCanvas::ALL {
        let areas = o.painted_on(canvas).safe_areas;
        assert_eq!(areas.len(), 2, "{canvas:?}");
        let tall = areas[0][2].y - areas[0][0].y > areas[0][2].x - areas[0][0].x;
        assert_eq!(tall, canvas == MOBILE);
    }
}

#[test]
fn a_source_wider_than_the_mobile_canvas_is_resized_by_the_corner_shown() {
    let mut o = open();
    let wide = Transform {
        position: Vec2::new(0.0, 400.0),
        scale: Vec2::new(4.8, 4.8),
        ..Transform::IDENTITY
    };
    o.service
        .set_item_transforms(SCENE, &[(FIRST, wide)], None)
        .expect("a PC picture, 1920 wide");
    frames(&mut o.cx, 2);
    let pc = o.items_on(PC);
    o.click_on(MOBILE, (300.0, 700.0), Modifiers::none());

    // Every handle is inside the canvas, clear of its edge.
    let (start, end) = (
        o.point_on(MOBILE, 0.0, 0.0),
        o.point_on(MOBILE, 1080.0, 1920.0),
    );
    let handles = o.painted_on(MOBILE).handles;
    assert!(handles.len() >= 6, "{}", handles.len());
    for handle in handles {
        assert!(handle.left() >= start.x && handle.right() <= end.x);
    }

    // The bottom right corner, which is off the canvas, shown at its edge.
    let inset = 6.0 / o.zoom(MOBILE);
    let from = (1080.0 - inset, 1360.0);
    o.drag(from, (from.0 - 400.0, from.1 - 225.0), Modifiers::none());
    let width = f64::from(o.mobile(0).transform.scale.x) * 400.0;
    assert!((width - 1520.0).abs() < 20.0, "{width}");
    assert_eq!(o.items_on(PC), pc, "the PC picture is as it was");
}
