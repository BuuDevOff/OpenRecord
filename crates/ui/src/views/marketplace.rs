//! Marketplace tab (TASK.md 11.9, §12, ADR-0290, ADR-0320): the plugins
//! of Open Record's registry or of the one the user's trust file names
//! ([`discover`], [`details`]), those of this computer ([`mine`]), or what
//! stands between this build and browsing, and the way to install a plugin
//! that is already on the computer.
//!
//! It opens no connection by itself, and reads only the user's own list. Its button opens
//! Settings > Plugins, where a plugin is installed from its files and
//! where installed ones are updated, taken back and uninstalled.

mod browse;
mod card;
mod details;
mod discover;
mod head;
mod look;
mod mine;
mod news;
mod pictures;
mod shelves;
mod strip;

use std::path::PathBuf;

use gpui::{
    div, prelude::*, Context, Div, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Pixels,
    Point, ScrollHandle, Window,
};

pub(super) use self::browse::why;
use self::browse::RegistryBrowser;
use crate::components::{button, focus_ring, glass_panel, section_header, ButtonKind};
use crate::locale::{self, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MarketplaceEvent {
    /// Show Settings > Plugins.
    OpenPlugins,
    /// Show Settings > Plugins asking about the package downloaded into
    /// this folder.
    Review(PathBuf),
}

/// Why nothing can be browsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The plugin host could not be opened, so nothing is known of the
    /// plugins or of a registry.
    NoPlugins,
    /// No registry is set up.
    NoRegistry,
    /// The user's trust file could not be read, so whether it names a
    /// registry is not known.
    TrustUnreadable,
    /// The user's trust file names a registry, which this build cannot
    /// reach.
    CannotBrowse,
}

impl Standing {
    /// Where the plugin catalog of the services stands.
    fn of(services: Option<&UiServices>) -> Self {
        match services
            .and_then(|services| services.plugins.as_ref())
            .map(|catalog| catalog.trust())
        {
            None => Self::NoPlugins,
            Some(trust) if trust.unreadable => Self::TrustUnreadable,
            Some(trust) if trust.registry => Self::CannotBrowse,
            Some(_) => Self::NoRegistry,
        }
    }

    /// The panel's title and its lines.
    const fn lines(self) -> (Key, &'static [Key]) {
        match self {
            Self::NoPlugins => (Key::PluginsNotRead, &[Key::PluginsUnavailable]),
            Self::NoRegistry => (
                Key::MarketplaceNoRegistry,
                &[Key::MarketplaceNoRegistryBody, Key::MarketplaceFromFile],
            ),
            Self::TrustUnreadable => (
                Key::MarketplaceTrustUnreadable,
                &[Key::PluginsTrustUnreadable],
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
    /// The registry browsed; `None` without one.
    pub(super) browse: Option<RegistryBrowser>,
    /// Where the page is scrolled, and where it was when the page of a
    /// plugin was opened over it.
    scroll: ScrollHandle,
    kept: Point<Pixels>,
}

impl EventEmitter<MarketplaceEvent> for MarketplaceView {}

impl MarketplaceView {
    pub(super) fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            open_focus: cx.focus_handle().tab_stop(true),
            browse: RegistryBrowser::new(cx),
            scroll: ScrollHandle::new(),
            kept: Point::default(),
        }
    }
}

impl Render for MarketplaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let browsed = self.pages(&palette, window, cx);
        let standing = Standing::of(cx.try_global::<UiServices>());
        let (title, lines) = if browsed.is_some() {
            (
                Key::MarketplaceManage,
                &[Key::MarketplaceManageBody] as &'static [Key],
            )
        } else {
            standing.lines()
        };
        let mut panel = glass_panel(&palette).max_w(px(720.0)).child(section_header(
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
        // What leads to Settings is with the plugins of this computer.
        let browsing = browsed.is_some();
        let leads = self
            .browse
            .as_ref()
            .is_none_or(|browse| browse.page == browse::Page::Mine && browse.opened.is_none());
        div()
            .id("marketplace")
            // Tab goes from control to control, as in Settings.
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let modifiers = keystroke.modifiers;
                if keystroke.key != "tab"
                    || modifiers.control
                    || modifiers.alt
                    || modifiers.platform
                {
                    return;
                }
                cx.stop_propagation();
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            })
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(spacing::L))
            .flex()
            .flex_col()
            .gap(px(spacing::L))
            .when(!browsing, |page| {
                page.child(
                    div()
                        .text_size(px(font_size::HEADING))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text(Key::MarketplaceTitle, language)),
                )
            })
            .children(browsed.into_iter().flatten())
            .when(leads, |page| page.child(panel))
            .when(!browsing, |page| {
                page.child(
                    div()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_muted)
                        .child(text(Key::MarketplacePlanned, language)),
                )
                .child(chips(language, &palette))
            })
    }
}

/// The categories plugins will come in, in `language`.
fn chips(language: Language, palette: &Palette) -> Div {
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
    chips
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
        // Nothing is known then: not "no registry is set up".
        assert_ne!(
            Standing::NoPlugins.lines().0,
            Standing::NoRegistry.lines().0
        );
        let host = Arc::new(InMemoryPluginHost::default());
        services.plugins = Some(Arc::new(PluginCatalog::new(
            host.clone(),
            PluginVersion::new(0, 1, 0),
        )));
        assert_eq!(Standing::of(Some(&services)), Standing::NoRegistry);
        host.set_trust(PluginTrust {
            registry: true,
            ..PluginTrust::default()
        });
        assert_eq!(Standing::of(Some(&services)), Standing::CannotBrowse);
        // Nothing read from the file: not "none is set up".
        host.set_trust(PluginTrust {
            unreadable: true,
            ..PluginTrust::default()
        });
        assert_eq!(Standing::of(Some(&services)), Standing::TrustUnreadable);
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
