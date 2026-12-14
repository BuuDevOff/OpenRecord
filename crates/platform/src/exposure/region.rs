//! Rectangle arithmetic for the exposure tracker: what is left of a region
//! once the rectangles of other windows are taken away. Pure and safe, so
//! it is tested on every platform.
//!
//! Coordinates are physical screen pixels and may be negative (a display
//! left of or above the primary one). Rectangles are half-open: `right`
//! and `bottom` are not part of them.

/// A rectangle on the screen, `right` and `bottom` exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge, exclusive.
    pub right: i32,
    /// Bottom edge, exclusive.
    pub bottom: i32,
}

impl Rect {
    /// The rectangle from (`left`, `top`) to (`right`, `bottom`).
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Whether it holds no pixel.
    pub const fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    /// Its number of pixels; zero when empty. Wide enough for any pair of
    /// `i32` corners.
    #[cfg(test)]
    pub fn area(self) -> u64 {
        if self.is_empty() {
            return 0;
        }
        let width = i64::from(self.right) - i64::from(self.left);
        let height = i64::from(self.bottom) - i64::from(self.top);
        width.unsigned_abs() * height.unsigned_abs()
    }

    /// The pixels in both `self` and `other`, if any.
    pub fn intersect(self, other: Self) -> Option<Self> {
        let rect = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (!rect.is_empty()).then_some(rect)
    }

    /// The pixels of `self` not in `cut`, as at most four disjoint
    /// rectangles: a full-width band above `cut`, one below, and the parts
    /// left and right of it in between.
    pub fn subtract(self, cut: Self) -> Pieces {
        let mut pieces = Pieces::default();
        let Some(inner) = self.intersect(cut) else {
            pieces.push(self);
            return pieces;
        };
        pieces.push(Self::new(self.left, self.top, self.right, inner.top));
        pieces.push(Self::new(self.left, inner.bottom, self.right, self.bottom));
        pieces.push(Self::new(self.left, inner.top, inner.left, inner.bottom));
        pieces.push(Self::new(inner.right, inner.top, self.right, inner.bottom));
        pieces
    }
}

/// Up to four rectangles, the result of one [`Rect::subtract`], kept on the
/// stack. Empty rectangles are dropped as they are pushed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pieces {
    rects: [Rect; 4],
    len: usize,
}

impl Pieces {
    fn push(&mut self, rect: Rect) {
        if !rect.is_empty() {
            self.rects[self.len] = rect;
            self.len += 1;
        }
    }

    /// The rectangles.
    pub fn as_slice(&self) -> &[Rect] {
        &self.rects[..self.len]
    }
}

/// What is left of a region: disjoint rectangles, unless the region was
/// started from overlapping displays (mirrored displays overlap), which
/// only means some pixels are counted twice.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Remaining {
    rects: Vec<Rect>,
}

/// More pieces than this and the tracker stops and answers that the region
/// can be seen, rather than spend more time: each cut can split every
/// piece in four.
pub const MAX_PIECES: usize = 512;

/// Why [`Remaining::cut`] stopped early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyPieces;

impl Remaining {
    /// The parts of `region` that lie on one of `displays`. With no display
    /// listed, the whole region: the tracker does not hide what it cannot
    /// place.
    pub fn on_displays(region: Rect, displays: &[Rect]) -> Self {
        if region.is_empty() {
            return Self::default();
        }
        if displays.is_empty() {
            return Self {
                rects: vec![region],
            };
        }
        Self {
            rects: displays
                .iter()
                .filter_map(|display| region.intersect(*display))
                .collect(),
        }
    }

    /// Take `cut` away.
    ///
    /// # Errors
    ///
    /// [`TooManyPieces`] when the region would split into more than
    /// [`MAX_PIECES`] rectangles; it is then left as it was before the cut.
    pub fn cut(&mut self, cut: Rect) -> Result<(), TooManyPieces> {
        if cut.is_empty() || !self.rects.iter().any(|rect| rect.intersect(cut).is_some()) {
            return Ok(());
        }
        let mut next = Vec::with_capacity(self.rects.len() + 3);
        for rect in &self.rects {
            next.extend_from_slice(rect.subtract(cut).as_slice());
            if next.len() > MAX_PIECES {
                return Err(TooManyPieces);
            }
        }
        self.rects = next;
        Ok(())
    }

    /// Whether nothing is left.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The pixels left, counting twice those of overlapping displays.
    #[cfg(test)]
    pub fn area(&self) -> u64 {
        self.rects.iter().map(|rect| rect.area()).sum()
    }

    /// The rectangles left.
    #[cfg(test)]
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: Rect = Rect::new(100, 100, 500, 400);

    fn remaining(region: Rect, cuts: &[Rect]) -> Remaining {
        let mut remaining = Remaining::on_displays(region, &[]);
        for cut in cuts {
            remaining.cut(*cut).unwrap();
        }
        remaining
    }

    /// Whether no two rectangles share a pixel.
    fn disjoint(rects: &[Rect]) -> bool {
        rects.iter().enumerate().all(|(index, rect)| {
            rects[index + 1..]
                .iter()
                .all(|other| rect.intersect(*other).is_none())
        })
    }

    #[test]
    fn empty_rectangles_hold_no_pixel() {
        assert!(Rect::new(0, 0, 0, 10).is_empty());
        assert!(Rect::new(0, 0, 10, 0).is_empty());
        assert!(Rect::new(10, 0, 0, 10).is_empty());
        assert_eq!(Rect::new(10, 0, 0, 10).area(), 0);
        assert_eq!(REGION.area(), 400 * 300);
    }

    #[test]
    fn the_area_of_the_widest_rectangle_does_not_overflow() {
        let all = Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
        assert_eq!(all.area(), u64::from(u32::MAX) * u64::from(u32::MAX));
    }

    #[test]
    fn touching_rectangles_do_not_intersect() {
        let left = Rect::new(0, 0, 10, 10);
        let right = Rect::new(10, 0, 20, 10);
        assert_eq!(left.intersect(right), None);
        assert_eq!(
            left.intersect(Rect::new(5, 5, 50, 50)),
            Some(Rect::new(5, 5, 10, 10))
        );
    }

    #[test]
    fn a_cut_elsewhere_leaves_the_region_whole() {
        let left = remaining(REGION, &[Rect::new(0, 0, 50, 50)]);
        assert_eq!(left.rects(), [REGION]);
    }

    #[test]
    fn a_cut_over_everything_leaves_nothing() {
        assert!(remaining(REGION, &[Rect::new(0, 0, 1000, 1000)]).is_empty());
        assert!(remaining(REGION, &[REGION]).is_empty());
    }

    #[test]
    fn a_cut_in_the_middle_leaves_a_frame_of_four_pieces() {
        let left = remaining(REGION, &[Rect::new(200, 200, 300, 300)]);
        assert_eq!(left.rects().len(), 4);
        assert_eq!(left.area(), REGION.area() - 100 * 100);
        assert!(disjoint(left.rects()));
    }

    #[test]
    fn a_partial_cover_keeps_the_rest() {
        // The left half is covered.
        let left = remaining(REGION, &[Rect::new(0, 0, 300, 1000)]);
        assert_eq!(left.rects(), [Rect::new(300, 100, 500, 400)]);
        // A one-pixel strip still counts.
        let strip = remaining(REGION, &[Rect::new(0, 0, 499, 1000)]);
        assert_eq!(strip.area(), 300);
    }

    #[test]
    fn several_windows_together_can_cover_the_region() {
        let halves = [Rect::new(0, 0, 300, 1000), Rect::new(300, 0, 1000, 1000)];
        assert!(remaining(REGION, &halves).is_empty());
        // Four overlapping quarters, in any order.
        let quarters = [
            Rect::new(90, 90, 320, 260),
            Rect::new(280, 90, 510, 260),
            Rect::new(90, 240, 320, 410),
            Rect::new(280, 240, 510, 410),
        ];
        assert!(remaining(REGION, &quarters).is_empty());
        let mut reversed = quarters;
        reversed.reverse();
        assert!(remaining(REGION, &reversed).is_empty());
        // Without the last quarter, exactly its own part is left.
        let left = remaining(REGION, &quarters[..3]);
        assert_eq!(left.area(), (500 - 320) * (400 - 260));
        assert!(disjoint(left.rects()));
    }

    #[test]
    fn a_gap_between_two_windows_keeps_the_region_visible() {
        let left = remaining(
            REGION,
            &[Rect::new(0, 0, 299, 1000), Rect::new(300, 0, 1000, 1000)],
        );
        assert_eq!(left.rects(), [Rect::new(299, 100, 300, 400)]);
    }

    #[test]
    fn negative_coordinates_work_like_any_other() {
        let region = Rect::new(-1920, -200, -1000, 400);
        let left = remaining(region, &[Rect::new(-2000, -300, -1500, 500)]);
        assert_eq!(left.rects(), [Rect::new(-1500, -200, -1000, 400)]);
        assert!(remaining(region, &[Rect::new(-1920, -200, -1000, 400)]).is_empty());
    }

    #[test]
    fn only_the_parts_on_a_display_are_kept() {
        // Two displays side by side, the second one left of the primary
        // and lower; the region straddles both and the gap above the
        // second one.
        let primary = Rect::new(0, 0, 1920, 1080);
        let second = Rect::new(-1280, 200, 0, 1224);
        let region = Rect::new(-400, 0, 400, 600);
        let on = Remaining::on_displays(region, &[primary, second]);
        assert_eq!(
            on.rects(),
            [Rect::new(0, 0, 400, 600), Rect::new(-400, 200, 0, 600)]
        );
        assert_eq!(on.area(), 400 * 600 + 400 * 400);
    }

    #[test]
    fn a_region_off_every_display_is_empty() {
        let primary = Rect::new(0, 0, 1920, 1080);
        assert!(Remaining::on_displays(Rect::new(3000, 0, 3500, 500), &[primary]).is_empty());
    }

    #[test]
    fn with_no_display_known_the_whole_region_is_kept() {
        assert_eq!(Remaining::on_displays(REGION, &[]).rects(), [REGION]);
        assert!(Remaining::on_displays(Rect::new(0, 0, 0, 5), &[]).is_empty());
    }

    #[test]
    fn windows_spanning_two_displays_cover_both_parts() {
        let primary = Rect::new(0, 0, 1920, 1080);
        let second = Rect::new(1920, 0, 4480, 1440);
        let region = Rect::new(1800, 100, 2100, 300);
        let mut on = Remaining::on_displays(region, &[primary, second]);
        assert_eq!(on.rects().len(), 2);
        on.cut(Rect::new(1700, 50, 2000, 350)).unwrap();
        assert_eq!(on.rects(), [Rect::new(2000, 100, 2100, 300)]);
        on.cut(Rect::new(1990, 0, 2200, 400)).unwrap();
        assert!(on.is_empty());
    }

    #[test]
    fn an_empty_cut_changes_nothing() {
        let left = remaining(REGION, &[Rect::new(200, 200, 200, 300)]);
        assert_eq!(left.rects(), [REGION]);
    }

    #[test]
    fn too_many_pieces_stop_the_cut_and_keep_the_region() {
        let mut left = Remaining::on_displays(Rect::new(0, 0, 10_000, 10_000), &[]);
        let mut stopped = false;
        // A grid of one-pixel holes splits the region into ever more
        // pieces.
        'grid: for y in 0..40 {
            for x in 0..40 {
                let (x, y) = (x * 200 + 100, y * 200 + 100);
                let before = left.clone();
                if left.cut(Rect::new(x, y, x + 1, y + 1)) == Err(TooManyPieces) {
                    assert_eq!(left, before);
                    stopped = true;
                    break 'grid;
                }
            }
        }
        assert!(stopped);
        assert!(left.rects().len() <= MAX_PIECES);
        assert!(!left.is_empty());
    }

    #[test]
    fn subtracting_keeps_every_pixel_outside_the_cut_exactly_once() {
        // Every placement of a 3×3 cut around a 4×4 region, checked pixel
        // by pixel.
        let region = Rect::new(0, 0, 4, 4);
        for top in -4..6 {
            for left in -4..6 {
                let cut = Rect::new(left, top, left + 3, top + 3);
                let pieces = region.subtract(cut);
                let pieces = pieces.as_slice();
                assert!(disjoint(pieces), "{cut:?}");
                for y in 0..4 {
                    for x in 0..4 {
                        let pixel = Rect::new(x, y, x + 1, y + 1);
                        let in_cut = pixel.intersect(cut).is_some();
                        let kept = pieces
                            .iter()
                            .filter(|p| p.intersect(pixel).is_some())
                            .count();
                        assert_eq!(kept, usize::from(!in_cut), "{cut:?} at {x},{y}");
                    }
                }
            }
        }
    }
}
