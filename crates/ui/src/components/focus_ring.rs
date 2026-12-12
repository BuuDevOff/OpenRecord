//! The keyboard focus ring, shared by views that draw their own focus
//! (`docs/design/visual-direction.md`, "Settings", focus ring).
//!
//! Settings keeps its own private copy of this helper
//! (`views/settings/page.rs`); this one serves the other views.

use gpui::{div, prelude::*, Div};

use crate::theme::Palette;
use crate::tokens::px;

/// Width of the ring.
const RING_WIDTH: f32 = 2.0;
/// Gap between a control's border and its ring.
const RING_GAP: f32 = 1.0;
/// How far a ring reaches outside its control: containers that clip leave
/// this much room around their content.
pub const RING_ROOM: f32 = RING_GAP + RING_WIDTH;

/// The keyboard focus ring of a control with corner radius `radius` and a
/// border `border` px wide: a 2 px band in `Palette::focus_ring`, 1 px
/// outside the border and concentric with the corners. Add it as the last
/// child of a `relative()` control while the keyboard moved focus there.
pub fn focus_ring(radius: f32, border: f32, palette: &Palette) -> Div {
    // Offsets count from inside the control's border.
    let outset = px(-(border + RING_ROOM));
    div()
        .absolute()
        .top(outset)
        .left(outset)
        .right(outset)
        .bottom(outset)
        .rounded(px(radius + RING_ROOM))
        // `RING_WIDTH`.
        .border_2()
        .border_color(palette.focus_ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_room_is_the_gap_and_the_band() {
        assert!((RING_ROOM - 3.0).abs() < f32::EPSILON);
    }
}
