//! Marketplace tab (TASK.md 11.9, §12). Not implemented yet.

use gpui::{div, prelude::*, AnyElement, FontWeight};

use crate::components::{glass_panel, section_header};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

const CATEGORIES: [&str; 5] = [
    "Sources",
    "Audio effects",
    "Widgets",
    "Destinations",
    "Themes",
];

/// Render the Marketplace tab.
pub fn render(palette: &Palette) -> AnyElement {
    let mut chips = div().flex().gap(px(spacing::S));
    for name in CATEGORIES {
        chips = chips.child(
            div()
                .px(px(spacing::M))
                .h(px(28.0))
                .flex()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(palette.border)
                .text_color(palette.text_muted)
                .child(name),
        );
    }
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(
            div()
                .text_size(px(font_size::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Marketplace"),
        )
        .child(chips)
        .child(
            glass_panel(palette)
                .max_w(px(640.0))
                .child(section_header("NOT IMPLEMENTED YET", None, palette))
                .child(div().text_color(palette.text_muted).child(
                    "Browsing, installing and updating plugins needs the plugin host, \
                     signed packages and a trusted registry (TASK.md section 12). \
                     Nothing is downloaded or installed from this tab today.",
                ))
                .child(
                    div()
                        .p(px(spacing::S))
                        .rounded(px(radius::SM))
                        .bg(palette.panel_strong)
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child("Plugins will run sandboxed and declare their permissions."),
                ),
        )
        .into_any_element()
}
