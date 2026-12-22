//! Transforms for the values typed into the transform editor (TASK.md
//! 5.4, ADR-0272).
//!
//! A typed size, alignment or bounds changes the item about its
//! position: the point its alignment pins stays where it is, as the
//! scene model places items. Every result stays within what the scene
//! check accepts.

use openrecord_domain::scene::limits::{MAX_EDGE, MAX_SCALE};
use openrecord_domain::scene::{Alignment, Bounds, BoundsFit, PointF, Transform, Vec2};

use super::edit::{narrow, position, unbounded};
use super::{drawn, extent, Placed, Shape};

/// How large `placed` is drawn in its parent's units: its box, scaled by
/// the group's own scale for a group.
#[must_use]
pub fn drawn_size(placed: &Placed) -> (f64, f64) {
    match placed.shape {
        Shape::Box => placed.size,
        Shape::Group => (
            placed.size.0 * f64::from(placed.transform.scale.x).abs(),
            placed.size.1 * f64::from(placed.transform.scale.y).abs(),
        ),
    }
}

/// `placed` drawn `width` wide or `height` high in its parent's units,
/// whichever is given, by its scale, which keeps its sign; its position
/// stays. `None` for a size that is not positive, for an item whose
/// bounds set its size (their own size is changed instead), and when the
/// scale would pass what the scene accepts.
#[must_use]
pub fn sized_to(placed: &Placed, width: Option<f64>, height: Option<f64>) -> Option<Transform> {
    if placed.transform.bounds.is_some() {
        return None;
    }
    let (now_width, now_height) = drawn_size(placed);
    let factor = |wanted: Option<f64>, now: f64, scale: f32| -> Option<f32> {
        let Some(wanted) = wanted else {
            return Some(scale);
        };
        if !(wanted.is_finite() && wanted > 0.0 && now > 0.0) {
            return None;
        }
        let magnitude = f64::from(scale).abs() * wanted / now;
        if magnitude > f64::from(MAX_SCALE) || narrow(magnitude) <= 0.0 {
            return None;
        }
        let magnitude = narrow(magnitude);
        Some(if scale < 0.0 { -magnitude } else { magnitude })
    };
    let mut transform = placed.transform;
    transform.scale = Vec2::new(
        factor(width, now_width, transform.scale.x)?,
        factor(height, now_height, transform.scale.y)?,
    );
    Some(transform)
}

/// `placed` with its position pinned by `alignment`, its box left where
/// it is. `None` for a group, whose position is the origin of its axes.
#[must_use]
pub fn realigned(placed: &Placed, alignment: Alignment) -> Option<Transform> {
    let content = placed.content?;
    let mut transform = placed.transform;
    transform.alignment = alignment;
    let (_, anchor) = drawn(&transform, extent(content.cropped));
    let point = placed.frame.apply(PointF::new(anchor.0, anchor.1));
    let local = placed.parent.inverse()?.apply(point);
    transform.position = Vec2::new(position(local.x), position(local.y));
    Some(transform)
}

/// `placed` with its content fitted into bounds as `fit` says, or with
/// no bounds for `None`, drawn as near as it can be to where it is. New
/// bounds take the size of its box and centre the content in it; bounds
/// taken away leave the scale that drew the content the same. `None` for
/// a group, and when no bounds would need a scale larger than the scene
/// accepts.
#[must_use]
pub fn bounded(placed: &Placed, fit: Option<BoundsFit>) -> Option<Transform> {
    if placed.shape != Shape::Box {
        return None;
    }
    let mut transform = placed.transform;
    match (transform.bounds.as_mut(), fit) {
        (None, None) => {}
        (Some(_), None) => return unbounded(placed).map(|plain| plain.transform),
        (Some(bounds), Some(fit)) => bounds.fit = fit,
        (None, Some(fit)) => {
            let edge = f64::from(MAX_EDGE);
            transform.bounds = Some(Bounds {
                size: Vec2::new(
                    narrow(placed.size.0.clamp(1.0, edge)),
                    narrow(placed.size.1.clamp(1.0, edge)),
                ),
                fit,
                align: Alignment::Center,
            });
        }
    }
    Some(transform)
}

/// `transform` with bounds `width` wide or `height` high, whichever is
/// given, within what the scene accepts. `None` without bounds or for a
/// size that is not positive.
#[must_use]
pub fn bounds_sized(
    transform: Transform,
    width: Option<f64>,
    height: Option<f64>,
) -> Option<Transform> {
    let mut transform = transform;
    let bounds = transform.bounds.as_mut()?;
    let edge = f64::from(MAX_EDGE);
    let side = |wanted: Option<f64>, now: f32| -> Option<f32> {
        match wanted {
            None => Some(now),
            Some(wanted) if wanted.is_finite() && wanted >= 1.0 => Some(narrow(wanted.min(edge))),
            Some(_) => None,
        }
    };
    bounds.size = Vec2::new(side(width, bounds.size.x)?, side(height, bounds.size.y)?);
    Some(transform)
}
