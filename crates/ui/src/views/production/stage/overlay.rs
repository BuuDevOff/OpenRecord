//! The overlay of a canvas (ADR-0029, ADR-0119, ADR-0419): the safe areas
//! when they are shown, the outlines, handles and rotation knobs of the selected
//! items and the guides of a snap, drawn over the preview, and the
//! pointer's presses, drags and right clicks, handed to the stage in
//! the pixels of that canvas. Each canvas of the stage has one.
//!
//! Outlines are drawn as paths, since a turned box is not an axis-aligned
//! quad. Moves and releases are taken at window level while a drag goes
//! on, so a drag that leaves the canvas still ends.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, point, quad, size, white, BorderStyle, Bounds, CursorStyle, DispatchPhase, Entity,
    Hitbox, HitboxBehavior, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, Pixels, Point, Styled, Window,
};
use openrecord_domain::canvas::Size as CanvasSize;
use openrecord_domain::scene::{PointF, RectF};
use openrecord_domain::studio::StudioCanvas;

use super::PreviewStage;
use crate::tokens::px;
use crate::views::production::arrange::{
    knob_at, shown_handles, Guide, Placed, Shape, KNOB_OFFSET, SNAP_REACH,
};

/// Side of a handle's square, in screen pixels.
const HANDLE_SIDE: f32 = 7.0;
/// How near the pointer must come to a handle to grab it, in screen
/// pixels.
const HANDLE_REACH: f64 = 6.0;
/// How far inside the canvas the handles of a box that reaches its edge or
/// goes beyond it are shown, in screen pixels: clear of the well's round
/// corners.
const HANDLE_INSET: f64 = 6.0;
/// Diameter of the rotation knob, in screen pixels.
const KNOB_SIDE: f32 = 9.0;
/// The cursor over the rotation knob and while turning.
const ROTATE_CURSOR: CursorStyle = CursorStyle::Crosshair;

/// The outline of one selected item.
#[derive(Debug, Clone)]
pub(super) struct Outline {
    corners: [PointF; 4],
    /// The item whose handles are shown; none for a group or a locked
    /// item.
    grips: Option<Placed>,
    /// The middles of its top and bottom edges and its centre, which
    /// place the rotation knob; none for a group or a locked item.
    knob: Option<[PointF; 3]>,
}

impl Outline {
    pub(super) fn of(placed: &Placed) -> Self {
        let arranged = placed.shape == Shape::Box && !placed.locked;
        let knob =
            arranged.then(|| [(0.5, 0.0), (0.5, 1.0), (0.5, 0.5)].map(|at| placed.point(at)));
        Self {
            corners: placed.corners(),
            grips: arranged.then(|| placed.clone()),
            knob,
        }
    }

    /// Its handles as they are shown on a canvas of `canvas` pixels, at
    /// `scale` screen pixels per canvas pixel, and the cursor of each.
    fn handles(&self, scale: f64, canvas: CanvasSize) -> Vec<(PointF, CursorStyle)> {
        let Some(placed) = &self.grips else {
            return Vec::new();
        };
        let center = placed.point((0.5, 0.5));
        let (inset, apart) = (HANDLE_INSET / scale, 2.0 * HANDLE_REACH / scale);
        shown_handles(placed, canvas, inset, apart)
            .into_iter()
            .map(|(handle, at)| (at, cursor_towards(center, placed.point(handle.fractions()))))
            .collect()
    }

    /// Where its knob is drawn on a canvas of `canvas` pixels, at
    /// `scale` screen pixels per canvas pixel, and the edge point its
    /// stem starts from.
    fn knob(&self, scale: f64, canvas: CanvasSize) -> Option<(PointF, PointF)> {
        let [top, bottom, centre] = self.knob?;
        knob_at(top, bottom, centre, KNOB_OFFSET / scale, canvas)
    }
}

/// What the overlay draws, and where its events go.
pub(super) struct Overlay {
    pub(super) stage: Entity<PreviewStage>,
    /// The canvas it is on.
    pub(super) on: StudioCanvas,
    /// Whether it is the one of two canvases being arranged.
    pub(super) active: bool,
    pub(super) outlines: Vec<Outline>,
    pub(super) guides: Vec<Guide>,
    /// The safe areas, when they are shown.
    pub(super) safe_areas: Vec<RectF>,
    /// Where the canvas was last drawn on screen, for the menu keys.
    pub(super) screen: Rc<Cell<Option<View>>>,
    /// The cursor while a drag goes on.
    pub(super) dragging: Option<CursorStyle>,
    /// Outlines and handle borders.
    pub(super) line: Hsla,
    /// Guides.
    pub(super) guide: Hsla,
    /// Safe areas.
    pub(super) safe: Hsla,
    /// What the last paint drew, for the tests.
    #[cfg(test)]
    pub(super) painted: Rc<std::cell::RefCell<Option<Painted>>>,
}

/// What one paint of the overlay draws, in window pixels, and where it
/// asks for which cursor.
#[derive(Debug, Clone, Default)]
pub(super) struct Painted {
    /// The safe areas' corners, clockwise from the top left.
    pub(super) safe_areas: Vec<[Point<Pixels>; 4]>,
    /// Each guide, from one edge of the canvas to the other.
    pub(super) guides: Vec<[Point<Pixels>; 2]>,
    /// The selected items' corners, clockwise from their top left.
    pub(super) outlines: Vec<[Point<Pixels>; 4]>,
    /// Each rotation knob's stem, from its edge to the knob's centre.
    pub(super) stems: Vec<[Point<Pixels>; 2]>,
    /// The rotation knobs.
    pub(super) knobs: Vec<Bounds<Pixels>>,
    /// The resize handles.
    pub(super) handles: Vec<Bounds<Pixels>>,
    /// Where a cursor is asked for: each handle's and each knob's reach,
    /// in the order asked, so that a later one wins where two overlap.
    pub(super) cursors: Vec<(Hitbox, CursorStyle)>,
    /// The cursor asked for over the whole window while a drag goes on.
    pub(super) dragging: Option<CursorStyle>,
}

/// The overlay element, filling the well inside its border.
pub(super) fn element(overlay: Overlay) -> impl IntoElement {
    canvas(
        move |bounds, window, _| overlay.prepare(bounds, window),
        |_, prepared, window, _| prepared.paint(window),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The map between the canvas and the screen: the canvas fitted in the
/// well from its top-left corner, as the preview draws it.
#[derive(Debug, Clone, Copy)]
pub(super) struct View {
    origin: Point<Pixels>,
    /// Screen pixels per canvas pixel.
    scale: f64,
}

impl View {
    fn new(bounds: Bounds<Pixels>, canvas: CanvasSize) -> Option<Self> {
        let x = f64::from(bounds.size.width.as_f32()) / f64::from(canvas.width.max(1));
        let y = f64::from(bounds.size.height.as_f32()) / f64::from(canvas.height.max(1));
        let scale = x.min(y);
        (scale > 0.0 && scale.is_finite()).then_some(Self {
            origin: bounds.origin,
            scale,
        })
    }

    /// Where the canvas point `at` is in the window. The scale comes from
    /// the measured well, so the offset is in logical pixels already, at
    /// every interface scale: GPUI's own `px`, not the tokens'.
    #[allow(clippy::cast_possible_truncation)] // screen coordinates fit in f32
    pub(super) fn screen(self, at: PointF) -> Point<Pixels> {
        point(
            self.origin.x + gpui::px((at.x * self.scale) as f32),
            self.origin.y + gpui::px((at.y * self.scale) as f32),
        )
    }

    fn canvas(self, at: Point<Pixels>) -> PointF {
        PointF::new(
            f64::from((at.x - self.origin.x).as_f32()) / self.scale,
            f64::from((at.y - self.origin.y).as_f32()) / self.scale,
        )
    }
}

/// A square of `side` screen pixels centred on `center`.
fn square(center: Point<Pixels>, side: f32) -> Bounds<Pixels> {
    let half = px(side / 2.0);
    Bounds::new(
        point(center.x - half, center.y - half),
        size(px(side), px(side)),
    )
}

/// The overlay after its layout: its hitbox, and what it paints.
pub(super) struct Prepared {
    overlay: Overlay,
    hitbox: Hitbox,
    view: Option<View>,
    painted: Painted,
}

impl Overlay {
    /// What the overlay paints through `view`, and the reach of each
    /// handle and knob with the cursor it shows. A knob comes after the
    /// handles, so that it wins where they overlap, as it does for a
    /// press; a later outline's handles win over an earlier one's.
    #[allow(clippy::cast_possible_truncation)] // a reach of a few pixels fits in f32
    fn plan(&self, view: View) -> (Painted, Vec<(Bounds<Pixels>, CursorStyle)>) {
        let canvas = self.on.stage();
        let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
        let mut painted = Painted {
            dragging: self.dragging,
            ..Painted::default()
        };
        for area in &self.safe_areas {
            painted.safe_areas.push(
                [
                    PointF::new(area.x, area.y),
                    PointF::new(area.x + area.width, area.y),
                    PointF::new(area.x + area.width, area.y + area.height),
                    PointF::new(area.x, area.y + area.height),
                ]
                .map(|corner| view.screen(corner)),
            );
        }
        for guide in &self.guides {
            let (from, to) = match *guide {
                Guide::Vertical(x) => (PointF::new(x, 0.0), PointF::new(x, height)),
                Guide::Horizontal(y) => (PointF::new(0.0, y), PointF::new(width, y)),
            };
            painted.guides.push([view.screen(from), view.screen(to)]);
        }
        let reach = (2.0 * HANDLE_REACH) as f32;
        let mut handle_reach = Vec::new();
        let mut knob_reach = Vec::new();
        for outline in &self.outlines {
            painted
                .outlines
                .push(outline.corners.map(|corner| view.screen(corner)));
            if let Some((edge, at)) = outline.knob(view.scale, canvas) {
                let center = view.screen(at);
                painted.stems.push([view.screen(edge), center]);
                painted.knobs.push(square(center, KNOB_SIDE));
                knob_reach.push((square(center, reach), ROTATE_CURSOR));
            }
            for (at, cursor) in outline.handles(view.scale, canvas) {
                let center = view.screen(at);
                painted.handles.push(square(center, HANDLE_SIDE));
                handle_reach.push((square(center, reach), cursor));
            }
        }
        handle_reach.extend(knob_reach);
        (painted, handle_reach)
    }

    /// Lay the overlay out in `bounds`: its hitbox, then one for the
    /// reach of each handle and knob, which GPUI matches against the
    /// pointer at every move, so the cursor follows it between paints.
    fn prepare(self, bounds: Bounds<Pixels>, window: &mut Window) -> Prepared {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let view = View::new(bounds, self.on.stage());
        let painted = view.map_or_else(Painted::default, |view| {
            let (mut painted, reach) = self.plan(view);
            painted.cursors = reach
                .into_iter()
                .map(|(bounds, cursor)| {
                    (window.insert_hitbox(bounds, HitboxBehavior::Normal), cursor)
                })
                .collect();
            painted
        });
        Prepared {
            overlay: self,
            hitbox,
            view,
            painted,
        }
    }
}

impl Prepared {
    fn paint(self, window: &mut Window) {
        let Self {
            overlay,
            hitbox,
            view,
            painted,
        } = self;
        let Some(view) = view else {
            return;
        };
        overlay.screen.set(Some(view));
        for corners in &painted.safe_areas {
            stroke(window, corners, true, overlay.safe);
        }
        for line in &painted.guides {
            stroke(window, line, false, overlay.guide);
        }
        for corners in &painted.outlines {
            stroke(window, corners, true, overlay.line);
        }
        for stem in &painted.stems {
            stroke(window, stem, false, overlay.line);
        }
        for knob in &painted.knobs {
            window.paint_quad(quad(
                *knob,
                px(KNOB_SIDE / 2.0),
                white(),
                px(1.0),
                overlay.line,
                BorderStyle::Solid,
            ));
        }
        for handle in &painted.handles {
            window.paint_quad(quad(
                *handle,
                px(1.5),
                white(),
                px(1.0),
                overlay.line,
                BorderStyle::Solid,
            ));
        }
        if let Some(cursor) = painted.dragging {
            window.set_window_cursor_style(cursor);
        } else {
            for (reach, cursor) in &painted.cursors {
                window.set_cursor_style(*cursor, reach);
            }
        }
        listen(&overlay.stage, overlay.on, view, hitbox, window);
        #[cfg(test)]
        overlay.painted.replace(Some(painted));
    }
}

/// Distances of a press, in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Reach {
    /// How near a handle or the knob must be.
    pub(super) handle: f64,
    /// How far inside the canvas the handles beyond its edge are shown.
    pub(super) inset: f64,
    /// How near a line must come to snap.
    pub(super) snap: f64,
    /// How far the knob sits beyond the top edge.
    pub(super) knob: f64,
}

/// Hand the pointer's presses and right clicks on the canvas `on` to the
/// stage, and its moves and release while a drag that began there goes on:
/// those are heard over the whole window, by the overlay of each canvas.
fn listen(
    stage: &Entity<PreviewStage>,
    on: StudioCanvas,
    view: View,
    hitbox: Hitbox,
    window: &mut Window,
) {
    let reach = HANDLE_REACH / view.scale;
    let snap = SNAP_REACH / view.scale;
    let knob = KNOB_OFFSET / view.scale;
    let menu_hitbox = hitbox.clone();
    let pressed = stage.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble
            || event.button != MouseButton::Left
            || !hitbox.is_hovered(window)
        {
            return;
        }
        let at = view.canvas(event.position);
        let modifiers = event.modifiers;
        pressed.update(cx, |stage, cx| {
            stage.press(
                on,
                at,
                modifiers,
                Reach {
                    handle: reach,
                    inset: HANDLE_INSET / view.scale,
                    snap,
                    knob,
                },
                window,
                cx,
            );
        });
        // The stage took the focus; the views around it would take it back.
        cx.stop_propagation();
    });
    let menu = stage.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble
            || event.button != MouseButton::Right
            || !menu_hitbox.is_hovered(window)
        {
            return;
        }
        let at = view.canvas(event.position);
        let position = event.position;
        menu.update(cx, |stage, cx| {
            stage.context_menu(on, at, position, window, cx);
        });
        cx.stop_propagation();
    });
    let moved = stage.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !moved.read(cx).dragging_on(on) {
            return;
        }
        let at = view.canvas(event.position);
        let shift = event.modifiers.shift;
        let held = event.pressed_button == Some(MouseButton::Left);
        moved.update(cx, |stage, cx| {
            if held {
                stage.drag_to(at, shift, window, cx);
            } else {
                stage.release(cx);
            }
        });
    });
    let released = stage.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase != DispatchPhase::Bubble
            || event.button != MouseButton::Left
            || !released.read(cx).dragging_on(on)
        {
            return;
        }
        released.update(cx, PreviewStage::release);
    });
}

/// A 1 px line through `points`, closed into a polygon when `closed`.
fn stroke(window: &mut Window, points: &[Point<Pixels>], closed: bool, color: Hsla) {
    let mut builder = PathBuilder::stroke(px(1.0));
    builder.add_polygon(points, closed);
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

/// The resize cursor for a handle at `at` on a box centred at `center`,
/// by the direction it points on screen.
pub(super) fn cursor_towards(center: PointF, at: PointF) -> CursorStyle {
    let degrees = (at.y - center.y)
        .atan2(at.x - center.x)
        .to_degrees()
        .rem_euclid(180.0);
    // Four sectors of 45 degrees, centred on 0, 45, 90 and 135; y points
    // down, so 45 degrees is down-right.
    match ((degrees + 22.5) / 45.0).floor() {
        sector if sector < 1.0 || sector >= 4.0 => CursorStyle::ResizeLeftRight,
        sector if sector < 2.0 => CursorStyle::ResizeUpLeftDownRight,
        sector if sector < 3.0 => CursorStyle::ResizeUpDown,
        _ => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The cursor while dragging as `action`.
pub(super) fn drag_cursor(
    placed: &Placed,
    action: crate::views::production::arrange::Action,
) -> CursorStyle {
    use crate::views::production::arrange::Action;
    match action {
        Action::Move => CursorStyle::ClosedHand,
        Action::Rotate => ROTATE_CURSOR,
        Action::Resize(handle) | Action::Crop(handle) => {
            cursor_towards(placed.point((0.5, 0.5)), placed.point(handle.fractions()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_show_the_cursor_of_their_direction() {
        let center = PointF::new(0.0, 0.0);
        let at = |x, y| cursor_towards(center, PointF::new(x, y));
        assert_eq!(at(10.0, 0.0), CursorStyle::ResizeLeftRight);
        assert_eq!(at(-10.0, 1.0), CursorStyle::ResizeLeftRight);
        assert_eq!(at(0.0, 10.0), CursorStyle::ResizeUpDown);
        assert_eq!(at(10.0, 10.0), CursorStyle::ResizeUpLeftDownRight);
        assert_eq!(at(-10.0, -10.0), CursorStyle::ResizeUpLeftDownRight);
        assert_eq!(at(10.0, -10.0), CursorStyle::ResizeUpRightDownLeft);
    }

    #[test]
    fn the_view_maps_the_canvas_into_the_well_and_back() {
        let bounds = Bounds::new(point(px(100.0), px(50.0)), size(px(960.0), px(541.0)));
        let view = View::new(bounds, CanvasSize::new(1920, 1080)).unwrap();
        assert!((view.scale - 0.5).abs() < 1e-9);
        let screen = view.screen(PointF::new(200.0, 100.0));
        assert_eq!(screen, point(px(200.0), px(100.0)));
        let back = view.canvas(screen);
        assert!((back.x - 200.0).abs() < 1e-6 && (back.y - 100.0).abs() < 1e-6);
    }
}
