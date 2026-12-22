//! Snapping a box being moved or resized to the canvas and to the other
//! boxes (ADR-0029, decision 7).
//!
//! Only upright boxes snap: boxes whose frame turns by a multiple of 90
//! degrees, so that their edges are canvas lines. Each axis snaps on its
//! own, to the nearest line within reach.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::{PointF, RectF, Transform};

use super::edit::{resized, sized, Handle, MIN_SIDE};
use super::{bounding, Layout, Placed};

/// How close a line must come to snap, in screen pixels.
pub const SNAP_REACH: f64 = 8.0;

/// A line a box snapped to, drawn while dragging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// The vertical line at this canvas x.
    Vertical(f64),
    /// The horizontal line at this canvas y.
    Horizontal(f64),
}

/// The lines a box can snap to, on each axis.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Targets {
    xs: Vec<f64>,
    ys: Vec<f64>,
}

impl Targets {
    /// The edges and centre of a canvas of `canvas` pixels, and of every
    /// upright box in `layout` other than the item at `dragged` (a path),
    /// its members and the groups around it.
    #[must_use]
    pub fn new(canvas: Size, layout: &Layout, dragged: &[SceneItemId]) -> Self {
        Self::excluding(canvas, layout, &[dragged])
    }

    /// As [`Targets::new`], for several items dragged together, each
    /// named by its path (ADR-0272).
    #[must_use]
    pub fn excluding(canvas: Size, layout: &Layout, dragged: &[&[SceneItemId]]) -> Self {
        let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
        let mut targets = Self {
            xs: vec![0.0, width / 2.0, width],
            ys: vec![0.0, height / 2.0, height],
        };
        for placed in layout.items() {
            let related = dragged.iter().any(|dragged| {
                placed.path.starts_with(dragged) || dragged.starts_with(&placed.path)
            });
            if related {
                continue;
            }
            if let Some(rect) = upright(placed) {
                targets.xs.extend(lines(rect.x, rect.width));
                targets.ys.extend(lines(rect.y, rect.height));
            }
        }
        targets
    }

    /// These targets and the lines at `xs` and `ys`.
    #[must_use]
    pub fn with_lines(mut self, xs: &[f64], ys: &[f64]) -> Self {
        self.xs.extend_from_slice(xs);
        self.ys.extend_from_slice(ys);
        self
    }

    /// `rect`, moved, snapped: the shift to add to the move, and the lines
    /// it snapped to.
    #[must_use]
    pub fn snap_rect(&self, rect: RectF, reach: f64) -> (PointF, Vec<Guide>) {
        let mut shift = PointF::default();
        let mut guides = Vec::new();
        if let Some((by, line)) = nearest(&lines(rect.x, rect.width), &self.xs, reach) {
            shift.x = by;
            guides.push(Guide::Vertical(line));
        }
        if let Some((by, line)) = nearest(&lines(rect.y, rect.height), &self.ys, reach) {
            shift.y = by;
            guides.push(Guide::Horizontal(line));
        }
        (shift, guides)
    }

    /// [`resized`], with the edges that move snapped when the box is
    /// upright. A corner that keeps the aspect ratio snaps the edge that
    /// comes nearest; otherwise the pointer is moved onto the line.
    #[must_use]
    pub fn snap_resize(
        &self,
        placed: &Placed,
        handle: Handle,
        pointer: PointF,
        keep_aspect: bool,
        reach: f64,
    ) -> Option<(Transform, Vec<Guide>)> {
        let first = resized(placed, handle, pointer, keep_aspect)?;
        let unsnapped = Some((first, Vec::new()));
        let Some(after) = placed.with_transform(first) else {
            return unsnapped;
        };
        let Some(rect) = upright(&after) else {
            return unsnapped;
        };
        let (hx, hy) = handle.fractions();
        let fixed = after.point((1.0 - hx, 1.0 - hy));
        let x = moving_edge(rect.x, rect.width, fixed.x).and_then(|edge| {
            nearest(&[edge], &self.xs, reach).map(|(by, line)| (by, line, edge, fixed.x))
        });
        let y = moving_edge(rect.y, rect.height, fixed.y).and_then(|edge| {
            nearest(&[edge], &self.ys, reach).map(|(by, line)| (by, line, edge, fixed.y))
        });
        if keep_aspect && handle.is_corner() {
            let best = match (x, y) {
                (Some(x), Some(y)) if y.0.abs() < x.0.abs() => Some((y, Guide::Horizontal(y.1))),
                (Some(x), _) => Some((x, Guide::Vertical(x.1))),
                (None, Some(y)) => Some((y, Guide::Horizontal(y.1))),
                (None, None) => None,
            };
            let Some(((_, line, edge, fixed), guide)) = best else {
                return unsnapped;
            };
            let ratio = (line - fixed) / (edge - fixed);
            let size = (after.size.0 * ratio, after.size.1 * ratio);
            if !ratio.is_finite() || size.0 < MIN_SIDE || size.1 < MIN_SIDE {
                return unsnapped;
            }
            Some((sized(placed, size, handle), vec![guide]))
        } else {
            let mut moved = pointer;
            let mut guides = Vec::new();
            if let Some((by, line, ..)) = x {
                moved.x += by;
                guides.push(Guide::Vertical(line));
            }
            if let Some((by, line, ..)) = y {
                moved.y += by;
                guides.push(Guide::Horizontal(line));
            }
            if guides.is_empty() {
                return unsnapped;
            }
            Some((resized(placed, handle, moved, keep_aspect)?, guides))
        }
    }
}

/// The rectangle of `placed` on the canvas, when its box turns by a
/// multiple of 90 degrees.
#[must_use]
pub fn upright(placed: &Placed) -> Option<RectF> {
    let frame = placed.frame;
    let tolerance = 1e-9 * (frame.a.abs() + frame.b.abs() + frame.c.abs() + frame.d.abs());
    let level = frame.b.abs() <= tolerance && frame.c.abs() <= tolerance;
    let quarter = frame.a.abs() <= tolerance && frame.d.abs() <= tolerance;
    if level || quarter {
        bounding(placed.corners())
    } else {
        None
    }
}

/// The start, centre and end of a span.
fn lines(start: f64, length: f64) -> [f64; 3] {
    [start, start + length / 2.0, start + length]
}

/// The edge of the span `[start, start + length]` that moves when the
/// point `fixed` on its axis stays: the far one when `fixed` is on an
/// edge, none when it is between.
fn moving_edge(start: f64, length: f64, fixed: f64) -> Option<f64> {
    let tolerance = 1e-6 * length.max(1.0);
    if (fixed - start).abs() <= tolerance {
        Some(start + length)
    } else if (fixed - (start + length)).abs() <= tolerance {
        Some(start)
    } else {
        None
    }
}

/// The smallest shift within `reach` that puts one of `lines` on one of
/// `targets`, and the target it reaches.
fn nearest(lines: &[f64], targets: &[f64], reach: f64) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64)> = None;
    for line in lines {
        for target in targets {
            let shift = target - line;
            if shift.abs() <= reach && best.is_none_or(|(by, _)| shift.abs() < by.abs()) {
                best = Some((shift, *target));
            }
        }
    }
    best
}
