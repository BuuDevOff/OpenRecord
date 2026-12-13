//! Squarified treemap layout (Bruls, Huizing and van Wijk, 2000).
//!
//! Only `+`, `-`, `*`, `/` and comparisons are used, so the same weights
//! give the same rectangles on every platform.

/// An axis-aligned rectangle; `x` and `y` are its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width, never negative.
    pub width: f64,
    /// Height, never negative.
    pub height: f64,
}

impl Rect {
    /// Width times height.
    pub fn area(&self) -> f64 {
        self.width * self.height
    }
}

/// Lay out one rectangle per weight inside `bounds`, in the order of
/// `weights`.
///
/// Areas are proportional to the weights and the rectangles of the
/// positive weights tile `bounds` exactly: the last rectangle of each row,
/// and the last row, extend to the far edge, so rounding never leaves a
/// gap. Weights are placed largest first, ties in input order. A zero
/// weight gets an empty rectangle at the origin of `bounds`.
pub fn squarify(weights: &[u32], bounds: Rect) -> Vec<Rect> {
    let empty = Rect {
        width: 0.0,
        height: 0.0,
        ..bounds
    };
    let mut rects = vec![empty; weights.len()];

    let mut order: Vec<usize> = (0..weights.len()).filter(|&i| weights[i] > 0).collect();
    // Stable: equal weights keep their input order.
    order.sort_by(|&a, &b| weights[b].cmp(&weights[a]));
    let total: f64 = order.iter().map(|&i| f64::from(weights[i])).sum();
    if order.is_empty() || bounds.area() <= 0.0 {
        return rects;
    }
    let scale = bounds.area() / total;
    let areas: Vec<f64> = order
        .iter()
        .map(|&i| f64::from(weights[i]) * scale)
        .collect();

    let mut free = bounds;
    let mut start = 0;
    while start < areas.len() {
        let side = free.width.min(free.height);
        let mut end = start + 1;
        let mut worst = worst_ratio(&areas[start..end], side);
        while end < areas.len() {
            let candidate = worst_ratio(&areas[start..=end], side);
            if candidate > worst {
                break;
            }
            worst = candidate;
            end += 1;
        }
        let last_row = end == areas.len();
        let placed = place_row(&areas[start..end], &mut free, last_row);
        for (&index, rect) in order[start..end].iter().zip(placed) {
            rects[index] = rect;
        }
        start = end;
    }
    rects
}

/// The worst aspect ratio of a row of `areas` laid along a side of length
/// `side` (the formula of Bruls et al.).
fn worst_ratio(areas: &[f64], side: f64) -> f64 {
    let sum: f64 = areas.iter().sum();
    let largest = areas.iter().copied().fold(0.0, f64::max);
    let smallest = areas.iter().copied().fold(f64::INFINITY, f64::min);
    let side_squared = side * side;
    let sum_squared = sum * sum;
    (side_squared * largest / sum_squared).max(sum_squared / (side_squared * smallest))
}

/// Place a row along the shorter side of `free` and shrink `free` by it.
/// The last row takes all of `free`.
fn place_row(areas: &[f64], free: &mut Rect, last_row: bool) -> Vec<Rect> {
    let sum: f64 = areas.iter().sum();
    let mut rects = Vec::with_capacity(areas.len());
    if free.width >= free.height {
        // A column on the left, items stacked top to bottom.
        let thickness = if last_row {
            free.width
        } else {
            sum / free.height
        };
        let bottom = free.y + free.height;
        let mut top = free.y;
        for (i, area) in areas.iter().enumerate() {
            let next = if i + 1 == areas.len() {
                bottom
            } else {
                top + area / thickness
            };
            rects.push(Rect {
                x: free.x,
                y: top,
                width: thickness,
                height: next - top,
            });
            top = next;
        }
        free.x += thickness;
        free.width = (free.width - thickness).max(0.0);
    } else {
        // A row along the top, items left to right.
        let thickness = if last_row {
            free.height
        } else {
            sum / free.width
        };
        let right = free.x + free.width;
        let mut left = free.x;
        for (i, area) in areas.iter().enumerate() {
            let next = if i + 1 == areas.len() {
                right
            } else {
                left + area / thickness
            };
            rects.push(Rect {
                x: left,
                y: free.y,
                width: next - left,
                height: thickness,
            });
            left = next;
        }
        free.y += thickness;
        free.height = (free.height - thickness).max(0.0);
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f64 = 1e-9;

    fn bounds() -> Rect {
        Rect {
            x: 24.0,
            y: 96.0,
            width: 912.0,
            height: 600.0,
        }
    }

    /// The section sizes of `TASK.md` when this layout was written, plus a
    /// few awkward sets.
    fn weight_sets() -> Vec<Vec<u32>> {
        vec![
            vec![
                10, 13, 44, 10, 23, 11, 46, 33, 17, 22, 6, 28, 6, 12, 12, 8, 5,
            ],
            vec![1],
            vec![7, 7, 7, 7, 7],
            vec![1000, 1, 1, 1],
            vec![3, 1, 4, 1, 5, 9, 2, 6, 5, 3, 5, 8, 9, 7, 9],
        ]
    }

    fn intersection(a: &Rect, b: &Rect) -> f64 {
        let width = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
        let height = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
        width.max(0.0) * height.max(0.0)
    }

    #[test]
    fn a_small_layout_is_exact() {
        let rects = squarify(
            &[2, 1, 1],
            Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 2.0,
            },
        );
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        assert_eq!(
            rects,
            vec![
                rect(0.0, 0.0, 2.0, 2.0),
                rect(2.0, 0.0, 2.0, 1.0),
                rect(2.0, 1.0, 2.0, 1.0),
            ]
        );
    }

    #[test]
    fn tiles_fill_the_bounds_exactly() {
        let bounds = bounds();
        for weights in weight_sets() {
            let rects = squarify(&weights, bounds);
            let covered: f64 = rects.iter().map(Rect::area).sum();
            assert!(
                (covered - bounds.area()).abs() < EPSILON * bounds.area(),
                "{weights:?}: {covered} of {}",
                bounds.area()
            );
            for rect in &rects {
                assert!(rect.width >= 0.0 && rect.height >= 0.0, "{rect:?}");
                assert!(rect.x >= bounds.x - EPSILON, "{rect:?}");
                assert!(rect.y >= bounds.y - EPSILON, "{rect:?}");
                assert!(rect.x + rect.width <= bounds.x + bounds.width + EPSILON);
                assert!(rect.y + rect.height <= bounds.y + bounds.height + EPSILON);
            }
        }
    }

    #[test]
    fn tiles_do_not_overlap() {
        for weights in weight_sets() {
            let rects = squarify(&weights, bounds());
            for (i, a) in rects.iter().enumerate() {
                for b in &rects[i + 1..] {
                    assert!(intersection(a, b) < 1e-6, "{a:?} overlaps {b:?}");
                }
            }
        }
    }

    #[test]
    fn areas_are_proportional_to_the_weights() {
        let bounds = bounds();
        for weights in weight_sets() {
            let total: f64 = weights.iter().copied().map(f64::from).sum();
            for (weight, rect) in weights.iter().zip(squarify(&weights, bounds)) {
                let expected = f64::from(*weight) / total;
                let actual = rect.area() / bounds.area();
                assert!(
                    (actual - expected).abs() < 1e-9,
                    "{weights:?}: weight {weight} got {actual}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn tiles_stay_reasonably_square() {
        let weights = &weight_sets()[0];
        for rect in squarify(weights, bounds()) {
            let ratio = rect.width.max(rect.height) / rect.width.min(rect.height);
            assert!(ratio < 3.0, "{rect:?} has aspect ratio {ratio}");
        }
    }

    #[test]
    fn zero_weights_get_empty_tiles_and_the_rest_still_fill() {
        let bounds = bounds();
        let rects = squarify(&[0, 3, 0, 1], bounds);
        assert!(rects[0].area() == 0.0 && rects[2].area() == 0.0);
        let covered = rects[1].area() + rects[3].area();
        assert!((covered - bounds.area()).abs() < EPSILON * bounds.area());
        assert!(squarify(&[0, 0], bounds).iter().all(|r| r.area() == 0.0));
        assert_eq!(squarify(&[], bounds), Vec::<Rect>::new());
    }

    #[test]
    fn the_layout_is_deterministic() {
        let weights = &weight_sets()[0];
        assert_eq!(squarify(weights, bounds()), squarify(weights, bounds()));
    }
}
