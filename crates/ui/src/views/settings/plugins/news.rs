//! What the registry says of the plugins installed, on the Plugins page
//! (ADR-0346): which have an update and which it withdrew.
//!
//! The panel is drawn from the last list accepted, in memory: opening the
//! page connects to nothing (ADR-0320). Check for updates reads the list
//! again. An update is downloaded when its button is pressed, then checked,
//! shown and installed as a package picked from the disk (`manage.rs`).
//! Without a registry in `plugin-trust.json` there is no panel.

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Role, SharedString};
use openrecord_application::ports::plugin_registry::{PluginRegistryError, PluginRegistryPort};
use openrecord_application::services::plugin_news::{PluginNews, RegistryNews};
use openrecord_domain::plugin::PluginVersion;

use super::manage::{Row, Task};
use super::manage_panels::{line, Spec};
use super::Listing;
use crate::components::ButtonKind;
use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::marketplace::why;
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// The focus name of Check for updates.
pub(super) const NEWS_CHECK_FOCUS: &str = "plugin-news-check";
/// The focus name of a plugin's Update.
pub(super) const NEWS_UPDATE_FOCUS: &str = "plugin-news-update";

/// What the page holds of the registry between frames.
#[derive(Debug, Default)]
pub(super) struct News {
    /// What the last list says of the plugins listed; `None` before the
    /// first.
    pub(super) said: Option<RegistryNews>,
    /// Why the registry did not answer the last time it was asked.
    pub(super) failed: Option<PluginRegistryError>,
}

/// The registry of the services, if the user's trust file names one.
pub(super) fn registry(cx: &Context<'_, SettingsView>) -> Option<Arc<dyn PluginRegistryPort>> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.plugin_registry.clone())
}

/// What is said of one plugin, in `language`: its withdrawal, its update,
/// or both.
pub(in crate::views) fn news_text(news: &PluginNews, language: Language) -> String {
    let installed = news.installed.to_string();
    let mut said = Vec::new();
    if news.withdrawn {
        said.push(fill(
            Key::PluginsNewsWithdrawn,
            language,
            &[("name", &news.name), ("version", &installed)],
        ));
    }
    if let Some(update) = news.update {
        said.push(fill(
            Key::PluginsNewsUpdate,
            language,
            &[
                ("name", &news.name),
                ("version", &update.to_string()),
                ("from", &installed),
            ],
        ));
    }
    said.join(" ")
}

impl SettingsView {
    /// The panel of the registry's news; `None` without a registry.
    pub(super) fn news_panel(
        &mut self,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        registry(cx)?;
        let mut panel = settings_panel(palette).child(section_title(
            text(Key::PluginsNewsTitle, language),
            None,
            palette,
        ));
        if let Some(error) = self.plugins.news.failed {
            let said = error_note("plugins-news-failed", why(error, language), palette);
            #[cfg(test)]
            let said = said.debug_selector(|| "plugins-news-failed".to_owned());
            panel = panel.child(said);
        }
        match self.plugins.news.said.clone() {
            // Said once it is known: the installed plugins are being read.
            None if matches!(self.plugins.listing, Listing::NotRead | Listing::Reading) => {}
            None => {
                panel = panel.child(note(text(Key::MarketplaceNeverRead, language), palette));
            }
            Some(said) => {
                if said.expired {
                    panel = panel.child(note(text(Key::MarketplaceExpired, language), palette));
                }
                if said.plugins.is_empty() {
                    panel = panel.child(note(text(Key::PluginsNewsNone, language), palette));
                }
                for news in &said.plugins {
                    panel = panel.child(self.news_line(news, said.expired, palette, language, cx));
                }
            }
        }
        let label = if self.plugins.manage.task == Some(Task::Refreshing) {
            Key::MarketplaceReading
        } else {
            Key::PluginsNewsCheck
        };
        let check = Spec {
            id: "plugins-news-check".into(),
            label: text(label, language).into(),
            kind: ButtonKind::Secondary,
            enabled: !self.plugins.occupied(),
            focus: (NEWS_CHECK_FOCUS, 0),
        };
        let check = self.manage_button(check, palette, cx, Self::check_for_updates);
        Some(panel.child(div().flex().child(check)).into_any_element())
    }

    /// What the list says of one plugin, with its Update button.
    fn news_line(
        &mut self,
        news: &PluginNews,
        expired: bool,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let said = news_text(news, language);
        let color = if news.withdrawn {
            palette.error_text
        } else {
            palette.text
        };
        let id = SharedString::from(format!("plugins-news-{}", news.id));
        let words = line(said.clone(), color)
            .id(id.clone())
            .role(Role::Status)
            .aria_label(SharedString::from(said))
            .flex_1()
            .min_w_0();
        #[cfg(test)]
        let words = words.debug_selector(move || id.to_string());
        let mut drawn = div().flex().items_center().gap(px(spacing::M)).child(words);
        let place = match &self.plugins.listing {
            Listing::Read(plugins) => plugins
                .iter()
                .position(|plugin| plugin.manifest.id == news.id),
            _ => None,
        };
        let question = self.plugins.manage.question.clone();
        if let Some(question) = question.filter(|question| {
            question
                .row()
                .is_some_and(|row| row.news && row.id == news.id)
        }) {
            return div()
                .flex()
                .flex_col()
                .gap(px(spacing::S))
                .child(drawn)
                .child(self.question_panel(&question, palette, language, cx))
                .into_any_element();
        }
        if let (Some(version), Some(place)) = (news.update, place) {
            let row = Row {
                index: place as u64,
                id: news.id.clone(),
                name: news.name.clone(),
                news: true,
            };
            let update = Spec {
                id: format!("plugins-news-update-{}", news.id).into(),
                label: self.update_label(&row, version, language).into(),
                kind: ButtonKind::Primary,
                enabled: !expired && !self.plugins.occupied(),
                focus: (NEWS_UPDATE_FOCUS, row.index),
            };
            drawn = drawn.child(self.manage_button(update, palette, cx, move |view, cx| {
                view.download_update(row.clone(), version, cx);
            }));
        }
        drawn.into_any_element()
    }

    /// What the Update button of `row` says: how far its update to
    /// `version` is, once pressed.
    fn update_label(&self, row: &Row, version: PluginVersion, language: Language) -> String {
        match &self.plugins.manage.task {
            Some(Task::Downloading(of)) if of == row => fill(
                Key::MarketplaceDownloading,
                language,
                &[("name", &row.name)],
            ),
            Some(Task::Checking(Some(of))) if of == row => {
                text(Key::PluginsInstallChecking, language).to_owned()
            }
            Some(Task::Installing(Some(of))) if of == row => {
                text(Key::PluginsInstalling, language).to_owned()
            }
            _ => fill(
                Key::MarketplaceUpdate,
                language,
                &[("version", &version.to_string())],
            ),
        }
    }

    /// Read the registry's list again, at the user's press. The plugins it
    /// withdraws are turned off by the host as it accepts the list, and the
    /// page then says so.
    fn check_for_updates(&mut self, cx: &mut Context<'_, Self>) {
        let Some(registry) = registry(cx) else {
            return;
        };
        self.manage_plugin(
            Task::Refreshing,
            move |_| registry.refresh(),
            |view, read, _| view.plugins.news.failed = read.err(),
            cx,
        );
    }

    /// Download version `version` of the plugin of `row`, then check it and
    /// ask about it here, as about a package picked from the disk.
    fn download_update(&mut self, row: Row, version: PluginVersion, cx: &mut Context<'_, Self>) {
        let Some(registry) = registry(cx) else {
            return;
        };
        let id = row.id.clone();
        self.manage_plugin(
            Task::Downloading(row.clone()),
            move |_| registry.download(&id, version),
            move |view, package, cx| match package {
                Ok(package) => view.check_package(package, Some(row), cx),
                Err(error) => view.plugins.news.failed = Some(error),
            },
            cx,
        );
    }
}
