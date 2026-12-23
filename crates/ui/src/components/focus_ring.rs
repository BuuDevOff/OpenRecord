//! The keyboard focus ring, the one every view draws around a control
//! the keyboard moved focus to (`docs/design/visual-direction.md`,
//! "Settings", focus ring). Its width and offset are design tokens
//! ([`crate::tokens::focus`]).

use gpui::{div, prelude::*, App, Div, ElementId, FocusHandle, MouseButton, Stateful, Window};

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

/// The focus of a Tab stop its view keeps no handle for, such as a chip
/// drawn once per platform: kept under `key`, once per view, while the
/// control is drawn frame after frame.
pub fn kept_focus(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true))
        .read(cx)
        .clone()
}

/// `element`, a control of corner radius `corner` with a 1 px border, as a
/// Tab stop with the focus ring; its focus is [`kept_focus`] under `key`.
/// A press leaves the focus where it is.
pub fn tab_stop(
    element: Stateful<Div>,
    key: impl Into<ElementId>,
    corner: f32,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let focus = kept_focus((key.into(), "focus"), window, cx);
    let element =
        element
            .relative()
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            });
    if focus.is_focused(window) && window.last_input_was_keyboard() {
        element.child(focus_ring(corner, 1.0, palette))
    } else {
        element
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_room_is_the_offset_and_the_band() {
        assert!((RING_ROOM - 3.0).abs() < f32::EPSILON);
    }
}
