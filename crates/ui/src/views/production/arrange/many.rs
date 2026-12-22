//! Several selected items moved, resized and aligned together (TASK.md
//! 5.4, ADR-0272).
//!
//! The items a selection acts on are the selected items that are laid
//! out (shown, and of a known size), each once: an item inside a selected
//! group goes with its group. Their *extent* is the smallest canvas
//! rectangle around all their boxes. Locked items count in the extent but
//! are never changed. Every function returns the new transforms for
//! `SceneService::set_item_transforms`, which makes them one undo step.

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::limits::MAX_SCALE;
use openrecord_domain::scene::{PointF, RectF, Transform, Vec2};

use super::edit::{moved, narrow, sized, Handle};
use super::safe::safe_lines;
use super::snap::{Guide, Targets};
use super::{bounding, Layout, Placed, Shape};

/// The selected items of `layout` a selection acts on, back to front:
/// laid out, each once, and not inside another selected item.
#[must_use]
pub fn chosen<'a>(layout: &'a Layout, selected: &[SceneItemId]) -> Vec<&'a Placed> {
    layout
        .items()
        .iter()
        .filter(|placed| selected.contains(&placed.id))
        .filter(|placed| {
            let ancestors = &placed.path[..placed.path.len().saturating_sub(1)];
            !ancestors.iter().any(|id| selected.contains(id))
        })
        .collect()
}

/// The smallest canvas rectangle around the boxes of `items`; `None`
/// when there are none.
#[must_use]
pub fn extent_of(items: &[&Placed]) -> Option<RectF> {
    bounding(items.iter().flat_map(|placed| placed.corners()))
}

/// The unlocked `items`, each moved by `delta` canvas pixels.
#[must_use]
pub fn shifted(items: &[&Placed], delta: PointF) -> Vec<(SceneItemId, Transform)> {
    items
        .iter()
        .filter(|placed| !placed.locked)
        .map(|placed| (placed.id, moved(placed, delta)))
        .collect()
}

/// An edge or a centre line that items are aligned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    /// The left edges.
    Left,
    /// The vertical centre lines.
    Center,
    /// The right edges.
    Right,
    /// The top edges.
    Top,
    /// The horizontal centre lines.
    Middle,
    /// The bottom edges.
    Bottom,
}

impl Align {
    /// Every alignment, horizontal ones first.
    pub const ALL: [Self; 6] = [
        Self::Left,
        Self::Center,
        Self::Right,
        Self::Top,
        Self::Middle,
        Self::Bottom,
    ];

    /// How far `rect` must move along its axis for its line to lie on the
    /// line of `to`: `(dx, dy)`, one of them zero.
    fn shift(self, rect: RectF, to: RectF) -> (f64, f64) {
        let along = |start: f64, length: f64, fraction: f64| start + length * fraction;
        match self {
            Self::Left | Self::Center | Self::Right => {
                let fraction = self.fraction();
                let dx = along(to.x, to.width, fraction) - along(rect.x, rect.width, fraction);
                (dx, 0.0)
            }
            Self::Top | Self::Middle | Self::Bottom => {
                let fraction = self.fraction();
                let dy = along(to.y, to.height, fraction) - along(rect.y, rect.height, fraction);
                (0.0, dy)
            }
        }
    }

    fn fraction(self) -> f64 {
        match self {
            Self::Left | Self::Top => 0.0,
            Self::Center | Self::Middle => 0.5,
            Self::Right | Self::Bottom => 1.0,
        }
    }
}

/// What `items` are aligned to: the extent of several, or the canvas of
/// `canvas` pixels for one.
#[must_use]
pub fn align_target(items: &[&Placed], canvas: Size) -> Option<RectF> {
    if items.len() > 1 {
        extent_of(items)
    } else {
        Some(RectF::new(
            0.0,
            0.0,
            f64::from(canvas.width),
            f64::from(canvas.height),
        ))
    }
}

/// The unlocked `items` moved so that the line `align` names of each
/// one's own rectangle lies on that line of `to`. Items already there
/// are left out.
#[must_use]
pub fn aligned(items: &[&Placed], align: Align, to: RectF) -> Vec<(SceneItemId, Transform)> {
    items
        .iter()
        .filter(|placed| !placed.locked)
        .filter_map(|placed| {
            let rect = bounding(placed.corners())?;
            let (dx, dy) = align.shift(rect, to);
            (dx != 0.0 || dy != 0.0).then(|| (placed.id, moved(placed, PointF::new(dx, dy))))
        })
        .collect()
}

/// The unlocked `items` resized and moved as if their extent `from` were
/// stretched onto `to`: each one's box is scaled along its own axes by
/// the factors from `from` to `to`, and its centre keeps its place
/// relative to the extent. A turned item keeps its turn, so a stretch
/// that is not the same on both axes scales it along its own axes.
/// Nothing when either rectangle has no area.
#[must_use]
pub fn rescaled(items: &[&Placed], from: RectF, to: RectF) -> Vec<(SceneItemId, Transform)> {
    let usable = |rect: RectF| rect.width > 0.0 && rect.height > 0.0;
    if !usable(from) || !usable(to) {
        return Vec::new();
    }
    let (kx, ky) = (to.width / from.width, to.height / from.height);
    items
        .iter()
        .filter(|placed| !placed.locked)
        .filter_map(|placed| {
            let resized = match placed.shape {
                Shape::Box => sized(
                    placed,
                    (placed.size.0 * kx, placed.size.1 * ky),
                    Handle::ALL[0],
                ),
                Shape::Group => {
                    let mut transform = placed.transform;
                    transform.scale =
                        Vec2::new(scaled(transform.scale.x, kx), scaled(transform.scale.y, ky));
                    transform
                }
            };
            let after = placed.with_transform(resized)?;
            let before = placed.point((0.5, 0.5));
            let now = after.point((0.5, 0.5));
            let wanted = PointF::new(
                to.x + (before.x - from.x) * kx,
                to.y + (before.y - from.y) * ky,
            );
            let transform = moved(&after, PointF::new(wanted.x - now.x, wanted.y - now.y));
            Some((placed.id, transform))
        })
        .collect()
}

/// `scale` times `factor`, within what the scene check accepts, keeping
/// its sign.
fn scaled(scale: f32, factor: f64) -> f32 {
    let limit = f64::from(MAX_SCALE);
    let magnitude = (f64::from(scale).abs() * factor).clamp(1e-6, limit);
    let value = narrow(magnitude);
    if scale < 0.0 {
        -value
    } else {
        value
    }
}

/// A drag that moves several items together, snapping their extent to
/// the canvas and to the boxes that are not dragged.
#[derive(Debug, Clone, PartialEq)]
pub struct Herd {
    /// The unlocked items, as they were laid out when the press came.
    starts: Vec<Placed>,
    /// The extent of the items when the press came.
    extent: Option<RectF>,
    /// Where the press came, on the canvas.
    from: PointF,
    targets: Targets,
}

impl Herd {
    /// A drag of the items of `layout` that `selected` acts on, from the
    /// press at `from` on a canvas of `canvas` pixels. `None` when fewer
    /// than two of them can move.
    #[must_use]
    pub fn new(
        layout: &Layout,
        selected: &[SceneItemId],
        from: PointF,
        canvas: Size,
    ) -> Option<Self> {
        let items = chosen(layout, selected);
        let starts: Vec<Placed> = items
            .iter()
            .filter(|placed| !placed.locked)
            .map(|placed| (*placed).clone())
            .collect();
        if starts.len() < 2 {
            return None;
        }
        let paths: Vec<&[SceneItemId]> = items.iter().map(|placed| &placed.path[..]).collect();
        let moving: Vec<&Placed> = starts.iter().collect();
        Some(Self {
            extent: extent_of(&moving),
            targets: Targets::excluding(canvas, layout, &paths),
            starts,
            from,
        })
    }

    /// This drag, snapping also to the edges of the safe areas of a
    /// canvas of `canvas` pixels.
    #[must_use]
    pub fn with_safe_areas(mut self, canvas: Size) -> Self {
        let (xs, ys) = safe_lines(canvas);
        self.targets = self.targets.with_lines(&xs, &ys);
        self
    }

    /// The items' transforms with the pointer at `to`, and the lines their
    /// extent snapped to; `reach` is how near a line must be to snap, in
    /// canvas pixels.
    #[must_use]
    pub fn to(&self, to: PointF, reach: f64) -> (Vec<(SceneItemId, Transform)>, Vec<Guide>) {
        let mut delta = PointF::new(to.x - self.from.x, to.y - self.from.y);
        let mut guides = Vec::new();
        if let Some(rect) = self.extent {
            let moved = RectF::new(rect.x + delta.x, rect.y + delta.y, rect.width, rect.height);
            let (shift, snapped) = self.targets.snap_rect(moved, reach);
            delta.x += shift.x;
            delta.y += shift.y;
            guides = snapped;
        }
        let items: Vec<&Placed> = self.starts.iter().collect();
        (shifted(&items, delta), guides)
    }
}
