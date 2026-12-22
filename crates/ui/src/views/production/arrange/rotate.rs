//! Turning a box on the canvas by its rotation knob (ADR-0119).
//!
//! A selected, unlocked source or nested scene shows a knob beyond the
//! middle of its top edge; when that spot is off the canvas, where it
//! could be neither seen nor pressed, beyond the middle of its bottom
//! edge, and when that one is off the canvas too, inside the box below
//! its top edge. Dragging the knob turns the box about its
//! centre, which stays where it is; Shift turns it in steps of
//! [`ROTATE_STEP`] degrees. The angle is measured in the axes of the
//! item's parent, so a member of a turned or mirrored group follows the
//! pointer too. Groups have no knob.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::limits::MAX_ROTATION_DEG;
use openrecord_domain::scene::{Affine2, PointF, Transform, Vec2};

use super::edit::{narrow, position};
use super::{Layout, Placed, Shape};

/// How far the knob sits beyond the top edge, in screen pixels.
pub const KNOB_OFFSET: f64 = 20.0;
/// The step of a turn with Shift held, in degrees.
pub const ROTATE_STEP: f64 = 15.0;

/// Where a box's knob sits, `offset` canvas pixels from its edge, on a
/// canvas of `canvas` pixels: beyond `top`, the middle of its top edge,
/// away from `centre`; else beyond `bottom`, the middle of its bottom
/// edge; else inside the box, below `top`. Returns the edge point its
/// stem starts from and the knob. `None` when `top` and `centre` meet.
#[must_use]
pub fn knob_at(
    top: PointF,
    bottom: PointF,
    centre: PointF,
    offset: f64,
    canvas: Size,
) -> Option<(PointF, PointF)> {
    let (dx, dy) = (top.x - centre.x, top.y - centre.y);
    let length = dx.hypot(dy);
    if !(length > 0.0 && length.is_finite()) {
        return None;
    }
    let (ux, uy) = (dx / length * offset, dy / length * offset);
    let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
    let seen = |at: PointF| (0.0..=width).contains(&at.x) && (0.0..=height).contains(&at.y);
    let above = PointF::new(top.x + ux, top.y + uy);
    let below = PointF::new(bottom.x - ux, bottom.y - uy);
    Some(if seen(above) {
        (top, above)
    } else if seen(below) {
        (bottom, below)
    } else {
        (top, PointF::new(top.x - ux, top.y - uy))
    })
}

/// The knob of `placed` on a canvas of `canvas` pixels, `offset` canvas
/// pixels from its edge, and the edge point its stem starts from; `None`
/// for a group.
#[must_use]
pub fn knob(placed: &Placed, offset: f64, canvas: Size) -> Option<(PointF, PointF)> {
    if placed.shape != Shape::Box {
        return None;
    }
    knob_at(
        placed.point((0.5, 0.0)),
        placed.point((0.5, 1.0)),
        placed.point((0.5, 0.5)),
        offset,
        canvas,
    )
}

/// The front-most selected, unlocked box whose knob, `offset` canvas
/// pixels from its edge on a canvas of `canvas` pixels, is within
/// `reach` canvas pixels of `point`.
#[must_use]
pub fn knob_under(
    layout: &Layout,
    selected: &[SceneItemId],
    point: PointF,
    reach: f64,
    offset: f64,
    canvas: Size,
) -> Option<SceneItemId> {
    layout
        .items()
        .iter()
        .rev()
        .filter(|placed| selected.contains(&placed.id) && !placed.locked)
        .find(|placed| {
            knob(placed, offset, canvas)
                .is_some_and(|(_, at)| (at.x - point.x).hypot(at.y - point.y) <= reach)
        })
        .map(|placed| placed.id)
}

/// `placed` turned by the pointer's sweep about the box's centre, from
/// `from` to `to` on the canvas; with `step`, the new angle is rounded to
/// a multiple of it, so that 0, 90, 180 and -90 are stored exactly. The
/// angle stays within (-180, 180]. `None` for a group, when the parent
/// flattens the plane, or when the pointer is on the centre.
#[must_use]
pub fn rotated(placed: &Placed, from: PointF, to: PointF, step: Option<f64>) -> Option<Transform> {
    if placed.shape != Shape::Box {
        return None;
    }
    let to_parent = placed.parent.inverse()?;
    let centre = to_parent.apply(placed.point((0.5, 0.5)));
    let from = to_parent.apply(from);
    let to = to_parent.apply(to);
    let sweep = angle(centre, to)? - angle(centre, from)?;
    let current = f64::from(placed.transform.rotation_deg);
    let mut degrees = current + sweep;
    if let Some(step) = step.filter(|step| *step > 0.0) {
        degrees = (degrees / step).round() * step;
    } else if sweep == 0.0 {
        return Some(placed.transform);
    }
    let degrees = normalized(degrees);
    // The centre of the box, in its own units, from the point the
    // position pins.
    let half = (
        placed.size.0 / 2.0 - placed.anchor.0,
        placed.size.1 / 2.0 - placed.anchor.1,
    );
    let turned = Affine2::rotation_deg(degrees).apply(PointF::new(half.0, half.1));
    let mut transform = placed.transform;
    transform.rotation_deg = narrow(degrees) + 0.0;
    transform.position = Vec2::new(position(centre.x - turned.x), position(centre.y - turned.y));
    Some(transform)
}

/// The direction from `centre` to `point`, in degrees, clockwise on
/// screen; `None` when they meet.
fn angle(centre: PointF, point: PointF) -> Option<f64> {
    let (dx, dy) = (point.x - centre.x, point.y - centre.y);
    (dx.hypot(dy) > 1e-9).then(|| dy.atan2(dx).to_degrees())
}

/// `degrees` within (-180, 180], which the scene check always accepts.
fn normalized(degrees: f64) -> f64 {
    let turned = degrees.rem_euclid(360.0);
    let turned = if turned > 180.0 {
        turned - 360.0
    } else {
        turned
    };
    debug_assert!(turned.abs() <= f64::from(MAX_ROTATION_DEG));
    // `+ 0.0` keeps -0 out.
    turned + 0.0
}
