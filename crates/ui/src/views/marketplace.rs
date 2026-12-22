//! Marketplace tab (TASK.md 11.9, §12, ADR-0290): what stands between
//! this build and browsing plugins, and the way to install one that is
//! already on the computer.
//!
//! Browsing needs a registry: Open Record has none of its own yet, and
//! this build connects to none, even one the user's trust file names
//! (ADR-0233). The tab says which of the two it is, from what the plugin
//! catalog holds in memory; it opens no connection and reads no file. Its
//! button opens Settings > Plugins, where a plugin is installed from its
//! files.

use gpui::{div, prelude::*, Context, EventEmitter, FocusHandle, FontWeight, Window};

use crate::components::{button, focus_ring, glass_panel, section_header, ButtonKind};
use crate::locale::{self, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{font_size, px, radius, spacing};

/// The categories plugins will come in, in the order the tab shows them.
const CATEGORIES: [Key; 5] = [
    Key::MarketplaceSources,
    Key::MarketplaceAudioEffects,
    Key::MarketplaceWidgets,
    Key::MarketplaceDestinations,
    Key::MarketplaceThemes,
];

/// The width of the button's own border, which its focus ring follows.
const BUTTON_BORDER: f32 = 1.0;

/// What the tab asks of the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MarketplaceEvent {
    /// Show Settings > Plugins.
    OpenPlugins,
}

/// Why nothing can be browsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// This build has no plugin host.
    NoPlugins,
    /// No registry is set up.
    NoRegistry,
    /// The user's trust file names a registry, which this build cannot
    /// reach.
    CannotBrowse,
}

impl Standing {
    /// Where the plugin catalog of the services stands.
    fn of(services: Option<&UiServices>) -> Self {
        match services.and_then(|services| services.plugins.as_ref()) {
            None => Self::NoPlugins,
            Some(catalog) if catalog.trust().registry => Self::CannotBrowse,
            Some(_) => Self::NoRegistry,
        }
    }

    /// The panel's title and its lines.
    const fn lines(self) -> (Key, &'static [Key]) {
        match self {
            Self::NoPlugins => (Key::MarketplaceNoRegistry, &[Key::PluginsUnavailable]),
            Self::NoRegistry => (
                Key::MarketplaceNoRegistry,
                &[Key::MarketplaceNoRegistryBody, Key::MarketplaceFromFile],
            ),
            Self::CannotBrowse => (
                Key::MarketplaceCannotBrowse,
                &[Key::MarketplaceCannotBrowseBody, Key::MarketplaceFromFile],
            ),
        }
    }
}

/// The Marketplace tab.
#[derive(Debug)]
pub(super) struct MarketplaceView {
    /// The focus of its button.
    open_focus: FocusHandle,
}

impl EventEmitter<MarketplaceEvent> for MarketplaceView {}

impl MarketplaceView {
    pub(super) fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            open_focus: cx.focus_handle().tab_stop(true),
        }
    }
}

impl Render for MarketplaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let standing = Standing::of(cx.try_global::<UiServices>());
        let (title, lines) = standing.lines();
        let mut chips = div().flex().flex_wrap().gap(px(spacing::S));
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
        let mut panel = glass_panel(&palette).max_w(px(640.0)).child(section_header(
            text(title, language),
            None,
            &palette,
        ));
        for line in lines {
            panel = panel.child(
                div()
                    .text_color(palette.text_muted)
                    .child(text(*line, language)),
            );
        }
        if standing != Standing::NoPlugins {
            let ringed = window.last_input_was_keyboard() && self.open_focus.is_focused(window);
            let open = button(
                "marketplace-open-plugins",
                text(Key::MarketplaceOpenPlugins, language),
                ButtonKind::Secondary,
                false,
                &palette,
            )
            .track_focus(&self.open_focus)
            .when(ringed, |open| {
                open.relative()
                    .child(focus_ring(radius::MD, BUTTON_BORDER, &palette))
            })
            .on_click(cx.listener(|_, _, _, cx| cx.emit(MarketplaceEvent::OpenPlugins)));
            #[cfg(test)]
            let open = open.debug_selector(|| "marketplace-open-plugins".to_owned());
            panel = panel
                .child(
                    div()
                        .p(px(spacing::S))
                        .rounded(px(radius::SM))
                        .bg(palette.panel_strong)
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child(text(Key::MarketplaceRights, language)),
                )
                .child(div().flex().child(open));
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
            .child(panel)
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_muted)
                    .child(text(Key::MarketplacePlanned, language)),
            )
            .child(chips)
    }
}

/// The names of the categories in `language`.
fn categories(language: Language) -> [&'static str; 5] {
    CATEGORIES.map(|key| text(key, language))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::plugin_host::PluginTrust;
    use openrecord_application::services::plugin_catalog::PluginCatalog;
    use openrecord_application::stand_ins::InMemoryPluginHost;
    use openrecord_domain::plugin::PluginVersion;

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
    }

    #[test]
    fn the_tab_says_what_stands_between_this_build_and_a_registry() {
        assert_eq!(Standing::of(None), Standing::NoPlugins);
        let mut services = UiServices::in_memory();
        assert_eq!(Standing::of(Some(&services)), Standing::NoPlugins);
        let host = Arc::new(InMemoryPluginHost::default());
        services.plugins = Some(Arc::new(PluginCatalog::new(
            host.clone(),
            PluginVersion::new(0, 1, 0),
        )));
        assert_eq!(Standing::of(Some(&services)), Standing::NoRegistry);
        host.set_trust(PluginTrust {
            publishers: 0,
            registry: true,
        });
        assert_eq!(Standing::of(Some(&services)), Standing::CannotBrowse);
        for language in Language::ALL {
            let said = [
                Standing::NoPlugins,
                Standing::NoRegistry,
                Standing::CannotBrowse,
            ]
            .map(|standing| text(standing.lines().1[0], language));
            assert_ne!(said[0], said[1]);
            assert_ne!(said[1], said[2]);
        }
    }
}
