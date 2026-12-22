//! The PC canvas's overlay (ADR-0029, ADR-0119): the safe areas when they
//! are shown, the outlines, handles and rotation knobs of the selected
//! items and the guides of a snap, drawn over the preview, and the
//! pointer's presses, drags and right clicks, handed to the stage in
//! canvas pixels.
//!
//! Outlines are drawn as paths, since a turned box is not an axis-aligned
//! quad. Moves and releases are taken at window level while a drag goes
//! on, so a drag that leaves the canvas still ends.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, point, quad, size, white, App, BorderStyle, Bounds, CursorStyle, DispatchPhase, Entity,
    Hitbox, HitboxBehavior, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, Pixels, Point, Styled, Window,
};
use openrecord_domain::canvas::Size as CanvasSize;
use openrecord_domain::scene::{PointF, RectF};

use super::PreviewStage;
use crate::tokens::px;
use crate::views::production::arrange::{
    knob_at, Guide, Handle, Placed, Shape, KNOB_OFFSET, SNAP_REACH,
};

/// Side of a handle's square, in screen pixels.
const HANDLE_SIDE: f32 = 7.0;
/// How near the pointer must come to a handle to grab it, in screen
/// pixels.
const HANDLE_REACH: f64 = 6.0;
/// Diameter of the rotation knob, in screen pixels.
const KNOB_SIDE: f32 = 9.0;
/// The cursor over the rotation knob and while turning.
const ROTATE_CURSOR: CursorStyle = CursorStyle::Crosshair;

/// The outline of one selected item.
#[derive(Debug, Clone)]
pub(super) struct Outline {
    corners: [PointF; 4],
    /// Its handles and the cursor each shows; none for a group or a
    /// locked item.
    handles: Vec<(PointF, CursorStyle)>,
    /// The middles of its top and bottom edges and its centre, which
    /// place the rotation knob; none for a group or a locked item.
    knob: Option<[PointF; 3]>,
}

impl Outline {
    pub(super) fn of(placed: &Placed) -> Self {
        let handles = if placed.shape == Shape::Box && !placed.locked {
            let center = placed.point((0.5, 0.5));
            Handle::ALL
                .iter()
                .map(|handle| {
                    let at = placed.point(handle.fractions());
                    (at, cursor_towards(center, at))
                })
                .collect()
        } else {
            Vec::new()
        };
        let knob = (placed.shape == Shape::Box && !placed.locked)
            .then(|| [(0.5, 0.0), (0.5, 1.0), (0.5, 0.5)].map(|at| placed.point(at)));
        Self {
            corners: placed.corners(),
            handles,
            knob,
        }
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
    pub(super) canvas: CanvasSize,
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
}

/// The overlay element, filling the well inside its border.
pub(super) fn element(overlay: Overlay) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, cx| overlay.paint(bounds, &hitbox, window, cx),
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

    #[allow(clippy::cast_possible_truncation)] // screen coordinates fit in f32
    pub(super) fn screen(self, at: PointF) -> Point<Pixels> {
        point(
            self.origin.x + px((at.x * self.scale) as f32),
            self.origin.y + px((at.y * self.scale) as f32),
        )
    }

    fn canvas(self, at: Point<Pixels>) -> PointF {
        PointF::new(
            f64::from((at.x - self.origin.x).as_f32()) / self.scale,
            f64::from((at.y - self.origin.y).as_f32()) / self.scale,
        )
    }
}

impl Overlay {
    fn paint(self, bounds: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window, _: &mut App) {
        let Some(view) = View::new(bounds, self.canvas) else {
            return;
        };
        self.screen.set(Some(view));
        let (width, height) = (f64::from(self.canvas.width), f64::from(self.canvas.height));
        for area in &self.safe_areas {
            let corners = [
                PointF::new(area.x, area.y),
                PointF::new(area.x + area.width, area.y),
                PointF::new(area.x + area.width, area.y + area.height),
                PointF::new(area.x, area.y + area.height),
            ];
            stroke(
                window,
                &corners.map(|corner| view.screen(corner)),
                true,
                self.safe,
            );
        }
        for guide in &self.guides {
            let (from, to) = match *guide {
                Guide::Vertical(x) => (PointF::new(x, 0.0), PointF::new(x, height)),
                Guide::Horizontal(y) => (PointF::new(0.0, y), PointF::new(width, y)),
            };
            stroke(
                window,
                &[view.screen(from), view.screen(to)],
                false,
                self.guide,
            );
        }
        for outline in &self.outlines {
            stroke(
                window,
                &outline.corners.map(|corner| view.screen(corner)),
                true,
                self.line,
            );
            if let Some((edge, at)) = outline.knob(view.scale, self.canvas) {
                stroke(
                    window,
                    &[view.screen(edge), view.screen(at)],
                    false,
                    self.line,
                );
                let center = view.screen(at);
                let half = px(KNOB_SIDE / 2.0);
                window.paint_quad(quad(
                    Bounds::new(
                        point(center.x - half, center.y - half),
                        size(px(KNOB_SIDE), px(KNOB_SIDE)),
                    ),
                    half,
                    white(),
                    px(1.0),
                    self.line,
                    BorderStyle::Solid,
                ));
            }
            for (at, _) in &outline.handles {
                let center = view.screen(*at);
                let half = px(HANDLE_SIDE / 2.0);
                window.paint_quad(quad(
                    Bounds::new(
                        point(center.x - half, center.y - half),
                        size(px(HANDLE_SIDE), px(HANDLE_SIDE)),
                    ),
                    px(1.5),
                    white(),
                    px(1.0),
                    self.line,
                    BorderStyle::Solid,
                ));
            }
        }
        if let Some(cursor) = self.dragging {
            window.set_window_cursor_style(cursor);
        } else if hitbox.is_hovered(window) {
            let mouse = view.canvas(window.mouse_position());
            let reach = HANDLE_REACH / view.scale;
            let near = |at: &PointF| (at.x - mouse.x).hypot(at.y - mouse.y) <= reach;
            let on_knob = self
                .outlines
                .iter()
                .filter_map(|outline| outline.knob(view.scale, self.canvas))
                .any(|(_, at)| near(&at));
            let over = self
                .outlines
                .iter()
                .rev()
                .flat_map(|outline| outline.handles.iter())
                .find(|(at, _)| near(at))
                .map(|(_, cursor)| *cursor);
            if let Some(cursor) = on_knob.then_some(ROTATE_CURSOR).or(over) {
                window.set_cursor_style(cursor, hitbox);
            }
        }
        listen(&self.stage, view, hitbox.clone(), window);
    }
}

/// Distances of a press, in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Reach {
    /// How near a handle or the knob must be.
    pub(super) handle: f64,
    /// How near a line must come to snap.
    pub(super) snap: f64,
    /// How far the knob sits beyond the top edge.
    pub(super) knob: f64,
}

/// Hand the pointer's presses, drags, releases and right clicks to the
/// stage.
fn listen(stage: &Entity<PreviewStage>, view: View, hitbox: Hitbox, window: &mut Window) {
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
                at,
                modifiers,
                Reach {
                    handle: reach,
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
        menu.update(cx, |stage, cx| stage.context_menu(at, position, window, cx));
        cx.stop_propagation();
    });
    let moved = stage.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !moved.read(cx).dragging() {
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
            || !released.read(cx).dragging()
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
