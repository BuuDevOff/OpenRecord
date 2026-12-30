//! The plugin of a destination that is one (ADR-0452): the form lists the
//! installed plugins that hold the permission to take the stream, in place
//! of the protocol, the server and the key, which a plugin has none of.
//!
//! The choice is kept as the address in the form's server field, which is
//! not shown: it is saved, read back and checked as any other.

use gpui::{div, prelude::*, Context, Div, Role};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginStatus};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::plugin::Capability;
use openrecord_domain::stream::{addressed_plugin, plugin_address, Destination};

use super::form::FormModel;
use super::{services, Flow};
use crate::components::{field, FieldMessage};
use crate::locale::{say, say_with, Key, Language};
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::page::note;
use crate::views::settings::plugins::state_text;
use crate::views::settings::SettingsView;

/// An installed plugin that may take the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) struct PluginChoice {
    /// The address of a destination that is it.
    pub address: String,
    /// Its name.
    pub name: String,
    /// Where it stands; `None` when it is chosen and not installed, or no
    /// longer holds the permission.
    pub status: Option<PluginStatus>,
}

fn choice(plugin: InstalledPlugin) -> PluginChoice {
    PluginChoice {
        address: plugin_address(&plugin.manifest.id),
        name: plugin.manifest.name,
        status: Some(plugin.status),
    }
}

/// The plugins to choose from. Reads files.
fn read(catalog: Option<&PluginCatalog>) -> Vec<PluginChoice> {
    let installed = catalog.and_then(|catalog| catalog.installed().ok());
    installed
        .unwrap_or_default()
        .into_iter()
        .filter(|plugin| plugin.granted.contains(&Capability::StreamOutput))
        .map(choice)
        .collect()
}

/// What is wrong with the plugin at `address`, if anything: none is
/// chosen, or another destination of `existing` is the same one, which
/// takes one stream.
pub(super) fn error(
    address: &str,
    existing: &[Destination],
    editing: Option<DestinationId>,
) -> Option<String> {
    if addressed_plugin(address).is_none() {
        return Some(say(Key::DestPluginNone).to_owned());
    }
    existing
        .iter()
        .find(|one| Some(one.id) != editing && one.ingest_url.as_deref() == Some(address))
        .map(|one| say_with(Key::DestPluginTaken, &[("channel", &one.channel)]))
}

/// The rows of the form: the `plugins` read, and the one at `chosen` when
/// it is not among them, so that an edit shows what is saved.
fn rows(plugins: &[PluginChoice], chosen: &str) -> Vec<PluginChoice> {
    let mut rows = plugins.to_vec();
    if rows.iter().all(|plugin| plugin.address != chosen) {
        rows.extend(addressed_plugin(chosen).map(|plugin| PluginChoice {
            address: chosen.to_owned(),
            name: plugin.to_string(),
            status: None,
        }));
    }
    rows
}

impl SettingsView {
    /// Read the plugins for the open form, if it is for one, on the
    /// background executor. The only one there is is chosen.
    pub(super) fn load_plugins(&mut self, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &self.destinations.flow else {
            return;
        };
        if !form.model.platform.is_plugin() {
            return;
        }
        let number = form.number;
        let catalog = services(cx).and_then(|services| services.plugins);
        cx.spawn(async move |view, cx| {
            let plugins = cx
                .background_executor()
                .spawn(async move { read(catalog.as_deref()) })
                .await;
            view.update(cx, |view, cx| view.apply_plugins(number, plugins, cx))
                .ok();
        })
        .detach();
    }

    fn apply_plugins(
        &mut self,
        number: u64,
        plugins: Vec<PluginChoice>,
        cx: &mut Context<'_, Self>,
    ) {
        let Flow::Form(form) = &mut self.destinations.flow else {
            return;
        };
        if form.number != number {
            return;
        }
        let none_yet = form.url.read(cx).text().is_empty();
        if let ([only], true) = (plugins.as_slice(), none_yet) {
            let address = only.address.clone();
            form.url.update(cx, |url, cx| url.set_text(&address, cx));
        }
        form.model.plugins = Some(plugins);
        cx.notify();
    }

    /// Choose the plugin at `address` in the form.
    pub(super) fn set_form_plugin(&mut self, address: &str, cx: &mut Context<'_, Self>) {
        let Flow::Form(form) = &self.destinations.flow else {
            return;
        };
        let attempted = form.model.attempted;
        form.url.update(cx, |url, cx| url.set_text(address, cx));
        if attempted {
            self.validate_form(cx);
        }
        cx.notify();
    }

    /// The plugins to choose from, `chosen` marked, and what one gets.
    pub(super) fn plugin_field(
        &mut self,
        model: &FormModel,
        chosen: &str,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let rows = rows(model.plugins.as_deref().unwrap_or_default(), chosen);
        let mut list = div()
            .id("plugin-list")
            .role(Role::RadioGroup)
            .aria_label(say(Key::DestPluginChoice))
            .flex()
            .flex_col()
            .gap(px(2.0));
        if rows.is_empty() && model.plugins.is_some() {
            list = list.child(note(say(Key::DestPluginNoneInstalled), palette));
        }
        for (position, plugin) in rows.into_iter().enumerate() {
            let state = plugin.status.map_or_else(
                || say(Key::DestPluginMissing).to_owned(),
                |status| state_text(status, language),
            );
            let selected = plugin.address == chosen;
            let address = plugin.address;
            let row = self
                .radio_row(
                    ("plugin-choice", position),
                    selected,
                    plugin.name,
                    state,
                    palette,
                    cx,
                )
                .on_click(cx.listener(move |view, _, _, cx| view.set_form_plugin(&address, cx)));
            list = list.child(row);
        }
        div().flex().flex_col().gap(px(spacing::S)).child(field(
            say(Key::DestPluginChoice),
            list,
            FieldMessage::error_or_help(model.errors.url.clone(), say(Key::DestPluginHelp)),
            palette,
        ))
    }
}
