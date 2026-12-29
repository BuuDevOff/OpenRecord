//! What the PC canvas's overlay paints (ADR-0029, ADR-0119), in the
//! headless Production window of `arrange_tests`: the outline, handles,
//! rotation knob and its stem of a selected item, the safe areas, the
//! guides of a snap, and the cursors over a knob, over a handle and
//! during a drag.
//!
//! The overlay records what its last paint drew, in window pixels, from
//! the bounds GPUI laid the PC canvas out at in the test window. The
//! cursors are read the way GPUI resolves them: the last cursor asked
//! for whose hitbox GPUI's own hit test finds under the pointer.

use gpui::{Bounds, CursorStyle, Modifiers, MouseButton, Pixels, Point};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::PointF;
use openrecord_domain::studio::StudioCanvas;

use super::arrange_tests::{frames, open, tap, Opened};
use super::overlay::Painted;
use crate::views::production::arrange::KNOB_OFFSET;
use crate::views::production::scenes::keys::MENU_KEYS;

/// The scene of `arrange_tests`.
const SCENE: SceneId = SceneId::from_raw(10);
/// A 400 x 200 colour at (100, 100).
const FIRST: SceneItemId = SceneItemId::from_raw(11);
/// How far a painted point may be from where it is expected, in window
/// pixels: both are rounded to f32 the same way.
const CLOSE: f32 = 0.01;

impl Opened {
    /// What the overlay painted last.
    fn painted(&mut self) -> Painted {
        let stage = self.stage();
        stage
            .read_with(&self.cx, |stage, _| {
                stage.surface(StudioCanvas::Pc).painted.borrow().clone()
            })
            .expect("the overlay painted")
    }

    /// The window point of the canvas point `(x, y)`, as the overlay last
    /// drew the PC canvas.
    fn at(&mut self, x: f64, y: f64) -> Point<Pixels> {
        let stage = self.stage();
        let view = stage
            .read_with(&self.cx, |stage, _| {
                stage.surface(StudioCanvas::Pc).screen.get()
            })
            .expect("the overlay drew the PC canvas");
        view.screen(PointF::new(x, y))
    }

    /// Screen pixels per canvas pixel.
    fn screen_scale(&mut self) -> f64 {
        let (origin, far) = (self.at(0.0, 0.0), self.at(1000.0, 0.0));
        f64::from((far.x - origin.x).as_f32()) / 1000.0
    }

    /// Move the pointer to `at` with no button held, then read the cursor
    /// GPUI would show there from the cursors the last paint asked for.
    fn cursor_at(&mut self, at: Point<Pixels>) -> Option<CursorStyle> {
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        let stage = self.stage();
        self.cx.update(|window, cx| {
            let painted = stage
                .read(cx)
                .surface(StudioCanvas::Pc)
                .painted
                .borrow()
                .clone()?;
            if let Some(cursor) = painted.dragging {
                return Some(cursor);
            }
            painted
                .cursors
                .iter()
                .rev()
                .find(|(reach, _)| reach.is_hovered(window))
                .map(|(_, cursor)| *cursor)
        })
    }

    fn show_safe_areas(&mut self) {
        self.select(&[]);
        self.focus_stage();
        tap(&mut self.cx, MENU_KEYS[0]);
        frames(&mut self.cx, 2);
        // The canvas menu's first entry: Show safe areas.
        tap(&mut self.cx, "down");
        tap(&mut self.cx, "enter");
        frames(&mut self.cx, 2);
        let rail = self.rail();
        assert!(rail.read_with(&self.cx, |rail, _| rail.safe_areas()));
    }
}

fn near(a: Point<Pixels>, b: Point<Pixels>) -> bool {
    (a.x - b.x).as_f32().abs() <= CLOSE && (a.y - b.y).as_f32().abs() <= CLOSE
}

fn centre(bounds: &Bounds<Pixels>) -> Point<Pixels> {
    bounds.center()
}

#[test]
fn the_canvas_is_drawn_inside_the_window_at_sixteen_by_nine() {
    let mut opened = open();
    let (origin, end) = (opened.at(0.0, 0.0), opened.at(1920.0, 1080.0));
    assert!(origin.x.as_f32() >= 0.0 && origin.y.as_f32() >= 0.0);
    assert!(end.x.as_f32() <= 1440.0 && end.y.as_f32() <= 900.0);
    let (width, height) = ((end.x - origin.x).as_f32(), (end.y - origin.y).as_f32());
    assert!(width > 100.0, "{width}");
    assert!(
        (width / height - 16.0 / 9.0).abs() < 0.01,
        "{width} x {height}"
    );
    // Nothing is selected and the safe areas are hidden: nothing is drawn.
    let painted = opened.painted();
    assert!(painted.outlines.is_empty() && painted.handles.is_empty());
    assert!(painted.knobs.is_empty() && painted.stems.is_empty());
    assert!(painted.safe_areas.is_empty() && painted.guides.is_empty());
    assert!(painted.cursors.is_empty() && painted.dragging.is_none());
}

#[test]
fn a_selected_box_has_its_outline_eight_handles_and_a_knob_on_a_stem() {
    let mut opened = open();
    opened.select(&[FIRST]);
    let painted = opened.painted();

    assert_eq!(painted.outlines.len(), 1);
    let corners = [
        (100.0, 100.0),
        (500.0, 100.0),
        (500.0, 300.0),
        (100.0, 300.0),
    ];
    for (drawn, (x, y)) in painted.outlines[0].iter().zip(corners) {
        assert!(near(*drawn, opened.at(x, y)), "{drawn:?} for ({x}, {y})");
    }

    assert_eq!(painted.handles.len(), 8);
    let handles = [
        (100.0, 100.0),
        (300.0, 100.0),
        (500.0, 100.0),
        (500.0, 200.0),
        (500.0, 300.0),
        (300.0, 300.0),
        (100.0, 300.0),
        (100.0, 200.0),
    ];
    for (x, y) in handles {
        let at = opened.at(x, y);
        let found = painted.handles.iter().find(|h| near(centre(h), at));
        let handle = found.unwrap_or_else(|| panic!("a handle at ({x}, {y})"));
        assert!((handle.size.width.as_f32() - 7.0).abs() < CLOSE);
        assert!((handle.size.height.as_f32() - 7.0).abs() < CLOSE);
    }

    // The knob sits KNOB_OFFSET screen pixels above the middle of the top
    // edge, whatever the scale, and its stem joins the two.
    let offset = KNOB_OFFSET / opened.screen_scale();
    let knob = opened.at(300.0, 100.0 - offset);
    let edge = opened.at(300.0, 100.0);
    assert!((edge.y - knob.y).as_f32() - 20.0 < 0.05);
    assert!((edge.y - knob.y).as_f32() - 20.0 > -0.05);
    assert_eq!(painted.stems.len(), 1);
    assert!(near(painted.stems[0][0], edge), "{:?}", painted.stems[0]);
    assert!(near(painted.stems[0][1], knob), "{:?}", painted.stems[0]);
    assert_eq!(painted.knobs.len(), 1);
    assert!(near(centre(&painted.knobs[0]), knob));
    assert!((painted.knobs[0].size.width.as_f32() - 9.0).abs() < CLOSE);
    // Every handle's and the knob's reach asks for a cursor.
    assert_eq!(painted.cursors.len(), 9);
}

#[test]
fn a_locked_item_is_outlined_without_handles_or_knob() {
    let mut opened = open();
    opened
        .service
        .set_item_locked(SCENE, FIRST, true)
        .expect("the item locks");
    opened.select(&[FIRST]);
    let painted = opened.painted();
    assert_eq!(painted.outlines.len(), 1);
    assert!(painted.handles.is_empty() && painted.knobs.is_empty());
    assert!(painted.stems.is_empty() && painted.cursors.is_empty());
}

#[test]
fn the_safe_areas_are_two_centred_rectangles_while_shown() {
    let mut opened = open();
    assert_eq!(
        opened.painted().safe_areas,
        Vec::<[Point<Pixels>; 4]>::new()
    );
    opened.show_safe_areas();
    let painted = opened.painted();
    assert_eq!(painted.safe_areas.len(), 2);
    // Action safe keeps 93 %, title safe 90 %, of a 1920 x 1080 canvas.
    let rects = [(67.2, 37.8, 1852.8, 1042.2), (96.0, 54.0, 1824.0, 1026.0)];
    for (drawn, (left, top, right, bottom)) in painted.safe_areas.iter().zip(rects) {
        let expected = [(left, top), (right, top), (right, bottom), (left, bottom)];
        for (corner, (x, y)) in drawn.iter().zip(expected) {
            assert!(near(*corner, opened.at(x, y)), "{corner:?} for ({x}, {y})");
        }
    }
}

#[test]
fn the_knob_shows_the_crosshair_and_each_handle_its_resize_cursor() {
    let mut opened = open();
    opened.select(&[FIRST]);
    let painted = opened.painted();
    let knob = centre(&painted.knobs[0]);
    assert_eq!(opened.cursor_at(knob), Some(CursorStyle::Crosshair));

    let corner = opened.at(100.0, 100.0);
    assert_eq!(
        opened.cursor_at(corner),
        Some(CursorStyle::ResizeUpLeftDownRight)
    );
    let right = opened.at(500.0, 200.0);
    assert_eq!(opened.cursor_at(right), Some(CursorStyle::ResizeLeftRight));
    let bottom = opened.at(300.0, 300.0);
    assert_eq!(opened.cursor_at(bottom), Some(CursorStyle::ResizeUpDown));
    let top_right = opened.at(500.0, 100.0);
    assert_eq!(
        opened.cursor_at(top_right),
        Some(CursorStyle::ResizeUpRightDownLeft)
    );
    // Inside the box, away from every handle, the overlay asks for none.
    let inside = opened.at(250.0, 180.0);
    assert_eq!(opened.cursor_at(inside), None);
    // Back on the knob, with no paint in between: GPUI's hit test alone
    // gives the crosshair again.
    assert_eq!(opened.cursor_at(knob), Some(CursorStyle::Crosshair));
}

#[test]
fn a_turn_keeps_the_crosshair_over_the_window_until_released() {
    let mut opened = open();
    opened.select(&[FIRST]);
    let knob = centre(&opened.painted().knobs[0]);
    opened
        .cx
        .simulate_mouse_down(knob, MouseButton::Left, Modifiers::none());
    frames(&mut opened.cx, 2);
    assert_eq!(opened.painted().dragging, Some(CursorStyle::Crosshair));
    let away = opened.at(1500.0, 900.0);
    opened
        .cx
        .simulate_mouse_move(away, Some(MouseButton::Left), Modifiers::none());
    frames(&mut opened.cx, 2);
    assert_eq!(opened.painted().dragging, Some(CursorStyle::Crosshair));
    opened
        .cx
        .simulate_mouse_up(away, MouseButton::Left, Modifiers::none());
    frames(&mut opened.cx, 2);
    assert_eq!(opened.painted().dragging, None);
}

#[test]
fn a_move_that_snaps_to_the_centre_draws_its_guide_across_the_canvas() {
    let mut opened = open();
    opened.select(&[FIRST]);
    let grab = opened.at(300.0, 200.0);
    opened
        .cx
        .simulate_mouse_down(grab, MouseButton::Left, Modifiers::none());
    frames(&mut opened.cx, 1);
    assert_eq!(opened.painted().dragging, Some(CursorStyle::ClosedHand));
    // FIRST's centre from 300 to 958.5, within reach of the canvas's
    // centre line at 960.
    let to = opened.at(958.5, 200.0);
    opened
        .cx
        .simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    frames(&mut opened.cx, 2);
    let painted = opened.painted();
    let (top, bottom) = (opened.at(960.0, 0.0), opened.at(960.0, 1080.0));
    assert!(
        painted
            .guides
            .iter()
            .any(|[from, to]| near(*from, top) && near(*to, bottom)),
        "{:?}",
        painted.guides
    );
    opened
        .cx
        .simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    frames(&mut opened.cx, 2);
    assert_eq!(opened.position(FIRST), (760.0, 100.0));
    assert_eq!(opened.painted().guides, Vec::<[Point<Pixels>; 2]>::new());
}
