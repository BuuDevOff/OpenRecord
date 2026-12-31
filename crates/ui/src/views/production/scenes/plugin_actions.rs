//! What the user can ask of the plugin of a source, in the source's menu
//! (ADR-0462): a button for each action the plugin offers while it runs.
//! Their shortcuts are chosen on the Hotkeys page.

use gpui::Context;
use openrecord_application::services::plugin_actions::PluginAction;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind};

use super::menus::{entry, Command, MenuLine};
use super::{Pane, ScenesRail};
use crate::locale::{current, say, Key};
use crate::services::UiServices;

/// The actions of `plugin` among `actions`, in its own order.
fn of<'a>(
    plugin: &'a str,
    actions: &'a [PluginAction],
) -> impl Iterator<Item = &'a PluginAction> + 'a {
    let is = move |action: &&PluginAction| action.id.plugin.as_str() == plugin;
    actions.iter().filter(is)
}

/// The lines of the actions of `plugin`, which `source` shows; none when it
/// offers none.
pub(super) fn action_lines(
    source: SourceId,
    plugin: Option<&CaptureTarget>,
    actions: &[PluginAction],
) -> Vec<MenuLine> {
    let language = current().code();
    let actions = plugin.map(|plugin| of(&plugin.key, actions));
    let entries: Vec<MenuLine> = actions
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(index, action)| {
            let label = action.label.in_language(language);
            entry(label, &[], Command::AskPlugin(source, index))
        })
        .collect();
    if entries.is_empty() {
        return entries;
    }
    [
        MenuLine::Separator,
        MenuLine::Section(say(Key::RailPluginActions)),
    ]
    .into_iter()
    .chain(entries)
    .collect()
}

impl ScenesRail {
    /// Ask the plugin of `source` for its action number `index`, as
    /// [`action_lines`] numbers them, and say so when it did not get it.
    pub(super) fn ask_plugin(
        &mut self,
        source: SourceId,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::Plugin {
            plugin: Some(plugin),
            ..
        }) = self.source_kind(source)
        else {
            return;
        };
        let Some(action) = of(&plugin.key, &self.captures.plugin_actions).nth(index) else {
            return;
        };
        if !cx.global::<UiServices>().plugin_actions.press(&action.id) {
            self.notice = Some((Pane::Sources, say(Key::RailPluginActionLost).into()));
            cx.notify();
        }
    }
}

#[cfg(test)]
#[path = "plugin_actions_tests.rs"]
mod tests;
