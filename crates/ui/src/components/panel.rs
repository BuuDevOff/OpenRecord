//! Glass panels and section headers.

use gpui::{div, prelude::*, Div, FontWeight, SharedString};

use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// A translucent panel with a thin light border and rounded corners.
pub fn glass_panel(palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .p(px(spacing::M))
        .bg(palette.panel)
        .border_1()
        .border_color(palette.border)
        .rounded(px(radius::LG))
}

/// Small uppercase-style title at the top of a panel, with optional
/// right-aligned metadata.
pub fn section_header(
    title: impl Into<SharedString>,
    meta: Option<SharedString>,
    palette: &Palette,
) -> Div {
    let row = div().flex().items_center().justify_between().child(
        div()
            .text_size(px(font_size::CAPTION))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_muted)
            .child(title.into()),
    );
    match meta {
        Some(meta) => row.child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(meta),
        ),
        None => row,
    }
}
