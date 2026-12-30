//! The plugins of this computer in the Marketplace tab: those installed,
//! whatever list they came from, and those the user added themself with
//! `or plugin add` (ADR-0448), which nobody has checked, each with a button
//! that has it reviewed, with its warning, as any package (ADR-0290).

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, SharedString};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginStatus};
use openrecord_application::ports::plugin_registry::{
    AddedPlugin, AddedPluginsPort, RegistryShelf,
};

use super::browse::{category_name, Page, RegistryBrowser};
use super::card::{card, Face};
use super::look::Look;
use super::pictures::{Cut, Wanted};
use super::{MarketplaceEvent, MarketplaceView};
use crate::components::{ButtonKind, IconName};
use crate::locale::Key;
use crate::services::UiServices;
use crate::tokens::{px, spacing};
use crate::views::settings::plugin_state_text;

/// What the tab holds of the user's own list between frames.
pub(super) struct Added {
    pub(super) port: Option<Arc<dyn AddedPluginsPort>>,
    pub(super) plugins: Vec<AddedPlugin>,
}

impl Added {
    /// Those of the services. Reads nothing.
    pub(super) fn new(cx: &Context<'_, MarketplaceView>) -> Self {
        Self {
            port: cx
                .try_global::<UiServices>()
                .and_then(|services| services.added_plugins.clone()),
            plugins: Vec::new(),
        }
    }
}

impl MarketplaceView {
    /// Read the user's list again: a command may have changed it.
    pub(super) fn read_added(&self, cx: &Context<'_, Self>) {
        let port = self
            .browse
            .as_ref()
            .and_then(|browse| browse.added.port.clone());
        let Some(port) = port else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let plugins = cx
                .background_executor()
                .spawn(async move { port.added() })
                .await;
            this.update(cx, |view, cx| {
                if let Some(browse) = &mut view.browse {
                    browse.added.plugins = plugins;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl RegistryBrowser {
    /// The pictures of the plugins installed that the shop window has.
    pub(super) fn wanted_by_mine(&self) -> Vec<Wanted> {
        let Some(showcase) = &self.showcase else {
            return Vec::new();
        };
        self.installed
            .iter()
            .filter_map(|plugin| showcase.entries.get(&plugin.manifest.id))
            .filter_map(|entry| {
                let cover = entry.images.first().or(entry.banner.as_ref());
                cover
                    .map(|cover| (cover.clone(), Cut::Card))
                    .or_else(|| Some((entry.logo.clone()?, Cut::Logo)))
            })
            .collect()
    }

    /// The card of a plugin installed: whether it is on, and its update.
    fn installed_card(
        &self,
        plugin: &InstalledPlugin,
        shelf: Option<&RegistryShelf>,
        look: &Look<'_>,
    ) -> AnyElement {
        let manifest = &plugin.manifest;
        let listing = shelf.and_then(|shelf| {
            let mut listings = shelf.listings.iter();
            listings.find(|listing| listing.id == manifest.id)
        });
        let entry = self
            .showcase
            .as_ref()
            .and_then(|showcase| showcase.entries.get(&manifest.id));
        let cover = entry.and_then(|entry| {
            let picture = entry.images.first().or(entry.banner.as_ref())?;
            self.pictures.get(picture, Cut::Card)
        });
        let emblem = entry.and_then(|entry| self.pictures.get(entry.logo.as_ref()?, Cut::Logo));
        let category = listing.and_then(|listing| listing.category);
        let version = manifest.version.to_string();
        let about = [
            manifest.publisher.as_str(),
            category.map_or("", |of| category_name(of, look.language)),
            &version,
        ];
        let about: Vec<&str> = about.into_iter().filter(|part| !part.is_empty()).collect();
        let update = listing.filter(|listing| listing.version > manifest.version);
        let control = update.zip(shelf).map(|(listing, shelf)| {
            let id = format!("marketplace-mine-get-{}", listing.id);
            self.control(id, listing, shelf.expired, look)
        });
        let id = SharedString::from(format!("marketplace-mine-{}", manifest.id));
        let glyph = if matches!(
            plugin.status,
            PluginStatus::Running | PluginStatus::Starting
        ) {
            IconName::Check
        } else {
            IconName::Pause
        };
        let summary = listing.map_or("", |listing| listing.summary_in(look.language.code()));
        let face = Face {
            id: id.clone(),
            title: manifest.name.clone().into(),
            name: format!("{} {version}", manifest.name).into(),
            about: about.join(" · "),
            summary: summary.to_owned().into(),
            warns: false,
            category,
            cover,
            logo: emblem,
            badge: None,
            foot: Some((
                glyph,
                plugin_state_text(plugin.status, look.language).into(),
            )),
            control,
        };
        let focus = self.focuses.of(id, look.cx);
        let plugin = manifest.id.clone();
        let listed = listing.is_some();
        // One the list does not hold has no page of its own.
        let open = move |view: &mut MarketplaceView, cx: &mut Context<'_, MarketplaceView>| {
            if listed {
                view.open(plugin.clone(), cx);
            } else {
                cx.emit(MarketplaceEvent::OpenPlugins);
            }
        };
        card(face, &focus, Some(Arc::new(open)), look).into_any_element()
    }

    /// The card of a plugin the user added.
    fn added_card(&self, plugin: &AddedPlugin, look: &Look<'_>) -> AnyElement {
        let version = plugin.version.to_string();
        let installed = self.installed.iter().any(|installed| {
            installed.manifest.id == plugin.id && installed.manifest.version == plugin.version
        });
        let control = if installed {
            let said = look.say(Key::MarketplaceInstalled);
            Look::line(said, look.palette.accent_text).into_any_element()
        } else {
            let wanted = plugin.clone();
            let name = [("name", plugin.name.as_str()), ("version", &version)];
            let id = format!("marketplace-added-get-{}", plugin.id);
            let busy = self.is_busy();
            look.button(
                id.clone(),
                look.say(Key::MarketplaceInstall),
                look.fill(Key::MarketplaceInstallName, &name),
                ButtonKind::Secondary,
                busy,
                &self.focuses.of(id, look.cx),
            )
            .when(!busy, |get| {
                get.on_click(
                    look.cx
                        .listener(move |view, _, _, cx| view.get_added(&wanted, cx)),
                )
            })
            .into_any_element()
        };
        let id = SharedString::from(format!("marketplace-added-{}", plugin.id));
        let about = [plugin.publisher.as_str(), &plugin.origin];
        let about: Vec<&str> = about.into_iter().filter(|part| !part.is_empty()).collect();
        let face = Face {
            id: id.clone(),
            title: plugin.name.clone().into(),
            name: format!("{} {version}", plugin.name).into(),
            about: about.join(" · "),
            summary: look.say(Key::MarketplaceUnchecked).into(),
            warns: true,
            category: None,
            cover: None,
            logo: None,
            badge: None,
            foot: Some((IconName::Warning, version.into())),
            control: Some(control),
        };
        card(face, &self.focuses.of(id, look.cx), None, look).into_any_element()
    }

    /// The page, under its head.
    pub(super) fn mine(&self, look: &Look<'_>) -> Vec<AnyElement> {
        let palette = look.palette;
        let shelf = self.shelf.as_deref();
        let mut page = Vec::new();
        if self.installed.is_empty() {
            let discover = look.button(
                "marketplace-to-discover",
                look.say(Key::MarketplaceDiscover),
                look.say(Key::MarketplaceDiscover),
                ButtonKind::Primary,
                false,
                &self.focuses.of("marketplace-to-discover", look.cx),
            );
            page.push(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(spacing::M))
                    .child(Look::line(
                        look.say(Key::MarketplaceNoneMine),
                        palette.text_muted,
                    ))
                    .child(discover.on_click(look.cx.listener(|view, _, _, cx| {
                        view.turn_to(Some(Page::Discover), None, cx);
                    })))
                    .into_any_element(),
            );
        } else {
            let cards = self
                .installed
                .iter()
                .map(|plugin| self.installed_card(plugin, shelf, look))
                .collect();
            let name = look.say(Key::MarketplaceMine);
            page.push(Look::grid("marketplace-mine", name, cards));
        }
        if !self.added.plugins.is_empty() {
            let name = look.say(Key::MarketplaceAdded);
            page.push(look.heading(name).into_any_element());
            let body = look.say(Key::MarketplaceAddedBody);
            page.push(
                Look::line(body, palette.text_muted)
                    .max_w(px(720.0))
                    .into_any_element(),
            );
            let cards = self
                .added
                .plugins
                .iter()
                .map(|plugin| self.added_card(plugin, look))
                .collect();
            page.push(Look::grid("marketplace-added", name, cards));
        }
        page
    }
}
