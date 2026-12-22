//! The Plugins page of Settings (`TASK.md` 12.5, ADR-0233): every
//! installed plugin with its publisher, version, state, how it runs and
//! the permissions it was granted, in the interface's language.
//!
//! The list comes from the plugin catalog of the services, read on the
//! background executor each time the page is opened: reading it hashes
//! nothing but touches the disk. A build without a catalog says so in one
//! line under the title. The page installs and enables nothing: those
//! controls wait for the desktop to create a plugin host.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginStatus};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_domain::plugin::{Capability, PluginKind};

use super::page::{column, error_note, fact_list, note, page_header, page_note, said};
use super::{SettingsCategory, SettingsView};
use crate::components::{glass_panel, section_header};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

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

/// What the page holds between frames.
#[derive(Debug, Default)]
pub(super) struct PluginsPage {
    pub(super) listing: Listing,
    /// Numbers the reads, so an older read finishing late is dropped.
    read: u64,
}

/// What the page lists as coming later.
const LATER: &[Key] = &[Key::PluginsLaterInstall, Key::PluginsLaterMedia];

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
        self.plugins.read += 1;
        let read = self.plugins.read;
        self.plugins.listing = Listing::Reading;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { catalog.installed() })
                .await;
            this.update(cx, |view, cx| {
                if view.plugins.read == read {
                    view.plugins.listing = match result {
                        Ok(installed) => Listing::Read(installed),
                        Err(_) => Listing::Failed,
                    };
                    cx.notify();
                }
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
        let has_catalog = catalog(cx).is_some();
        if has_catalog && self.plugins.listing == Listing::NotRead {
            self.read_plugins(cx);
        }
        let mut page = column().child(page_header(
            category.label_in(language),
            category.summary_in(language),
            palette,
        ));
        if !has_catalog {
            page = page.child(page_note(text(Key::PluginsUnavailable, language), palette));
        }
        let installed = glass_panel(palette).child(section_header(
            text(Key::PluginsInstalled, language),
            None,
            palette,
        ));
        let installed = match &self.plugins.listing {
            Listing::NotRead if !has_catalog => {
                installed.child(note(text(Key::PluginsNone, language), palette))
            }
            Listing::NotRead | Listing::Reading => {
                installed.child(note(text(Key::PluginsReading, language), palette))
            }
            Listing::Failed => installed.child(error_note(
                "plugins-not-read",
                text(Key::PluginsNotRead, language),
                palette,
            )),
            Listing::Read(plugins) if plugins.is_empty() => {
                installed.child(note(text(Key::PluginsNone, language), palette))
            }
            Listing::Read(plugins) => {
                installed.children(plugins.iter().map(|plugin| row(plugin, palette, language)))
            }
        };
        page.child(installed)
            .child(fact_list(
                text(Key::PageComingLater, language),
                &said(LATER, language),
                palette,
            ))
            .into_any_element()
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
    div().child(row)
}

/// Where a plugin stands, in `language`.
pub(super) fn state_text(status: PluginStatus, language: Language) -> String {
    match status {
        PluginStatus::Disabled => text(Key::PluginsStateOff, language).to_owned(),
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
