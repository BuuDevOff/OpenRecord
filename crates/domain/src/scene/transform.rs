//! Item transforms and the 2D affine matrices they produce (ADR-0026).
//!
//! # Units and axes
//!
//! Canvas pixels, with x to the right and y **down**; angles in degrees,
//! clockwise on screen. A rotation of 90 degrees maps the direction
//! `(1, 0)` to `(0, 1)`.
//!
//! # How an item is placed
//!
//! The item's content is its source after cropping (or, for a nested
//! scene, the canvas after cropping). Without bounds, the content is
//! scaled by `|scale|` into the item's *box*. With bounds, the box is the
//! bounds rectangle, the content is fitted into it as
//! [`BoundsFit`] says and placed in it by the bounds alignment; `scale` is
//! then ignored except for its sign, and kept so that removing the bounds
//! restores it. A negative scale component mirrors the content inside its
//! own rectangle, so flipping never moves an item.
//!
//! The box's [`Alignment`] anchor is placed at `position` and is also the
//! pivot of the rotation.
//!
//! # Groups
//!
//! A group has no size of its own, so it has no box: its local origin is
//! placed at `position`, and its rotation and scale (negative scale
//! included) apply about that origin. Its alignment must be top-left and
//! it has no crop and no bounds (enforced by the collection check).
//!
//! The fit modes follow the behaviour OBS documents for its bounds types
//! (<https://docs.obsproject.com/reference-scenes>); no code was taken.

use crate::canvas::Size;

use super::limits::MAX_ROTATION_DEG;

/// A 2D vector in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    /// Horizontal component.
    pub x: f32,
    /// Vertical component, pointing down.
    pub y: f32,
}

impl Vec2 {
    /// `(0, 0)`.
    pub const ZERO: Self = Self::new(0.0, 0.0);
    /// `(1, 1)`.
    pub const ONE: Self = Self::new(1.0, 1.0);

    /// A vector from its components.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// One of the nine anchor points of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Alignment {
    /// Top-left corner.
    #[default]
    TopLeft,
    /// Middle of the top edge.
    Top,
    /// Top-right corner.
    TopRight,
    /// Middle of the left edge.
    Left,
    /// Centre.
    Center,
    /// Middle of the right edge.
    Right,
    /// Bottom-left corner.
    BottomLeft,
    /// Middle of the bottom edge.
    Bottom,
    /// Bottom-right corner.
    BottomRight,
}

impl Alignment {
    /// Every anchor, row by row from the top-left.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// Where the anchor lies in a rectangle, as fractions of its width and
    /// height: `0`, `0.5` or `1`.
    #[must_use]
    pub const fn fractions(self) -> (f64, f64) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::Top => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::Left => (0.0, 0.5),
            Self::Center => (0.5, 0.5),
            Self::Right => (1.0, 0.5),
            Self::BottomLeft => (0.0, 1.0),
            Self::Bottom => (0.5, 1.0),
            Self::BottomRight => (1.0, 1.0),
        }
    }

    /// The anchor mirrored left to right.
    #[must_use]
    pub const fn mirrored_x(self) -> Self {
        match self {
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::TopLeft,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::BottomLeft => Self::BottomRight,
            Self::BottomRight => Self::BottomLeft,
            Self::Top | Self::Center | Self::Bottom => self,
        }
    }
}

/// Pixels removed from each edge of the content before it is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Crop {
    /// Pixels removed from the left edge.
    pub left: u32,
    /// Pixels removed from the top edge.
    pub top: u32,
    /// Pixels removed from the right edge.
    pub right: u32,
    /// Pixels removed from the bottom edge.
    pub bottom: u32,
}

impl Crop {
    /// No crop.
    pub const NONE: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    /// Whether nothing is cropped.
    #[must_use]
    pub const fn is_none(self) -> bool {
        self.left == 0 && self.top == 0 && self.right == 0 && self.bottom == 0
    }

    /// What is left of `size` after the crop, or `None` when nothing is.
    #[must_use]
    pub fn apply(self, size: Size) -> Option<Size> {
        let width = size.width.checked_sub(self.left)?.checked_sub(self.right)?;
        let height = size
            .height
            .checked_sub(self.top)?
            .checked_sub(self.bottom)?;
        (width > 0 && height > 0).then_some(Size::new(width, height))
    }
}

/// How content is fitted into its bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoundsFit {
    /// Fill the bounds exactly; the aspect ratio may change.
    Stretch,
    /// The largest size that fits inside the bounds, keeping the aspect
    /// ratio.
    Contain,
    /// The smallest size that covers the bounds, keeping the aspect ratio.
    /// The content may overflow the bounds; it is not clipped.
    Cover,
    /// Match the bounds width, keeping the aspect ratio.
    Width,
    /// Match the bounds height, keeping the aspect ratio.
    Height,
}

impl BoundsFit {
    /// Every fit mode.
    pub const ALL: [Self; 5] = [
        Self::Stretch,
        Self::Contain,
        Self::Cover,
        Self::Width,
        Self::Height,
    ];

    /// Horizontal and vertical scale factors that fit content of
    /// `content` size into bounds of `bounds` size. Both sizes must be
    /// positive.
    #[must_use]
    pub fn factors(self, content: (f64, f64), bounds: (f64, f64)) -> (f64, f64) {
        let kx = bounds.0 / content.0;
        let ky = bounds.1 / content.1;
        match self {
            Self::Stretch => (kx, ky),
            Self::Contain => (kx.min(ky), kx.min(ky)),
            Self::Cover => (kx.max(ky), kx.max(ky)),
            Self::Width => (kx, kx),
            Self::Height => (ky, ky),
        }
    }
}

/// A bounds rectangle that replaces the scale of an item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Size of the bounds, in canvas pixels.
    pub size: Vec2,
    /// How the content is fitted into the bounds.
    pub fit: BoundsFit,
    /// Where the fitted content sits inside the bounds.
    pub align: Alignment,
}

/// Where and how an item is drawn in its parent (a scene or a group).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Where the anchor is placed, in the parent's pixels.
    pub position: Vec2,
    /// Anchor of the item's box: placed at `position`, and the pivot of
    /// the rotation.
    pub alignment: Alignment,
    /// Scale of the content; a negative component mirrors it.
    pub scale: Vec2,
    /// Rotation in degrees, clockwise on screen.
    pub rotation_deg: f32,
    /// Crop applied to the content before anything else.
    pub crop: Crop,
    /// Bounds that replace `scale` while set.
    pub bounds: Option<Bounds>,
}

impl Transform {
    /// At the parent's origin, top-left anchored, unscaled, unrotated,
    /// uncropped.
    pub const IDENTITY: Self = Self {
        position: Vec2::ZERO,
        alignment: Alignment::TopLeft,
        scale: Vec2::ONE,
        rotation_deg: 0.0,
        crop: Crop::NONE,
        bounds: None,
    };

    /// As wide as `canvas` and centred on it, whatever the size of the
    /// content: bounds of the canvas that match its width (ADR-0419).
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // a canvas edge is far below 2^24
    pub const fn fitted_to_width(canvas: Size) -> Self {
        Self {
            bounds: Some(Bounds {
                size: Vec2::new(canvas.width as f32, canvas.height as f32),
                fit: BoundsFit::Width,
                align: Alignment::Center,
            }),
            ..Self::IDENTITY
        }
    }

    /// The matrix that maps the cropped content rectangle,
    /// `[0, width] × [0, height]` with `content = (width, height)`, to the
    /// parent's pixels.
    #[must_use]
    pub fn matrix(&self, content: (f64, f64)) -> Affine2 {
        let (cw, ch) = content;
        let sx = f64::from(self.scale.x);
        let sy = f64::from(self.scale.y);
        let (kx, ky, box_w, box_h, offset_x, offset_y) = match self.bounds {
            None => (sx.abs(), sy.abs(), cw * sx.abs(), ch * sy.abs(), 0.0, 0.0),
            Some(bounds) => {
                let bw = f64::from(bounds.size.x);
                let bh = f64::from(bounds.size.y);
                let (kx, ky) = bounds.fit.factors(content, (bw, bh));
                let (fx, fy) = bounds.align.fractions();
                (kx, ky, bw, bh, (bw - cw * kx) * fx, (bh - ch * ky) * fy)
            }
        };
        // A negative scale mirrors the content inside its fitted rectangle.
        let (mirror_x, factor_x) = if sx < 0.0 { (cw * kx, -kx) } else { (0.0, kx) };
        let (mirror_y, factor_y) = if sy < 0.0 { (ch * ky, -ky) } else { (0.0, ky) };
        let (ax, ay) = self.alignment.fractions();
        Affine2::translation(f64::from(self.position.x), f64::from(self.position.y))
            .compose(Affine2::rotation_deg(f64::from(self.rotation_deg)))
            .compose(Affine2::translation(
                offset_x + mirror_x - ax * box_w,
                offset_y + mirror_y - ay * box_h,
            ))
            .compose(Affine2::scaling(factor_x, factor_y))
    }

    /// The matrix of a group: its local origin goes to `position`, rotated
    /// and scaled about that origin. Alignment, crop and bounds are not
    /// used (a group has none).
    #[must_use]
    pub fn group_matrix(&self) -> Affine2 {
        Affine2::translation(f64::from(self.position.x), f64::from(self.position.y))
            .compose(Affine2::rotation_deg(f64::from(self.rotation_deg)))
            .compose(Affine2::scaling(
                f64::from(self.scale.x),
                f64::from(self.scale.y),
            ))
    }

    /// This transform, of an item inside `group`, rewritten for the same
    /// item placed next to the group, so that it is drawn in the same
    /// place.
    ///
    /// `None` when the group's scale is not uniform (`|x| != |y|`) or is
    /// zero: the result would need a shear, which a transform cannot hold.
    #[must_use]
    pub fn leave_group(&self, group: &Self) -> Option<Self> {
        Similarity::of_group(group).map(|frame| frame.apply_to(self))
    }

    /// This transform, of an item next to `group`, rewritten for the same
    /// item moved into the group, so that it is drawn in the same place.
    ///
    /// `None` in the same cases as [`Transform::leave_group`].
    #[must_use]
    pub fn enter_group(&self, group: &Self) -> Option<Self> {
        Similarity::of_group(group).map(|frame| frame.inverse().apply_to(self))
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// A point in canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PointF {
    /// Horizontal coordinate.
    pub x: f64,
    /// Vertical coordinate, pointing down.
    pub y: f64,
}

impl PointF {
    /// A point from its coordinates.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectF {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl RectF {
    /// A rectangle from its top-left corner and size.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A 2D affine map, `(x, y) ↦ (a·x + c·y + tx, b·x + d·y + ty)`.
///
/// Computed in `f64` so that composing through groups and nested scenes
/// does not accumulate `f32` rounding; a GPU consumer converts once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine2 {
    /// Coefficient of `x` in the output `x`.
    pub a: f64,
    /// Coefficient of `x` in the output `y`.
    pub b: f64,
    /// Coefficient of `y` in the output `x`.
    pub c: f64,
    /// Coefficient of `y` in the output `y`.
    pub d: f64,
    /// Translation of the output `x`.
    pub tx: f64,
    /// Translation of the output `y`.
    pub ty: f64,
}

impl Affine2 {
    /// The identity map.
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// A translation by `(x, y)`.
    #[must_use]
    pub const fn translation(x: f64, y: f64) -> Self {
        Self {
            tx: x,
            ty: y,
            ..Self::IDENTITY
        }
    }

    /// A scale by `x` horizontally and `y` vertically, about the origin.
    #[must_use]
    pub const fn scaling(x: f64, y: f64) -> Self {
        Self {
            a: x,
            d: y,
            ..Self::IDENTITY
        }
    }

    /// A rotation by `degrees`, clockwise on screen (y down), about the
    /// origin. Multiples of 90 degrees are exact.
    #[must_use]
    pub fn rotation_deg(degrees: f64) -> Self {
        let (sin, cos) = sin_cos_deg(degrees);
        Self {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// `self ∘ inner`: the map that applies `inner` first, then `self`.
    #[must_use]
    pub fn compose(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    /// The image of `point`.
    #[must_use]
    pub fn apply(self, point: PointF) -> PointF {
        PointF::new(
            self.a * point.x + self.c * point.y + self.tx,
            self.b * point.x + self.d * point.y + self.ty,
        )
    }

    /// Determinant of the linear part; zero when the map flattens the
    /// plane.
    #[must_use]
    pub fn determinant(self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// The inverse map, or `None` when the determinant is zero or not
    /// finite.
    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Some(Self {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + c * self.ty),
            ty: -(b * self.tx + d * self.ty),
        })
    }

    /// Whether every coefficient is within `epsilon` of `other`'s.
    #[must_use]
    pub fn approx_eq(self, other: Self, epsilon: f64) -> bool {
        [
            (self.a, other.a),
            (self.b, other.b),
            (self.c, other.c),
            (self.d, other.d),
            (self.tx, other.tx),
            (self.ty, other.ty),
        ]
        .into_iter()
        .all(|(x, y)| (x - y).abs() <= epsilon)
    }
}

impl Default for Affine2 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

/// Sine and cosine of an angle in degrees, exact for multiples of 90.
#[allow(clippy::float_cmp)] // the multiples of 90 are exact after rem_euclid
fn sin_cos_deg(degrees: f64) -> (f64, f64) {
    let turned = degrees.rem_euclid(360.0);
    if turned == 0.0 {
        (0.0, 1.0)
    } else if turned == 90.0 {
        (1.0, 0.0)
    } else if turned == 180.0 {
        (0.0, -1.0)
    } else if turned == 270.0 {
        (-1.0, 0.0)
    } else {
        turned.to_radians().sin_cos()
    }
}

/// A similarity `x ↦ t + s · R(θ) · Fx^flip · x`, where `R` rotates
/// clockwise on screen and `Fx` mirrors left to right.
#[derive(Debug, Clone, Copy)]
struct Similarity {
    scale: f64,
    rotation_deg: f64,
    flip_x: bool,
    tx: f64,
    ty: f64,
}

impl Similarity {
    /// The map of a group transform, when its scale is uniform and not
    /// zero.
    #[allow(clippy::float_cmp)] // uniform means exactly equal magnitudes
    fn of_group(group: &Transform) -> Option<Self> {
        let Vec2 { x: sx, y: sy } = group.scale;
        if sx.abs() != sy.abs() || sx == 0.0 || !sx.is_finite() {
            return None;
        }
        let rotation = f64::from(group.rotation_deg);
        // diag(-1, -1) is a half turn; diag(1, -1) is a half turn after a
        // left-right mirror.
        let (rotation_deg, flip_x) = match (sx < 0.0, sy < 0.0) {
            (false, false) => (rotation, false),
            (true, false) => (rotation, true),
            (true, true) => (rotation + 180.0, false),
            (false, true) => (rotation + 180.0, true),
        };
        Some(Self {
            scale: f64::from(sx.abs()),
            rotation_deg,
            flip_x,
            tx: f64::from(group.position.x),
            ty: f64::from(group.position.y),
        })
    }

    fn linear(self, x: f64, y: f64) -> (f64, f64) {
        let x = if self.flip_x { -x } else { x };
        let (sin, cos) = sin_cos_deg(self.rotation_deg);
        (
            self.scale * (cos * x - sin * y),
            self.scale * (sin * x + cos * y),
        )
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = self.linear(x, y);
        (x + self.tx, y + self.ty)
    }

    fn inverse(self) -> Self {
        // (s R(θ) Fx)⁻¹ = Fx R(-θ) / s = R(θ) Fx / s, and (s R(θ))⁻¹ =
        // R(-θ) / s.
        let linear = Self {
            scale: 1.0 / self.scale,
            rotation_deg: if self.flip_x {
                self.rotation_deg
            } else {
                -self.rotation_deg
            },
            flip_x: self.flip_x,
            tx: 0.0,
            ty: 0.0,
        };
        let (tx, ty) = linear.linear(self.tx, self.ty);
        Self {
            tx: -tx,
            ty: -ty,
            ..linear
        }
    }

    /// `self ∘ child`, written as a transform. Exact up to rounding: a
    /// similarity commutes with the child's rotation (negating it when
    /// mirrored), scales its box uniformly, and a mirror swaps the left
    /// and right anchors.
    #[allow(clippy::cast_possible_truncation)] // back to the stored f32
    fn apply_to(self, child: &Transform) -> Transform {
        let (x, y) = self.apply(f64::from(child.position.x), f64::from(child.position.y));
        let child_rotation = f64::from(child.rotation_deg);
        let mut rotation = self.rotation_deg
            + if self.flip_x {
                -child_rotation
            } else {
                child_rotation
            };
        if rotation.abs() > f64::from(MAX_ROTATION_DEG) {
            rotation = rotation.rem_euclid(360.0);
        }
        let mirror = |alignment: Alignment| {
            if self.flip_x {
                alignment.mirrored_x()
            } else {
                alignment
            }
        };
        let scale_x = f64::from(child.scale.x) * if self.flip_x { -1.0 } else { 1.0 };
        Transform {
            position: Vec2::new(x as f32, y as f32),
            alignment: mirror(child.alignment),
            scale: Vec2::new(
                (self.scale * scale_x) as f32,
                (self.scale * f64::from(child.scale.y)) as f32,
            ),
            rotation_deg: rotation as f32,
            crop: child.crop,
            bounds: child.bounds.map(|bounds| Bounds {
                size: Vec2::new(
                    (self.scale * f64::from(bounds.size.x)) as f32,
                    (self.scale * f64::from(bounds.size.y)) as f32,
                ),
                fit: bounds.fit,
                align: mirror(bounds.align),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-9;

    fn assert_point(actual: PointF, x: f64, y: f64) {
        assert!(
            (actual.x - x).abs() <= 1e-6 && (actual.y - y).abs() <= 1e-6,
            "expected ({x}, {y}), got ({}, {})",
            actual.x,
            actual.y
        );
    }

    fn content_corners(matrix: Affine2, w: f64, h: f64) -> [PointF; 4] {
        [
            matrix.apply(PointF::new(0.0, 0.0)),
            matrix.apply(PointF::new(w, 0.0)),
            matrix.apply(PointF::new(w, h)),
            matrix.apply(PointF::new(0.0, h)),
        ]
    }

    #[test]
    fn a_quarter_turn_is_clockwise_with_y_down_and_exact() {
        let quarter = Affine2::rotation_deg(90.0);
        assert_eq!(quarter.apply(PointF::new(1.0, 0.0)), PointF::new(0.0, 1.0));
        assert_eq!(
            Affine2::rotation_deg(180.0).apply(PointF::new(1.0, 0.0)),
            PointF::new(-1.0, 0.0)
        );
        assert_eq!(Affine2::rotation_deg(-90.0), Affine2::rotation_deg(270.0));
        assert_eq!(Affine2::rotation_deg(720.0), Affine2::IDENTITY);
        let eighth = Affine2::rotation_deg(45.0).apply(PointF::new(1.0, 0.0));
        let half_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
        assert_point(eighth, half_sqrt2, half_sqrt2);
    }

    #[test]
    fn fitted_to_width_centres_content_of_any_shape() {
        let fitted = Transform::fitted_to_width(Size::new(1080, 1920));
        for ((w, h), top, bottom) in [
            ((1920.0, 1080.0), 656.25, 1263.75),
            ((500.0, 500.0), 420.0, 1500.0),
            // Narrower than the canvas: as wide, and past both edges.
            ((540.0, 1920.0), -960.0, 2880.0),
        ] {
            let corners = content_corners(fitted.matrix((w, h)), w, h);
            assert_point(corners[0], 0.0, top);
            assert_point(corners[2], 1080.0, bottom);
        }
    }

    #[test]
    fn compose_applies_the_inner_map_first() {
        let moved_then_scaled = Affine2::scaling(2.0, 3.0).compose(Affine2::translation(1.0, 1.0));
        assert_eq!(
            moved_then_scaled.apply(PointF::new(0.0, 0.0)),
            PointF::new(2.0, 3.0)
        );
        let scaled_then_moved = Affine2::translation(1.0, 1.0).compose(Affine2::scaling(2.0, 3.0));
        assert_eq!(
            scaled_then_moved.apply(PointF::new(0.0, 0.0)),
            PointF::new(1.0, 1.0)
        );
    }

    #[test]
    fn inverse_undoes_the_map() {
        let map = Affine2::translation(10.0, -4.0)
            .compose(Affine2::rotation_deg(33.0))
            .compose(Affine2::scaling(2.0, -0.5));
        let back = map.inverse().unwrap().compose(map);
        assert!(back.approx_eq(Affine2::IDENTITY, EPS));
        assert!(Affine2::scaling(0.0, 1.0).inverse().is_none());
    }

    #[test]
    fn the_identity_transform_is_the_identity_matrix() {
        assert_eq!(
            Transform::IDENTITY.matrix((640.0, 360.0)),
            Affine2::IDENTITY
        );
        assert_eq!(Transform::IDENTITY.group_matrix(), Affine2::IDENTITY);
    }

    #[test]
    fn position_places_the_anchor_for_each_alignment() {
        for alignment in Alignment::ALL {
            let transform = Transform {
                position: Vec2::new(100.0, 50.0),
                alignment,
                scale: Vec2::new(2.0, 2.0),
                ..Transform::IDENTITY
            };
            let matrix = transform.matrix((40.0, 20.0));
            let (fx, fy) = alignment.fractions();
            // The anchor of the content goes to `position`.
            assert_point(matrix.apply(PointF::new(fx * 40.0, fy * 20.0)), 100.0, 50.0);
            // The box is the content scaled by two.
            let top_left = matrix.apply(PointF::new(0.0, 0.0));
            assert_point(top_left, 100.0 - fx * 80.0, 50.0 - fy * 40.0);
        }
    }

    #[test]
    fn rotation_pivots_about_the_anchor() {
        for alignment in Alignment::ALL {
            let transform = Transform {
                position: Vec2::new(300.0, 200.0),
                alignment,
                rotation_deg: 90.0,
                ..Transform::IDENTITY
            };
            let matrix = transform.matrix((100.0, 50.0));
            let (fx, fy) = alignment.fractions();
            let anchor = PointF::new(fx * 100.0, fy * 50.0);
            assert_eq!(matrix.apply(anchor), PointF::new(300.0, 200.0));
            // One pixel right of the anchor ends one pixel below it.
            assert_eq!(
                matrix.apply(PointF::new(anchor.x + 1.0, anchor.y)),
                PointF::new(300.0, 201.0)
            );
            // Exact expected matrix: translate(pos) · R90 · translate(-anchor).
            let expected = Affine2 {
                a: 0.0,
                b: 1.0,
                c: -1.0,
                d: 0.0,
                tx: 300.0 + anchor.y,
                ty: 200.0 - anchor.x,
            };
            assert_eq!(matrix, expected, "{alignment:?}");
        }
    }

    #[test]
    fn a_negative_scale_mirrors_inside_the_box() {
        let transform = Transform {
            position: Vec2::new(10.0, 20.0),
            scale: Vec2::new(-1.0, 1.0),
            ..Transform::IDENTITY
        };
        let matrix = transform.matrix((100.0, 50.0));
        // The left edge of the content is drawn on the right of the box,
        // and the box does not move.
        assert_eq!(
            matrix.apply(PointF::new(0.0, 0.0)),
            PointF::new(110.0, 20.0)
        );
        assert_eq!(
            matrix.apply(PointF::new(100.0, 50.0)),
            PointF::new(10.0, 70.0)
        );
    }

    #[test]
    fn bounds_fit_each_mode() {
        let content = (200.0, 100.0);
        let cases = [
            (BoundsFit::Stretch, (1.0, 3.0)),
            (BoundsFit::Contain, (1.0, 1.0)),
            (BoundsFit::Cover, (3.0, 3.0)),
            (BoundsFit::Width, (1.0, 1.0)),
            (BoundsFit::Height, (3.0, 3.0)),
        ];
        for (fit, (kx, ky)) in cases {
            let transform = Transform {
                position: Vec2::new(5.0, 7.0),
                // Scale is ignored while bounds are set.
                scale: Vec2::new(9.0, 9.0),
                bounds: Some(Bounds {
                    size: Vec2::new(200.0, 300.0),
                    fit,
                    align: Alignment::TopLeft,
                }),
                ..Transform::IDENTITY
            };
            let expected = Affine2::translation(5.0, 7.0).compose(Affine2::scaling(kx, ky));
            assert_eq!(transform.matrix(content), expected, "{fit:?}");
        }
    }

    #[test]
    fn bounds_alignment_places_the_fitted_content() {
        let transform = Transform {
            bounds: Some(Bounds {
                size: Vec2::new(200.0, 300.0),
                fit: BoundsFit::Contain,
                align: Alignment::Center,
            }),
            ..Transform::IDENTITY
        };
        // 200×100 contained in 200×300 is 200×100, centred: 100 px down.
        let corners = content_corners(transform.matrix((200.0, 100.0)), 200.0, 100.0);
        assert_eq!(corners[0], PointF::new(0.0, 100.0));
        assert_eq!(corners[2], PointF::new(200.0, 200.0));
    }

    #[test]
    fn crop_leaves_the_rest_or_nothing() {
        let crop = Crop {
            left: 10,
            top: 20,
            right: 30,
            bottom: 40,
        };
        assert_eq!(crop.apply(Size::new(100, 100)), Some(Size::new(60, 40)));
        assert_eq!(crop.apply(Size::new(40, 100)), None);
        assert_eq!(crop.apply(Size::new(100, 60)), None);
        assert!(Crop::NONE.is_none());
        assert!(!crop.is_none());
    }

    #[test]
    fn mirrored_alignment_swaps_left_and_right() {
        for alignment in Alignment::ALL {
            let (fx, fy) = alignment.fractions();
            let (mx, my) = alignment.mirrored_x().fractions();
            assert!((fx + mx - 1.0).abs() < EPS);
            assert!((fy - my).abs() < EPS);
            assert_eq!(alignment.mirrored_x().mirrored_x(), alignment);
        }
    }

    fn children() -> Vec<Transform> {
        let mut children = Vec::new();
        for (index, alignment) in Alignment::ALL.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)] // small test indices
            let step = index as f32;
            children.push(Transform {
                position: Vec2::new(10.0 + step * 7.0, -20.0 + step * 3.0),
                alignment,
                scale: Vec2::new(if index % 2 == 0 { 1.5 } else { -0.5 }, 0.75),
                rotation_deg: step * 17.0 - 30.0,
                crop: Crop::NONE,
                bounds: (index % 3 == 0).then_some(Bounds {
                    size: Vec2::new(320.0, 180.0),
                    fit: BoundsFit::ALL[index % 5],
                    align: Alignment::ALL[(index * 4) % 9],
                }),
            });
        }
        children
    }

    fn groups() -> Vec<Transform> {
        let mut groups = Vec::new();
        for (sx, sy) in [
            (1.0, 1.0),
            (2.0, 2.0),
            (-1.5, 1.5),
            (0.5, -0.5),
            (-2.0, -2.0),
        ] {
            for rotation in [0.0, 90.0, 33.0, -150.0] {
                groups.push(Transform {
                    position: Vec2::new(64.0, -12.0),
                    scale: Vec2::new(sx, sy),
                    rotation_deg: rotation,
                    ..Transform::IDENTITY
                });
            }
        }
        groups
    }

    #[test]
    fn leaving_a_uniform_group_keeps_the_drawn_place() {
        let content = (160.0, 90.0);
        for group in groups() {
            for child in children() {
                let inside = group.group_matrix().compose(child.matrix(content));
                let outside = child.leave_group(&group).unwrap().matrix(content);
                assert!(
                    inside.approx_eq(outside, 1e-3),
                    "group {group:?}\nchild {child:?}\n{inside:?}\n{outside:?}"
                );
            }
        }
    }

    #[test]
    fn entering_a_uniform_group_keeps_the_drawn_place() {
        let content = (160.0, 90.0);
        for group in groups() {
            for child in children() {
                let entered = child.enter_group(&group).unwrap();
                let drawn = group.group_matrix().compose(entered.matrix(content));
                assert!(
                    drawn.approx_eq(child.matrix(content), 1e-3),
                    "group {group:?}\nchild {child:?}"
                );
            }
        }
    }

    #[test]
    fn an_identity_group_leaves_children_untouched() {
        for child in children() {
            assert_eq!(child.leave_group(&Transform::IDENTITY), Some(child));
            assert_eq!(child.enter_group(&Transform::IDENTITY), Some(child));
        }
    }

    #[test]
    fn a_stretched_or_flattened_group_cannot_be_left() {
        let child = Transform::IDENTITY;
        for scale in [
            Vec2::new(2.0, 1.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(-1.0, 2.0),
        ] {
            let group = Transform {
                scale,
                ..Transform::IDENTITY
            };
            assert_eq!(child.leave_group(&group), None);
            assert_eq!(child.enter_group(&group), None);
        }
    }
}
