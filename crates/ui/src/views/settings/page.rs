//! The page side of the Settings tab: the header every page starts with,
//! and the page of each category.

use gpui::{div, prelude::*, Div, FontWeight, SharedString};

use super::category::SettingsCategory;
use crate::components::{glass_panel, section_header};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Widest a page grows, so lines stay readable on wide windows.
const MAX_WIDTH: f32 = 720.0;

/// The title of a page and the line that says what it covers.
pub(super) fn page_header(
    title: impl Into<SharedString>,
    summary: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .child(
            div()
                .text_size(px(font_size::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(font_size::BODY))
                .text_color(palette.text_muted)
                .child(summary.into()),
        )
}

/// The page of `category`. No category has settings yet: each page says
/// so instead of showing controls that do nothing.
pub(super) fn render(category: SettingsCategory, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::L))
        .w_full()
        .max_w(px(MAX_WIDTH))
        .child(page_header(category.label(), category.summary(), palette))
        .child(
            glass_panel(palette)
                .child(section_header("Not available yet", None, palette))
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child("These settings arrive with the feature they configure."),
                ),
        )
}
