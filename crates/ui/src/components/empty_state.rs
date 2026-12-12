//! Empty state: what a panel shows when it has nothing to list, and why.

use gpui::{div, prelude::*, Div, FontWeight, SharedString};

use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Widest an empty state's text runs, in logical pixels.
const MAX_WIDTH: f32 = 260.0;

/// A centred column with `title` and a one-sentence `detail`. The caller
/// may append an action, such as a button.
pub fn empty_state(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS))
        .py(px(spacing::M))
        .child(
            div()
                .max_w(px(MAX_WIDTH))
                .text_center()
                .text_size(px(font_size::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text_muted)
                .child(title.into()),
        )
        .child(
            div()
                .max_w(px(MAX_WIDTH))
                .text_center()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(detail.into()),
        )
}
