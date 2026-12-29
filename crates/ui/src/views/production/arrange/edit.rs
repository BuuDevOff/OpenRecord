//! New transforms for an item moved, resized, cropped or placed on the
//! canvas (ADR-0029, decisions 4 to 6 and 9).
//!
//! Every result stays within what the scene check accepts
//! (`openrecord_domain::scene::limits`): positions, scales, bounds and
//! crops are clamped, so a drag never makes an edit the service refuses.

use openrecord_domain::canvas::Size;
use openrecord_domain::scene::limits::{MAX_EDGE, MAX_POSITION, MAX_SCALE};
use openrecord_domain::scene::{Affine2, Alignment, Bounds, BoundsFit, PointF, Transform, Vec2};

use super::{drawn, extent, Placed, Shape};

/// The shortest side a resize leaves, in the box's units.
pub const MIN_SIDE: f64 = 1.0;

/// Where a handle sits along one side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The left or top edge.
    Start,
    /// Halfway.
    Middle,
    /// The right or bottom edge.
    End,
}

impl Side {
    fn fraction(self) -> f64 {
        match self {
            Self::Start => 0.0,
            Self::Middle => 0.5,
            Self::End => 1.0,
        }
    }
}

/// One of the eight handles on a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Handle {
    x: Side,
    y: Side,
}

impl Handle {
    /// The eight handles, clockwise from the top-left corner.
    pub const ALL: [Self; 8] = [
        Self::at(Side::Start, Side::Start),
        Self::at(Side::Middle, Side::Start),
        Self::at(Side::End, Side::Start),
        Self::at(Side::End, Side::Middle),
        Self::at(Side::End, Side::End),
        Self::at(Side::Middle, Side::End),
        Self::at(Side::Start, Side::End),
        Self::at(Side::Start, Side::Middle),
    ];

    const fn at(x: Side, y: Side) -> Self {
        Self { x, y }
    }

    /// The handle at `x` along the width and `y` along the height; `None`
    /// for the centre, which has none.
    #[cfg(test)]
    pub fn new(x: Side, y: Side) -> Option<Self> {
        (x != Side::Middle || y != Side::Middle).then_some(Self { x, y })
    }

    /// Where it sits, as fractions of the box's width and height.
    #[must_use]
    pub fn fractions(self) -> (f64, f64) {
        (self.x.fraction(), self.y.fraction())
    }

    /// Whether it is on a corner.
    #[must_use]
    pub fn is_corner(self) -> bool {
        self.x != Side::Middle && self.y != Side::Middle
    }

    /// Where the opposite handle sits, as fractions.
    fn opposite(self) -> (f64, f64) {
        let (x, y) = self.fractions();
        (1.0 - x, 1.0 - y)
    }
}

/// The handle of `placed` nearest to `point`, if one is within `reach`
/// canvas pixels. Groups have none.
#[must_use]
pub fn handle_at(placed: &Placed, point: PointF, reach: f64) -> Option<Handle> {
    if placed.shape != Shape::Box {
        return None;
    }
    Handle::ALL
        .into_iter()
        .map(|handle| {
            let at = placed.point(handle.fractions());
            (handle, (at.x - point.x).hypot(at.y - point.y))
        })
        .filter(|(_, distance)| *distance <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(handle, _)| handle)
}

/// The handles of `placed` as they are shown on a canvas of `canvas`
/// pixels, and where. One beyond the canvas, or on its very edge, is
/// brought `inset` canvas pixels inside it, so that a box larger than the
/// canvas can still be resized by hand; it is left out where another
/// handle is within `apart` of it, a corner staying before a side. Groups
/// have none, and a box that does not meet the canvas keeps its handles
/// where they are.
#[must_use]
pub fn shown_handles(
    placed: &Placed,
    canvas: Size,
    inset: f64,
    apart: f64,
) -> Vec<(Handle, PointF)> {
    if placed.shape != Shape::Box {
        return Vec::new();
    }
    let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
    let corners = placed.corners();
    let beyond = |all: &dyn Fn(&PointF) -> bool| corners.iter().all(all);
    let off = beyond(&|at| at.x <= 0.0)
        || beyond(&|at| at.x >= width)
        || beyond(&|at| at.y <= 0.0)
        || beyond(&|at| at.y >= height);
    let inside = |at: f64, length: f64| at.min(length - inset).max(inset);
    let mut shown: Vec<(Handle, PointF)> = Vec::new();
    let mut brought = Vec::new();
    for handle in Handle::ALL {
        let at = placed.point(handle.fractions());
        let on = (0.0..=width).contains(&at.x) && (0.0..=height).contains(&at.y);
        let near = PointF::new(inside(at.x, width), inside(at.y, height));
        match (off, on) {
            (true, _) => shown.push((handle, at)),
            (false, true) => shown.push((handle, near)),
            (false, false) => brought.push((handle, near)),
        }
    }
    brought.sort_by_key(|(handle, _)| !handle.is_corner());
    for (handle, at) in brought {
        if shown
            .iter()
            .all(|(_, other)| (other.x - at.x).hypot(other.y - at.y) >= apart)
        {
            shown.push((handle, at));
        }
    }
    shown
}

/// `placed` moved by `delta` canvas pixels. A member of a group moves by
/// the same amount on the canvas, whatever the group's turn and scale.
#[must_use]
pub fn moved(placed: &Placed, delta: PointF) -> Transform {
    let local = placed
        .parent
        .inverse()
        .map_or(delta, |inverse| linear(inverse).apply(delta));
    let mut transform = placed.transform;
    transform.position = Vec2::new(
        position(f64::from(transform.position.x) + local.x),
        position(f64::from(transform.position.y) + local.y),
    );
    transform
}

/// `placed` resized by dragging `handle` to `pointer`: the opposite
/// handle stays where it is, and no side gets shorter than [`MIN_SIDE`].
/// A corner keeps the box's aspect ratio when `keep_aspect`. With bounds,
/// the bounds become the new box (see [`sized`]); otherwise the scale
/// changes, keeping its sign. `None` for a group.
#[must_use]
pub fn resized(
    placed: &Placed,
    handle: Handle,
    pointer: PointF,
    keep_aspect: bool,
) -> Option<Transform> {
    if placed.shape != Shape::Box {
        return None;
    }
    let local = placed.frame.inverse()?.apply(pointer);
    let (width, height) = placed.size;
    let (hx, hy) = handle.fractions();
    let fixed = ((1.0 - hx) * width, (1.0 - hy) * height);
    let size = if keep_aspect && handle.is_corner() {
        // Project the pointer on the diagonal from the fixed corner.
        let diagonal = ((2.0 * hx - 1.0) * width, (2.0 * hy - 1.0) * height);
        let along = (local.x - fixed.0) * diagonal.0 + (local.y - fixed.1) * diagonal.1;
        let ratio = along / (diagonal.0 * diagonal.0 + diagonal.1 * diagonal.1);
        let ratio = ratio.max(MIN_SIDE / width).max(MIN_SIDE / height);
        (width * ratio, height * ratio)
    } else {
        (
            side(handle.x, local.x, fixed.0, width),
            side(handle.y, local.y, fixed.1, height),
        )
    };
    Some(sized(placed, size, handle))
}

/// A side's new length when its handle is at `pointer` and the opposite
/// side at `fixed`.
fn side(side: Side, pointer: f64, fixed: f64, length: f64) -> f64 {
    match side {
        Side::Middle => length,
        Side::Start => (fixed - pointer).max(MIN_SIDE),
        Side::End => (pointer - fixed).max(MIN_SIDE),
    }
}

/// `placed` with a box `size` large, the point opposite `handle` kept in
/// place. Pass the corner opposite a corner, or the middle of the edge
/// opposite an edge.
///
/// With bounds, the bounds become that box, so the content fills them.
/// When the box no longer has the content's aspect ratio, only stretching
/// fills it, and the fit becomes [`BoundsFit::Stretch`]; the item keeps
/// its size on the canvas if its source changes size later.
pub(super) fn sized(placed: &Placed, size: (f64, f64), handle: Handle) -> Transform {
    let Some(content) = placed.content else {
        return placed.transform;
    };
    let content = extent(content.cropped);
    let mut transform = placed.transform;
    if let Some(bounds) = transform.bounds.as_mut() {
        let edge = f64::from(MAX_EDGE);
        let size = (size.0.clamp(1.0, edge), size.1.clamp(1.0, edge));
        if !same_aspect(size, content) {
            bounds.fit = BoundsFit::Stretch;
        }
        bounds.size = Vec2::new(narrow(size.0), narrow(size.1));
    } else {
        let max = f64::from(MAX_SCALE);
        let kx = (size.0 / content.0).min(max);
        let ky = (size.1 / content.1).min(max);
        transform.scale = Vec2::new(signed(kx, transform.scale.x), signed(ky, transform.scale.y));
    }
    let (after, _) = drawn(&transform, content);
    let (ox, oy) = handle.opposite();
    reanchored(
        transform,
        placed,
        (ox * placed.size.0, oy * placed.size.1),
        (ox * after.0, oy * after.1),
        content,
    )
}

/// Whether `a` and `b` have the same aspect ratio, to a millionth.
fn same_aspect(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 * b.1 - a.1 * b.0).abs() <= 1e-6 * (a.0 * b.1).abs()
}

/// `placed` cropped by dragging the edge `handle` to `pointer`. The
/// pixels that remain stay where they are, so the opposite edge does not
/// move. Bounds are first replaced by the scale that draws the item the
/// same. At least one pixel of the content remains.
///
/// `None` for a group, for a corner, and when the bounds stretch the
/// content more than a scale may.
#[must_use]
pub fn cropped(placed: &Placed, handle: Handle, pointer: PointF) -> Option<Transform> {
    if handle.is_corner() {
        return None;
    }
    let content = placed.content?;
    let start = unbounded(placed)?;
    let local = start.frame.inverse()?.apply(pointer);
    let mut crop = start.transform.crop;
    let scale = start.transform.scale;
    let uncropped = content.uncropped;
    if handle.x != Side::Middle {
        let inward = match handle.x {
            Side::Start => local.x,
            _ => start.size.0 - local.x,
        };
        let pixels = whole(inward / f64::from(scale.x).abs());
        // The box's left edge shows the content's right edge when mirrored.
        let (near, far) = if (handle.x == Side::Start) == (scale.x >= 0.0) {
            (&mut crop.left, crop.right)
        } else {
            (&mut crop.right, crop.left)
        };
        *near = moved_edge(*near, pixels, uncropped.width, far);
    }
    if handle.y != Side::Middle {
        let inward = match handle.y {
            Side::Start => local.y,
            _ => start.size.1 - local.y,
        };
        let pixels = whole(inward / f64::from(scale.y).abs());
        let (near, far) = if (handle.y == Side::Start) == (scale.y >= 0.0) {
            (&mut crop.top, crop.bottom)
        } else {
            (&mut crop.bottom, crop.top)
        };
        *near = moved_edge(*near, pixels, uncropped.height, far);
    }
    let left = crop.apply(uncropped)?;
    let size = (
        f64::from(left.width) * f64::from(scale.x).abs(),
        f64::from(left.height) * f64::from(scale.y).abs(),
    );
    let mut transform = start.transform;
    transform.crop = crop;
    let (ox, oy) = handle.opposite();
    Some(reanchored(
        transform,
        &start,
        (ox * start.size.0, oy * start.size.1),
        (ox * size.0, oy * size.1),
        extent(left),
    ))
}

/// A crop edge moved inward by `pixels` (outward when negative), leaving
/// at least one of `length` pixels with `far` cropped from the other end.
fn moved_edge(edge: u32, pixels: i64, length: u32, far: u32) -> u32 {
    let most = (i64::from(length) - i64::from(far) - 1).clamp(0, i64::from(MAX_EDGE));
    let edge = (i64::from(edge) + pixels).clamp(0, most);
    // Within 0..=MAX_EDGE.
    u32::try_from(edge).unwrap_or(0)
}

/// `placed` without bounds, drawn the same: the scale the bounds fitted
/// the content with, in the same box. `None` when that scale is larger
/// than a scale may be.
pub(super) fn unbounded(placed: &Placed) -> Option<Placed> {
    if placed.transform.bounds.is_none() {
        return Some(placed.clone());
    }
    let content = extent(placed.content?.cropped);
    let (kx, ky) = (placed.size.0 / content.0, placed.size.1 / content.1);
    let max = f64::from(MAX_SCALE);
    if !(kx.is_finite() && ky.is_finite()) || kx > max || ky > max || kx <= 0.0 || ky <= 0.0 {
        return None;
    }
    let mut transform = placed.transform;
    transform.bounds = None;
    transform.scale = Vec2::new(signed(kx, transform.scale.x), signed(ky, transform.scale.y));
    let transform = reanchored(transform, placed, (0.0, 0.0), (0.0, 0.0), content);
    placed.with_transform(transform)
}

/// `placed` moved so that its box is centred on a canvas of `canvas`
/// pixels.
#[must_use]
pub fn centered(placed: &Placed, canvas: Size) -> Transform {
    let center = placed.point((0.5, 0.5));
    let (width, height) = extent(canvas);
    moved(
        placed,
        PointF::new(width / 2.0 - center.x, height / 2.0 - center.y),
    )
}

/// `transform`, of an item whose parent maps to the canvas by `parent`,
/// filling a canvas of `canvas` pixels as `fit` says: unrotated on the
/// canvas, the content in bounds the size of the canvas, centred in them.
/// The crop is kept, and so is the scale, whose sign still mirrors the
/// content.
///
/// A parent that mirrors or stretches unevenly cannot hold such a box; the
/// bounds are then placed at the parent's origin, in its axes.
#[must_use]
pub fn filled(transform: Transform, parent: Affine2, canvas: Size, fit: BoundsFit) -> Transform {
    let (width, height) = extent(canvas);
    let mut filled = Transform {
        position: Vec2::ZERO,
        alignment: Alignment::TopLeft,
        rotation_deg: 0.0,
        bounds: Some(Bounds {
            size: Vec2::new(narrow(width), narrow(height)),
            fit,
            align: Alignment::Center,
        }),
        ..transform
    };
    if let Some((scale, degrees)) = similarity(parent) {
        let origin = parent.inverse().map_or(PointF::default(), |inverse| {
            inverse.apply(PointF::default())
        });
        filled.position = Vec2::new(position(origin.x), position(origin.y));
        // `+ 0.0` keeps an unturned group from saving its turn as -0.
        filled.rotation_deg = narrow(-degrees) + 0.0;
        let edge = f64::from(MAX_EDGE);
        filled.bounds = Some(Bounds {
            size: Vec2::new(
                narrow((width / scale).clamp(1.0, edge)),
                narrow((height / scale).clamp(1.0, edge)),
            ),
            fit,
            align: Alignment::Center,
        });
    }
    filled
}

/// The scale and clockwise turn of `map`, when it only turns and scales
/// evenly.
fn similarity(map: Affine2) -> Option<(f64, f64)> {
    let scale = map.a.hypot(map.b);
    let tolerance = 1e-9 * scale.max(1.0);
    let even = (map.c + map.b).abs() <= tolerance && (map.d - map.a).abs() <= tolerance;
    (even && scale > 0.0 && scale.is_finite()).then(|| (scale, map.b.atan2(map.a).to_degrees()))
}

/// `transform`, which draws content `content` large, moved so that the
/// point `at_new` of its box lands where the point `at_old` of the box of
/// `placed` was. The turn is that of `transform`, which must be the turn
/// of `placed`.
fn reanchored(
    mut transform: Transform,
    placed: &Placed,
    at_old: (f64, f64),
    at_new: (f64, f64),
    content: (f64, f64),
) -> Transform {
    let (_, anchor) = drawn(&transform, content);
    let shift = PointF::new(
        (at_old.0 - placed.anchor.0) - (at_new.0 - anchor.0),
        (at_old.1 - placed.anchor.1) - (at_new.1 - anchor.1),
    );
    let shift = Affine2::rotation_deg(f64::from(transform.rotation_deg)).apply(shift);
    transform.position = Vec2::new(
        position(f64::from(transform.position.x) + shift.x),
        position(f64::from(transform.position.y) + shift.y),
    );
    transform
}

/// The linear part of `map`.
fn linear(map: Affine2) -> Affine2 {
    Affine2 {
        tx: 0.0,
        ty: 0.0,
        ..map
    }
}

/// `value` as a position the check accepts.
pub(super) fn position(value: f64) -> f32 {
    let limit = f64::from(MAX_POSITION);
    narrow(value.clamp(-limit, limit))
}

/// `magnitude` with the sign of `like`.
fn signed(magnitude: f64, like: f32) -> f32 {
    let value = narrow(magnitude);
    if like < 0.0 {
        -value
    } else {
        value
    }
}

/// `value` as the scene model's `f32`.
#[allow(clippy::cast_possible_truncation)] // positions, scales and sizes are clamped far below f32::MAX
pub(super) fn narrow(value: f64) -> f32 {
    value as f32
}

/// `value` rounded to whole pixels, saturating.
#[allow(clippy::cast_possible_truncation)] // saturating by definition of `as` from f64
fn whole(value: f64) -> i64 {
    if value.is_finite() {
        value.round() as i64
    } else {
        0
    }
}
