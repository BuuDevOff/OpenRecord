//! The Plugins page of Settings (`TASK.md` 12.5, ADR-0233): every
//! installed plugin with its publisher, version, state, how it runs and
//! the permissions it was granted, in the interface's language.
//!
//! The list comes from the plugin catalog of the services, read on the
//! background executor each time the page is opened, and again while it
//! is shown whenever a plugin's state changes (the catalog's events'
//! revision, read every [`REFRESH_PERIOD`]): reading it hashes nothing
//! but touches the disk. Without a catalog, because the plugins' data
//! folder could not be opened or read at the start, a line under the title
//! says so.
//!
//! Each plugin that is off has Turn on…, which shows the permission
//! prompt in its row first (`consent.rs`, ADR-0256): what it will be able
//! to do, and for a plugin that runs as a program or asks for an elevated
//! permission, a box to tick before Allow and turn on. A plugin that is
//! on has Turn off. Both act on the background executor, then the list
//! is read again; a refusal is said in the page. The page also installs a
//! plugin from its files, and updates, takes back and uninstalls one
//! (`manage.rs`, ADR-0290), and says which plugins the registry updated or
//! withdrew (`news.rs`, ADR-0346).

mod consent;
mod manage;
mod manage_panels;
#[cfg(test)]
mod manage_tests;
mod news;
#[cfg(test)]
mod news_tests;
#[cfg(test)]
mod tests;

pub(in crate::views) use self::news::news_text;

use crate::views::settings::page::{category_header, section_title, settings_panel};
use std::sync::Arc;
use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostError, PluginStatus};
use openrecord_application::ports::plugin_registry::AskedPermission;
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::services::plugin_news;
use openrecord_domain::plugin::{Capability, PluginId, PluginKind};

use super::page::{column, error_note, note, page_note};
use super::{SettingsCategory, SettingsView};
use crate::components::{button, ButtonKind};
use crate::locale::{self, fill, text, Key, Language};
use crate::native::plugin_watch::why_text;
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// How often the page checks, while shown, whether a plugin's state
/// changed.
pub(super) const REFRESH_PERIOD: Duration = Duration::from_millis(500);

/// The focus name of a row's Turn on… or Turn off button.
const TURN_FOCUS: &str = "plugin-turn";

/// What the page knows of the installed plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Listing {
    /// Not read since the page was opened.
    #[default]
    NotRead,
    /// Being read.
    Reading,
    /// Read: every installed plugin.
    Read(Vec<InstalledPlugin>),
    /// The catalog could not read them.
    Failed,
}

/// The line that says what is installed could not be read.
fn not_read(language: Language, palette: &Palette) -> gpui::Stateful<Div> {
    let said = error_note(
        "plugins-not-read",
        text(Key::PluginsNotRead, language),
        palette,
    );
    #[cfg(test)]
    let said = said.debug_selector(|| "plugins-not-read".to_owned());
    said
}

/// The permission prompt shown before a plugin is turned on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Asking {
    /// The plugin, as listed.
    pub(super) plugin: InstalledPlugin,
    /// Whether the box of the prompt is ticked.
    pub(super) ticked: bool,
}

/// A turn on or off the catalog refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refused {
    /// The plugin's name.
    pub(super) name: String,
    /// Whether it was being turned on.
    pub(super) turning_on: bool,
    /// Why.
    pub(super) error: PluginHostError,
}

/// What the page holds between frames.
#[derive(Debug, Default)]
pub(super) struct PluginsPage {
    pub(super) listing: Listing,
    /// The installed plugins whose files could not be read, as of the last
    /// read.
    pub(super) unreadable: Vec<PluginId>,
    /// What the registry says of them, as of the last read.
    news: news::News,
    /// What was read may have changed while the page was hidden.
    pub(super) stale: bool,
    /// Numbers the reads, so an older read finishing late is dropped.
    read: u64,
    /// The permission prompt shown, if any.
    pub(super) asking: Option<Asking>,
    /// The plugin being turned on (`true`) or off, if any.
    pub(super) busy: Option<(PluginId, bool)>,
    /// The last turn on or off refused, until the next one.
    pub(super) refused: Option<Refused>,
    /// The catalog events' revision when the list was last read.
    seen: u64,
    /// Whether the page checks for state changes.
    watching: bool,
    /// Installing, updating, going back and uninstalling.
    manage: manage::Manage,
}

/// The catalog of the services, if the build has one.
fn catalog(cx: &Context<'_, SettingsView>) -> Option<Arc<PluginCatalog>> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.plugins.clone())
}

impl SettingsView {
    /// Read the installed plugins again, on the background executor.
    pub(super) fn read_plugins(&mut self, cx: &mut Context<'_, Self>) {
        let Some(catalog) = catalog(cx) else {
            return;
        };
        let registry = news::registry(cx);
        self.plugins.stale = false;
        self.plugins.read += 1;
        let read = self.plugins.read;
        self.plugins.seen = catalog.events().revision();
        if self.plugins.listing == Listing::NotRead {
            self.plugins.listing = Listing::Reading;
        }
        cx.spawn(async move |this, cx| {
            let (result, unreadable, said) = cx
                .background_executor()
                .spawn(async move {
                    let installed = catalog.installed();
                    let said = installed.as_deref().ok().and_then(|installed| {
                        registry.and_then(|registry| plugin_news::news(&*registry, installed))
                    });
                    (installed, catalog.unreadable(), said)
                })
                .await;
            this.update(cx, |view, cx| {
                if view.plugins.read == read {
                    view.plugins.listing = match result {
                        Ok(installed) => Listing::Read(installed),
                        Err(_) => Listing::Failed,
                    };
                    view.plugins.unreadable = unreadable;
                    view.plugins.news.said = said;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// While the page is shown, read the list again each time a plugin's
    /// state changes.
    fn watch_plugins(&mut self, catalog: Arc<PluginCatalog>, cx: &mut Context<'_, Self>) {
        if self.plugins.watching {
            return;
        }
        self.plugins.watching = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(REFRESH_PERIOD).await;
            let revision = catalog.events().revision();
            let go_on = this.update(cx, |view, cx| {
                if view.category != SettingsCategory::Plugins {
                    view.plugins.watching = false;
                    return false;
                }
                if revision != view.plugins.seen && view.plugins.busy.is_none() {
                    view.read_plugins(cx);
                }
                true
            });
            if !matches!(go_on, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    /// Turn the plugin `id` on (`on`) or off, on the background executor,
    /// then read the list again.
    pub(super) fn turn_plugin(
        &mut self,
        id: PluginId,
        name: String,
        on: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(catalog) = catalog(cx) else {
            return;
        };
        if self.plugins.occupied() {
            return;
        }
        self.plugins.clear_questions();
        self.plugins.busy = Some((id.clone(), on));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    if on {
                        catalog.enable(&id)
                    } else {
                        catalog.disable(&id)
                    }
                })
                .await;
            this.update(cx, |view, cx| {
                view.plugins.busy = None;
                view.plugins.refused = done.err().map(|error| Refused {
                    name,
                    turning_on: on,
                    error,
                });
                view.read_plugins(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Plugins page.
    pub(super) fn render_plugins(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let language = locale::language(cx);
        let category = SettingsCategory::Plugins;
        let catalog = catalog(cx);
        let trust = catalog.as_ref().map(|catalog| catalog.trust());
        let has_catalog = catalog.is_some();
        if let Some(catalog) = catalog {
            if self.plugins.listing == Listing::NotRead || self.plugins.stale {
                self.read_plugins(cx);
            }
            self.watch_plugins(catalog, cx);
        }
        let mut page = column().child(category_header(category, language, palette));
        if !has_catalog {
            page = page.wide(page_note(text(Key::PluginsUnavailable, language), palette));
        }
        if let Some(trust) = trust {
            page = page
                .child(self.install_panel(trust, palette, language, cx))
                .children(self.news_panel(palette, language, cx));
        }
        let mut installed = settings_panel(palette)
            .child(section_title(
                text(Key::PluginsInstalled, language),
                None,
                palette,
            ))
            .children(self.outcome_note(true, language, palette));
        if let Some(refused) = &self.plugins.refused {
            let key = if refused.turning_on {
                Key::PluginsNotTurnedOn
            } else {
                Key::PluginsNotTurnedOff
            };
            let said = error_note(
                "plugins-refused",
                fill(
                    key,
                    language,
                    &[
                        ("name", &refused.name),
                        ("reason", why_text(refused.error, language)),
                    ],
                ),
                palette,
            );
            #[cfg(test)]
            let said = said.debug_selector(|| "plugins-refused".to_owned());
            installed = installed.child(said);
        }
        let listing = self.plugins.listing.clone();
        let installed = match &listing {
            // Without a catalog nobody knows what is installed: the page
            // never says that nothing is.
            Listing::NotRead if !has_catalog => installed.child(not_read(language, palette)),
            Listing::NotRead | Listing::Reading => {
                installed.child(note(text(Key::PluginsReading, language), palette))
            }
            Listing::Failed => installed.child(not_read(language, palette)),
            Listing::Read(plugins) if plugins.is_empty() && self.plugins.unreadable.is_empty() => {
                installed.child(note(text(Key::PluginsNone, language), palette))
            }
            Listing::Read(plugins) => {
                let mut installed = installed;
                for (index, plugin) in plugins.iter().enumerate() {
                    let row = self.plugin_row(index as u64, plugin, palette, language, cx);
                    installed = installed.child(row);
                }
                for (after, id) in self.plugins.unreadable.clone().iter().enumerate() {
                    let index = (plugins.len() + after) as u64;
                    let row = self.unreadable_row(index, id, palette, language, cx);
                    installed = installed.child(row);
                }
                installed
            }
        };
        page.child(installed).into_any_element()
    }
}

impl SettingsView {
    /// The button of a row: Turn on… for a plugin that is off, Turn off
    /// for one that is on, said as under way while it is.
    fn turn_button(
        &mut self,
        index: u64,
        plugin: &InstalledPlugin,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = plugin.manifest.id.clone();
        let off = matches!(
            plugin.status,
            PluginStatus::Disabled | PluginStatus::Quarantined
        );
        let busy = self.plugins.busy.as_ref();
        let (label, enabled) = match busy {
            Some((busy_id, on)) if *busy_id == id => (
                text(
                    if *on {
                        Key::PluginsTurningOn
                    } else {
                        Key::PluginsTurningOff
                    },
                    language,
                ),
                false,
            ),
            _ => (
                text(
                    if off {
                        Key::PluginsTurnOn
                    } else {
                        Key::PluginsTurnOff
                    },
                    language,
                ),
                !self.plugins.occupied(),
            ),
        };
        let focus = self.focus.get(TURN_FOCUS, index, cx);
        let control = self.focusable(
            button(
                SharedString::from(format!("plugin-turn-{id}")),
                label,
                ButtonKind::Secondary,
                !enabled,
                palette,
            ),
            &focus,
            radius::MD,
            palette,
        );
        #[cfg(test)]
        let control = control.debug_selector(|| format!("plugin-turn-{}", plugin.manifest.id));
        if !enabled {
            return control.into_any_element();
        }
        let listed = plugin.clone();
        control
            .on_click(cx.listener(move |view, _, _, cx| {
                if off {
                    view.ask_consent(index, listed.clone(), cx);
                } else {
                    let manifest = &listed.manifest;
                    view.turn_plugin(manifest.id.clone(), manifest.name.clone(), false, cx);
                }
            }))
            .into_any_element()
    }

    /// One plugin: its name and state, who publishes it, how it runs, its
    /// permissions, and its button, or the permission prompt while it is
    /// asked.
    fn plugin_row(
        &mut self,
        index: u64,
        plugin: &InstalledPlugin,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let asked = self
            .plugins
            .asking
            .clone()
            .filter(|asking| asking.plugin.manifest.id == plugin.manifest.id);
        let action = if let Some(asking) = asked {
            self.consent_panel(index, &asking, palette, language, cx)
        } else if let Some(question) = self.row_question(&plugin.manifest.id, palette, language, cx)
        {
            question
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap(px(spacing::S))
                .child(self.turn_button(index, plugin, language, palette, cx))
                .children(self.row_buttons(index, plugin, palette, language, cx))
                .into_any_element()
        };
        row(plugin, palette, language).child(action)
    }
}

/// One plugin: its name and state, who publishes it, how it runs, and
/// its permissions.
fn row(plugin: &InstalledPlugin, palette: &Palette, language: Language) -> Div {
    let manifest = &plugin.manifest;
    let state = state_text(plugin.status, language);
    let mut permissions = div().flex().flex_col().gap(px(spacing::XS));
    if plugin.granted.is_empty() {
        permissions = permissions.child(note(text(Key::PluginsNoPermissions, language), palette));
    }
    for capability in &plugin.granted {
        permissions = permissions.child(
            div()
                .flex()
                .gap(px(spacing::S))
                .child(div().flex_none().text_color(palette.text_faint).child("•"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(permission_text(*capability, language)),
                ),
        );
    }
    let name: SharedString = manifest.name.clone().into();
    let by = fill(
        Key::PluginsBy,
        language,
        &[
            ("publisher", &manifest.publisher),
            ("version", &manifest.version.to_string()),
        ],
    );
    let runs = text(
        match manifest.kind {
            PluginKind::MediaProcess => Key::PluginsRunsAsProgram,
            PluginKind::Component => Key::PluginsRunsSandboxed,
            PluginKind::Script => Key::PluginsRunsAsScript,
            PluginKind::Effect => Key::PluginsRunsOnTheCard,
        },
        language,
    );
    let mut details = div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .text_size(px(font_size::BODY))
        .child(note(by, palette))
        .child(note(runs, palette));
    if let Some(previous) = plugin.previous {
        details = details.child(note(
            fill(
                Key::PluginsRollback,
                language,
                &[("version", &previous.to_string())],
            ),
            palette,
        ));
    }
    let label = format!("{name}, {state}");
    let row = div()
        .id(SharedString::from(format!("plugin-{}", manifest.id)))
        .role(Role::Group)
        .aria_label(SharedString::from(label))
        .flex()
        .flex_col()
        .gap(px(spacing::S))
        .pt(px(spacing::S))
        .child(
            div()
                .flex()
                .justify_between()
                .gap(px(spacing::M))
                .child(div().font_weight(FontWeight::MEDIUM).child(name))
                .child(
                    div()
                        .flex_none()
                        .text_color(palette.text_muted)
                        .child(state),
                ),
        )
        .child(details)
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(text(Key::PluginsPermissions, language)),
        )
        .child(permissions);
    #[cfg(test)]
    let row = row.debug_selector(|| format!("plugin-{}", manifest.id));
    div().flex().flex_col().gap(px(spacing::S)).child(row)
}

/// Where a plugin stands, in `language`.
pub(in crate::views) fn state_text(status: PluginStatus, language: Language) -> String {
    match status {
        PluginStatus::Disabled => text(Key::PluginsStateOff, language).to_owned(),
        PluginStatus::NotStarted => text(Key::PluginsStateNotStarted, language).to_owned(),
        PluginStatus::Starting => text(Key::PluginsStateStarting, language).to_owned(),
        PluginStatus::Running => text(Key::PluginsStateRunning, language).to_owned(),
        PluginStatus::Faulted { faults } => fill(
            Key::PluginsStateFaulted,
            language,
            &[("faults", &faults.to_string())],
        ),
        PluginStatus::Quarantined => text(Key::PluginsStateQuarantined, language).to_owned(),
    }
}

/// What `capability` lets a plugin do, in `language`: the permission
/// prompt's line (`plugins.consent.*`).
pub(super) fn permission_text(capability: Capability, language: Language) -> String {
    match capability {
        Capability::Storage { quota_bytes } => fill(
            Key::PluginsConsentStorage,
            language,
            &[("size", &size_text(quota_bytes, language))],
        ),
        other => text(consent_key(other), language).to_owned(),
    }
}

/// The same for a permission a list names (`marketplace.browse.ask_*`).
pub(in crate::views) fn asked_text(asked: &AskedPermission, language: Language) -> String {
    match asked {
        AskedPermission::Known(capability) => permission_text(*capability, language),
        AskedPermission::Storage => text(Key::MarketplaceAskStorage, language).to_owned(),
        AskedPermission::Unknown(word) => {
            fill(Key::MarketplaceAskUnknown, language, &[("word", word)])
        }
    }
}

/// The catalog key of a capability's permission line.
pub(super) const fn consent_key(capability: Capability) -> Key {
    match capability {
        Capability::ReadScenes => Key::PluginsConsentReadScenes,
        Capability::SwitchScenes => Key::PluginsConsentSwitchScenes,
        Capability::ReadOutputState => Key::PluginsConsentReadOutputState,
        Capability::ControlOutputs => Key::PluginsConsentControlOutputs,
        Capability::ReadChat => Key::PluginsConsentReadChat,
        Capability::SendChat => Key::PluginsConsentSendChat,
        Capability::Notify => Key::PluginsConsentNotify,
        Capability::Storage { .. } => Key::PluginsConsentStorage,
        Capability::VideoSource => Key::PluginsConsentVideoSource,
        Capability::AudioSource => Key::PluginsConsentAudioSource,
        Capability::AudioEffect => Key::PluginsConsentAudioEffect,
        Capability::VideoFilter => Key::PluginsConsentVideoFilter,
        Capability::StreamOutput => Key::PluginsConsentStreamOutput,
        Capability::ReadViewers => Key::PluginsConsentReadViewers,
        Capability::GpuFilter => Key::PluginsConsentGpuFilter,
        Capability::AudioAnalysis => Key::PluginsConsentAudioAnalysis,
        Capability::MediaSession => Key::PluginsConsentMediaSession,
        Capability::Hotkeys => Key::PluginsConsentHotkeys,
        Capability::InputEvents => Key::PluginsConsentInputEvents,
    }
}

/// `bytes` in the largest binary unit that holds it whole, or in KiB
/// rounded half up when none does.
pub(super) fn size_text(bytes: u64, language: Language) -> String {
    const KIB: u64 = 1024;
    let (key, count) = if bytes < KIB {
        (Key::PluginsSizeBytes, bytes)
    } else if bytes.is_multiple_of(KIB * KIB * KIB) {
        (Key::PluginsSizeGib, bytes / (KIB * KIB * KIB))
    } else if bytes.is_multiple_of(KIB * KIB) {
        (Key::PluginsSizeMib, bytes / (KIB * KIB))
    } else {
        (Key::PluginsSizeKib, (bytes + KIB / 2) / KIB)
    };
    fill(key, language, &[("count", &count.to_string())])
}
