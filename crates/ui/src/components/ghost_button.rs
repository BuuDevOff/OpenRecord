//! Quiet button: a compact control with no fill until the pointer is over
//! it, for secondary actions inside panels (close, hide, manage) and for
//! toggles that open a surface.

use gpui::{div, prelude::*, Div, ElementId, FontWeight, Hsla, Stateful};

use super::panel::rim;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Height of a quiet button, in logical pixels.
pub const GHOST_HEIGHT: f32 = 28.0;

/// Line box of a quiet button's label, and of text set on the same row.
///
/// GPUI rounds the default line box (font size times the golden ratio) to
/// whole pixels: 19 px for the 12 px label. Centred in the 28 px button it
/// starts on a half pixel, layout rounding moves it to the pixel above,
/// and its baseline lands 1 px above the 11 px captions beside it
/// (measured on Windows at 100 %). An even line box centres on a whole
/// pixel, so both baselines meet.
pub const GHOST_LINE_HEIGHT: f32 = 20.0;

/// A quiet button. It has no label argument: the caller adds children.
///
/// - `selected` marks the surface it opens as open: accent text on raised
///   glass with the accent edge.
/// - `disabled` dims it and drops the hover state; the caller should then
///   attach no click handler.
///
/// The caller attaches `.on_click(...)` and the accessibility properties.
pub fn ghost_button(
    id: impl Into<ElementId>,
    selected: bool,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let clear = Hsla {
        a: 0.0,
        ..palette.border
    };
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS + 2.0))
        .h(px(GHOST_HEIGHT))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .border_1()
        .text_size(px(font_size::CAPTION + 1.0))
        .line_height(px(GHOST_LINE_HEIGHT))
        // One weight in every state, so selecting never shifts the layout.
        .font_weight(FontWeight::MEDIUM);

    let styled = if selected {
        base.bg(palette.raised)
            .border_color(palette.shared.accent_edge)
            .text_color(palette.accent_text)
            .shadow(vec![rim(palette.specular)])
    } else {
        base.border_color(clear).text_color(palette.text_muted)
    };

    if disabled {
        return styled.opacity(0.45);
    }
    let hover_bg = palette.raised_hover;
    // A selected button keeps its accent text under the pointer.
    let hover_text = if selected {
        palette.accent_text
    } else {
        palette.text
    };
    styled
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg).text_color(hover_text))
}
