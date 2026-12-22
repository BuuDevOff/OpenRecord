//! Safe areas of the canvas (ADR-0119): the action safe and title safe
//! rectangles, centred on the canvas, with the 16:9 sizes SMPTE ST 2046-1
//! and EBU R 95 are commonly cited for.
//!
//! Action safe keeps 93 % of the width and of the height, title safe
//! 90 %: what must be seen, such as text, stays inside title safe, and
//! what matters stays inside action safe, on a screen that crops the
//! picture's edges. While they are shown, their edges are lines a box
//! snaps to.

use openrecord_domain::canvas::Size;
use openrecord_domain::scene::RectF;

/// One of the two safe areas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeArea {
    /// Where action that matters stays.
    Action,
    /// Where text and graphics stay.
    Title,
}

impl SafeArea {
    /// Both, the larger first.
    pub const ALL: [Self; 2] = [Self::Action, Self::Title];

    /// The share of the canvas's width and height it keeps.
    #[must_use]
    pub fn share(self) -> f64 {
        match self {
            Self::Action => 0.93,
            Self::Title => 0.90,
        }
    }

    /// Its rectangle on a canvas of `canvas` pixels, centred.
    #[must_use]
    pub fn rect(self, canvas: Size) -> RectF {
        let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
        let share = self.share();
        let (inner_width, inner_height) = (width * share, height * share);
        RectF::new(
            (width - inner_width) / 2.0,
            (height - inner_height) / 2.0,
            inner_width,
            inner_height,
        )
    }
}

/// The vertical and horizontal edges of both safe areas on a canvas of
/// `canvas` pixels: the lines a box snaps to while they are shown.
#[must_use]
pub fn safe_lines(canvas: Size) -> (Vec<f64>, Vec<f64>) {
    let mut xs = Vec::with_capacity(4);
    let mut ys = Vec::with_capacity(4);
    for area in SafeArea::ALL {
        let rect = area.rect(canvas);
        xs.extend([rect.x, rect.x + rect.width]);
        ys.extend([rect.y, rect.y + rect.height]);
    }
    (xs, ys)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Size = Size::new(1920, 1080);

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn action_safe_keeps_93_percent_and_title_safe_90() {
        let action = SafeArea::Action.rect(HD);
        assert!(close(action.x, 67.2) && close(action.y, 37.8));
        assert!(close(action.width, 1785.6) && close(action.height, 1004.4));
        let title = SafeArea::Title.rect(HD);
        assert!(close(title.x, 96.0) && close(title.y, 54.0));
        assert!(close(title.width, 1728.0) && close(title.height, 972.0));
    }

    #[test]
    fn both_are_centred_and_title_safe_is_inside_action_safe() {
        for canvas in [
            HD,
            Size::new(1080, 1920),
            Size::new(1080, 1080),
            Size::new(3, 7),
        ] {
            let (width, height) = (f64::from(canvas.width), f64::from(canvas.height));
            let action = SafeArea::Action.rect(canvas);
            let title = SafeArea::Title.rect(canvas);
            for rect in [action, title] {
                assert!(close(rect.x * 2.0 + rect.width, width));
                assert!(close(rect.y * 2.0 + rect.height, height));
            }
            assert!(title.x > action.x && title.y > action.y);
            assert!(title.x + title.width < action.x + action.width);
            assert!(title.y + title.height < action.y + action.height);
        }
    }

    #[test]
    fn the_snap_lines_are_the_four_edges_of_each() {
        let (xs, ys) = safe_lines(HD);
        assert_eq!(xs.len(), 4);
        assert_eq!(ys.len(), 4);
        for (expected, got) in [67.2, 1852.8, 96.0, 1824.0].iter().zip(&xs) {
            assert!(close(*expected, *got), "{expected} != {got}");
        }
        for (expected, got) in [37.8, 1042.2, 54.0, 1026.0].iter().zip(&ys) {
            assert!(close(*expected, *got), "{expected} != {got}");
        }
    }
}
