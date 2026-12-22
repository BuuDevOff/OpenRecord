//! The keyboard focus ring, the one every view draws around a control
//! the keyboard moved focus to (`docs/design/visual-direction.md`,
//! "Settings", focus ring). Its width and offset are design tokens
//! ([`crate::tokens::focus`]).

use gpui::{div, prelude::*, Div};

use crate::theme::Palette;
use crate::tokens::focus::{RING_OFFSET, RING_WIDTH};
use crate::tokens::px;

/// How far a ring reaches outside its control: containers that clip leave
/// this much room around their content.
pub const RING_ROOM: f32 = RING_OFFSET + RING_WIDTH;

/// The keyboard focus ring of a control with corner radius `radius` and a
/// border `border` px wide: a band of [`RING_WIDTH`] in
/// `Palette::focus_ring`, [`RING_OFFSET`] outside the border and
/// concentric with the corners. Add it as the last child of a
/// `relative()` control while the keyboard moved focus there.
///
/// It is a child laid over the control rather than a style: a border
/// colour alone barely changes on a primary button or a switch that is
/// on, whose border is violet already, and a spread shadow would show
/// through translucent glass.
pub fn focus_ring(radius: f32, border: f32, palette: &Palette) -> Div {
    // Offsets count from inside the control's border.
    let outset = px(-(border + RING_ROOM));
    let ring = div();
    // Headless tests find the control the keyboard is on by its ring.
    #[cfg(test)]
    let ring = ring.debug_selector(|| "focus-ring".to_owned());
    ring.absolute()
        .top(outset)
        .left(outset)
        .right(outset)
        .bottom(outset)
        .rounded(px(radius + RING_ROOM))
        .border(px(RING_WIDTH))
        .border_color(palette.focus_ring)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_room_is_the_offset_and_the_band() {
        assert!((RING_ROOM - 3.0).abs() < f32::EPSILON);
    }
}
