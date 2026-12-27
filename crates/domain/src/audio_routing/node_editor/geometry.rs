//! Points, rectangles and the Bézier curve of a link.

use crate::audio_routing::model::Point;

/// A point from its coordinates.
#[must_use]
pub const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// `a + b`.
#[must_use]
pub fn add(a: Point, b: Point) -> Point {
    point(a.x + b.x, a.y + b.y)
}

/// `a - b`.
#[must_use]
pub fn sub(a: Point, b: Point) -> Point {
    point(a.x - b.x, a.y - b.y)
}

/// `a * k`.
#[must_use]
pub fn scale(a: Point, k: f32) -> Point {
    point(a.x * k, a.y * k)
}

/// Whether both coordinates are finite.
#[must_use]
pub fn is_finite(a: Point) -> bool {
    a.x.is_finite() && a.y.is_finite()
}

/// Distance from `p` to the segment `a`–`b`.
#[must_use]
pub fn distance_to_segment(p: Point, start: Point, end: Point) -> f32 {
    let along = sub(end, start);
    let to_p = sub(p, start);
    let length = along.x * along.x + along.y * along.y;
    let fraction = if length > 0.0 {
        ((to_p.x * along.x + to_p.y * along.y) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let off = sub(p, add(start, scale(along, fraction)));
    off.x.hypot(off.y)
}

/// An axis-aligned rectangle, `min` at the top left. Width and height
/// are never negative.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Top-left corner.
    pub min: Point,
    /// Bottom-right corner.
    pub max: Point,
}

impl Rect {
    /// The rectangle at `origin` of `width` by `height`.
    #[must_use]
    pub fn new(origin: Point, width: f32, height: f32) -> Self {
        Self::from_corners(origin, point(origin.x + width, origin.y + height))
    }

    /// The rectangle between two corners, in any order.
    #[must_use]
    pub fn from_corners(a: Point, b: Point) -> Self {
        Self {
            min: point(a.x.min(b.x), a.y.min(b.y)),
            max: point(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// Width.
    #[must_use]
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Height.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// Centre.
    #[must_use]
    pub fn center(&self) -> Point {
        point(
            f32::midpoint(self.min.x, self.max.x),
            f32::midpoint(self.min.y, self.max.y),
        )
    }

    /// Whether `p` is inside or on the edge.
    #[must_use]
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    /// Whether `other` is wholly inside.
    #[must_use]
    pub fn contains_rect(&self, other: &Rect) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }

    /// Whether the two rectangles overlap or touch.
    #[must_use]
    pub fn intersects(&self, other: &Rect) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }

    /// The smallest rectangle holding both.
    #[must_use]
    pub fn union(&self, other: &Rect) -> Self {
        Self {
            min: point(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: point(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    /// The rectangle grown by `by` on every side.
    #[must_use]
    pub fn inflate(&self, by: f32) -> Self {
        Self::from_corners(
            point(self.min.x - by, self.min.y - by),
            point(self.max.x + by, self.max.y + by),
        )
    }

    /// The bounds of `rects`, or `None` for none.
    pub fn bounds(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
        rects.into_iter().reduce(|a, b| a.union(&b))
    }
}

/// Straight segments a link is flattened into for hit-testing.
const FLATTEN_SEGMENTS: usize = 32;

/// The shortest horizontal handle of a link, so a link to a node right
/// above or below its source still leaves and enters sideways.
pub const MIN_HANDLE: f32 = 48.0;

/// A link's cubic Bézier curve: it leaves its source port to the right
/// and enters its destination port from the left, which shows the
/// direction of the signal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkCurve {
    /// Start: the source's output port.
    pub from: Point,
    /// First control point.
    pub c1: Point,
    /// Second control point.
    pub c2: Point,
    /// End: the destination's input port.
    pub to: Point,
}

impl LinkCurve {
    /// The curve from an output port at `from` to an input port at `to`.
    #[must_use]
    pub fn between(from: Point, to: Point) -> Self {
        let handle = ((to.x - from.x).abs() * 0.5).max(MIN_HANDLE);
        Self {
            from,
            c1: point(from.x + handle, from.y),
            c2: point(to.x - handle, to.y),
            to,
        }
    }

    /// The curve between the same ports, bent down by `offset` units (up
    /// when negative), so that links joining the same two boxes part.
    #[must_use]
    pub fn bent(self, offset: f32) -> Self {
        Self {
            c1: point(self.c1.x, self.c1.y + offset),
            c2: point(self.c2.x, self.c2.y + offset),
            ..self
        }
    }

    /// The point at `t` in `0..=1`.
    #[must_use]
    pub fn at(&self, t: f32) -> Point {
        let rest = 1.0 - t;
        // The Bernstein weights of the four points.
        let weights = [
            rest * rest * rest,
            3.0 * rest * rest * t,
            3.0 * rest * t * t,
            t * t * t,
        ];
        let points = [self.from, self.c1, self.c2, self.to];
        let mut sum = point(0.0, 0.0);
        for (weight, p) in weights.into_iter().zip(points) {
            sum = add(sum, scale(p, weight));
        }
        sum
    }

    /// A rectangle holding the whole curve: the bounds of its control
    /// polygon, which a cubic Bézier never leaves.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        Rect::from_corners(self.from, self.to).union(&Rect::from_corners(self.c1, self.c2))
    }

    /// The distance from `p` to the curve, measured on its flattening
    /// into short segments (at most a fraction of a pixel off at the
    /// sizes the editor draws).
    #[must_use]
    pub fn distance(&self, p: Point) -> f32 {
        let mut previous = self.from;
        let mut nearest = f32::INFINITY;
        for step in 1..=FLATTEN_SEGMENTS {
            #[allow(clippy::cast_precision_loss)] // At most 32.
            let next = self.at(step as f32 / FLATTEN_SEGMENTS as f32);
            nearest = nearest.min(distance_to_segment(p, previous, next));
            previous = next;
        }
        nearest
    }

    /// Whether `p` is within `tolerance` of the curve. The bounds are
    /// checked first, so a far point costs four comparisons.
    #[must_use]
    pub fn hits(&self, p: Point, tolerance: f32) -> bool {
        self.bounds().inflate(tolerance).contains(p) && self.distance(p) <= tolerance
    }
}

#[cfg(test)]
// Coordinates built from small integers and halves are exact.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    fn fraction(step: u8, steps: u8) -> f32 {
        f32::from(step) / f32::from(steps)
    }

    #[test]
    fn rectangles_normalise_and_combine() {
        let r = Rect::from_corners(point(10.0, 20.0), point(0.0, 0.0));
        assert_eq!(r.min, point(0.0, 0.0));
        assert_eq!((r.width(), r.height()), (10.0, 20.0));
        assert!(r.contains(point(10.0, 20.0)));
        assert!(!r.contains(point(10.1, 5.0)));
        let s = Rect::new(point(5.0, 5.0), 10.0, 10.0);
        assert!(r.intersects(&s));
        assert!(!r.intersects(&Rect::new(point(11.0, 0.0), 1.0, 1.0)));
        assert_eq!(r.union(&s).max, point(15.0, 20.0));
        assert!(r.union(&s).contains_rect(&s));
        assert_eq!(Rect::bounds([]), None);
    }

    #[test]
    fn a_link_leaves_right_and_enters_left() {
        let curve = LinkCurve::between(point(0.0, 0.0), point(200.0, 100.0));
        assert_eq!(curve.at(0.0), point(0.0, 0.0));
        assert_eq!(curve.at(1.0), point(200.0, 100.0));
        assert!(curve.c1.x > curve.from.x && curve.c1.y == curve.from.y);
        assert!(curve.c2.x < curve.to.x && curve.c2.y == curve.to.y);
        // Symmetric: the middle is the midpoint.
        let mid = curve.at(0.5);
        assert!((mid.x - 100.0).abs() < 1e-3 && (mid.y - 50.0).abs() < 1e-3);
        // Backwards links still get a handle.
        let back = LinkCurve::between(point(100.0, 0.0), point(100.0, 50.0));
        assert_eq!(back.c1.x, 100.0 + MIN_HANDLE);
    }

    #[test]
    fn hit_testing_follows_the_curve_not_the_chord() {
        let curve = LinkCurve::between(point(0.0, 0.0), point(300.0, 200.0));
        for step in 0..=20 {
            let on = curve.at(fraction(step, 20));
            assert!(curve.distance(on) < 0.5, "{on:?}");
            assert!(curve.hits(on, 4.0));
        }
        // The chord's midpoint is on the curve here by symmetry; a point
        // on the chord at a quarter is not.
        let chord = point(75.0, 50.0);
        assert!(curve.distance(chord) > 10.0);
        assert!(!curve.hits(chord, 4.0));
        // Far points fail on the bounds alone.
        assert!(!curve.hits(point(-100.0, -100.0), 4.0));
        // Every sampled point is inside the bounds.
        let bounds = curve.bounds();
        for step in 0..=100 {
            assert!(bounds.contains(curve.at(fraction(step, 100))));
        }
    }

    #[test]
    fn segment_distance_is_clamped_to_the_ends() {
        let (a, b) = (point(0.0, 0.0), point(10.0, 0.0));
        assert_eq!(distance_to_segment(point(5.0, 3.0), a, b), 3.0);
        assert_eq!(distance_to_segment(point(13.0, 4.0), a, b), 5.0);
        assert_eq!(distance_to_segment(point(3.0, 4.0), a, a), 5.0);
    }
}
