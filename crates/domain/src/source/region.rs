//! The part of a display that a display source keeps (ADR-0196).
//!
//! A [`SourceRegion`] is a rectangle of the captured display, in the
//! display's own physical pixels with the origin at its top-left corner.
//! Every edge lies on an even pixel, so the 4:2:0 encoders never split a
//! chroma sample at the region's edge. [`SourceRegion::snapped`] turns
//! any rectangle into one by moving its edges inwards, so a snapped
//! region never shows a pixel outside the rectangle the user chose.
//!
//! The domain does not know how large a display is: the picker checks a
//! region against the display it was drawn on ([`SourceRegion::fits`]),
//! and the capture adapter clamps it to the display it opens (ADR-0107).

use crate::canvas::Size;
use crate::scene::limits::MAX_EDGE;

/// A rectangle of a captured display, on even pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceRegion {
    /// Left edge, even.
    pub x: u32,
    /// Top edge, even.
    pub y: u32,
    /// Width, even and at least 2.
    pub width: u32,
    /// Height, even and at least 2.
    pub height: u32,
}

/// Why a rectangle cannot be a display source's region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionProblem {
    /// No pixel is left once the edges are on even pixels.
    Empty,
    /// An edge is on an odd pixel.
    Odd,
    /// The right or bottom edge is past 16384 pixels.
    TooLarge,
}

impl SourceRegion {
    /// A region of `width` × `height` pixels whose top-left corner is at
    /// (`x`, `y`), as given: check it with [`SourceRegion::problem`].
    #[must_use]
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The rectangle from (`x`, `y`) of `width` × `height` with its edges
    /// moved inwards to even pixels: the left and top edges up, the right
    /// and bottom edges down. `None` when nothing is left.
    #[must_use]
    pub fn snapped(x: u32, y: u32, width: u32, height: u32) -> Option<Self> {
        let right = u64::from(x) + u64::from(width);
        let bottom = u64::from(y) + u64::from(height);
        let left = u64::from(x).next_multiple_of(2);
        let top = u64::from(y).next_multiple_of(2);
        let right = right - right % 2;
        let bottom = bottom - bottom % 2;
        if right <= left || bottom <= top {
            return None;
        }
        Some(Self::new(
            u32::try_from(left).ok()?,
            u32::try_from(top).ok()?,
            u32::try_from(right - left).ok()?,
            u32::try_from(bottom - top).ok()?,
        ))
    }

    /// One past the right edge. Never overflows.
    #[must_use]
    pub fn right(self) -> u64 {
        u64::from(self.x) + u64::from(self.width)
    }

    /// One past the bottom edge. Never overflows.
    #[must_use]
    pub fn bottom(self) -> u64 {
        u64::from(self.y) + u64::from(self.height)
    }

    /// Why the region cannot be stored, if it cannot.
    #[must_use]
    pub fn problem(self) -> Option<RegionProblem> {
        if self.width == 0 || self.height == 0 {
            Some(RegionProblem::Empty)
        } else if [self.x, self.y, self.width, self.height]
            .iter()
            .any(|edge| edge % 2 != 0)
        {
            Some(RegionProblem::Odd)
        } else if self.right() > u64::from(MAX_EDGE) || self.bottom() > u64::from(MAX_EDGE) {
            Some(RegionProblem::TooLarge)
        } else {
            None
        }
    }

    /// Whether the region lies entirely inside a display of `size`.
    #[must_use]
    pub fn fits(self, size: Size) -> bool {
        self.right() <= u64::from(size.width) && self.bottom() <= u64::from(size.height)
    }

    /// Whether the region is the whole of a display of `size`, which is
    /// the same as having no region.
    #[must_use]
    pub fn covers(self, size: Size) -> bool {
        self.x == 0 && self.y == 0 && self.width == size.width && self.height == size.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_moves_every_edge_inwards_to_an_even_pixel() {
        assert_eq!(
            SourceRegion::snapped(101, 51, 200, 99),
            Some(SourceRegion::new(102, 52, 198, 98))
        );
        assert_eq!(
            SourceRegion::snapped(100, 50, 200, 100),
            Some(SourceRegion::new(100, 50, 200, 100))
        );
        let snapped = SourceRegion::snapped(7, 9, 13, 17).unwrap();
        assert!(snapped.x >= 7 && snapped.y >= 9);
        assert!(snapped.right() <= 20 && snapped.bottom() <= 26);
        assert_eq!(snapped.problem(), None);
    }

    #[test]
    fn a_rectangle_thinner_than_two_pixels_snaps_to_nothing() {
        assert_eq!(SourceRegion::snapped(1, 0, 2, 10), None);
        assert_eq!(SourceRegion::snapped(0, 0, 0, 10), None);
        assert_eq!(SourceRegion::snapped(0, 0, 1, 1), None);
        assert_eq!(
            SourceRegion::snapped(0, 0, 2, 2),
            Some(SourceRegion::new(0, 0, 2, 2))
        );
    }

    #[test]
    fn snapping_never_overflows() {
        let snapped = SourceRegion::snapped(u32::MAX - 3, 0, u32::MAX, 4).unwrap();
        assert_eq!(snapped.x, u32::MAX - 3);
        assert_eq!(snapped.width % 2, 0);
        assert_eq!(snapped.problem(), Some(RegionProblem::TooLarge));
    }

    #[test]
    fn problems_name_the_first_rule_broken() {
        assert_eq!(
            SourceRegion::new(0, 0, 0, 4).problem(),
            Some(RegionProblem::Empty)
        );
        assert_eq!(
            SourceRegion::new(1, 0, 4, 4).problem(),
            Some(RegionProblem::Odd)
        );
        assert_eq!(
            SourceRegion::new(0, 0, 4, 3).problem(),
            Some(RegionProblem::Odd)
        );
        assert_eq!(
            SourceRegion::new(MAX_EDGE - 2, 0, 4, 4).problem(),
            Some(RegionProblem::TooLarge)
        );
        assert_eq!(SourceRegion::new(MAX_EDGE - 4, 0, 4, 4).problem(), None);
    }

    #[test]
    fn a_region_fits_a_display_up_to_its_last_pixel() {
        let display = Size::new(2560, 1440);
        assert!(SourceRegion::new(0, 0, 2560, 1440).fits(display));
        assert!(SourceRegion::new(2558, 1438, 2, 2).fits(display));
        assert!(!SourceRegion::new(2560, 0, 2, 2).fits(display));
        assert!(!SourceRegion::new(0, 1000, 2, 442).fits(display));
        assert!(SourceRegion::new(0, 0, 2560, 1440).covers(display));
        assert!(!SourceRegion::new(0, 0, 2558, 1440).covers(display));
    }
}
