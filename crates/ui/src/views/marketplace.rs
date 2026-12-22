//! Marketplace tab (TASK.md 11.9, §12). Not implemented yet.

use gpui::{div, prelude::*, AnyElement, FontWeight};

use crate::components::{glass_panel, section_header};
use crate::locale::{self, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// The categories plugins will come in, in the order the tab shows them.
const CATEGORIES: [Key; 5] = [
    Key::MarketplaceSources,
    Key::MarketplaceAudioEffects,
    Key::MarketplaceWidgets,
    Key::MarketplaceDestinations,
    Key::MarketplaceThemes,
];

/// Render the Marketplace tab, in the language the interface speaks.
pub fn render(palette: &Palette) -> AnyElement {
    render_in(locale::current(), palette)
}

/// Render the Marketplace tab in `language`.
fn render_in(language: Language, palette: &Palette) -> AnyElement {
    let mut chips = div().flex().gap(px(spacing::S));
    for name in categories(language) {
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
                .child(text(Key::MarketplaceTitle, language)),
        )
        .child(chips)
        .child(
            glass_panel(palette)
                .max_w(px(640.0))
                .child(section_header(
                    text(Key::MarketplaceNotYet, language),
                    None,
                    palette,
                ))
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(text(Key::MarketplaceBody, language)),
                )
                .child(
                    div()
                        .p(px(spacing::S))
                        .rounded(px(radius::SM))
                        .bg(palette.panel_strong)
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child(text(Key::MarketplaceSandbox, language)),
                ),
        )
        .into_any_element()
}

/// The names of the categories in `language`.
fn categories(language: Language) -> [&'static str; 5] {
    CATEGORIES.map(|key| text(key, language))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_categories_are_named_in_the_language_of_the_interface() {
        assert_eq!(
            categories(Language::English),
            [
                "Sources",
                "Audio effects",
                "Widgets",
                "Destinations",
                "Themes"
            ]
        );
        assert_eq!(
            categories(Language::French),
            [
                "Sources",
                "Effets audio",
                "Widgets",
                "Destinations",
                "Thèmes"
            ]
        );
        assert_eq!(
            text(Key::MarketplaceNotYet, Language::French),
            "Pas encore disponible"
        );
    }
}
