//! A plugin source's settings in its item's menu (ADR-0306): the
//! installed plugins that provide a video source, the one shown marked.
//!
//! They are read on the background executor each time the menu opens; the
//! menu shows the previous list meanwhile. One that is turned off is
//! listed too: the source then says that it does not run.

use gpui::Context;
use openrecord_application::ports::plugin_host::InstalledPlugin;
use openrecord_application::ports::plugin_pictures::PluginSourceProblem;
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::plugin::Capability;
use openrecord_domain::scene::ItemContent;
use openrecord_domain::source::{CaptureTarget, SourceKind};

use super::menus::MenuLine;
use super::source_settings::{target_lines, Targets};
use super::ScenesRail;
use crate::locale::{current, text, Key};
use crate::services::UiServices;

/// The settings lines of the plugin source `source`, which shows
/// `plugin`.
pub(super) fn plugin_lines(
    source: SourceId,
    plugin: Option<&CaptureTarget>,
    plugins: &Targets,
) -> Vec<MenuLine> {
    let captions = [
        Key::PluginSourceLoading,
        Key::PluginSourceNone,
        Key::PluginSourceMissing,
    ];
    target_lines(
        source,
        plugin,
        plugins,
        captions.map(|key| text(key, current())),
    )
}

/// The sentence of a plugin source's problem in the language of the
/// moment, when `reason` is one.
pub(super) fn plugin_reason(reason: &str) -> Option<&'static str> {
    let key = match PluginSourceProblem::of_reason(reason)? {
        PluginSourceProblem::NotChosen => Key::PluginSourceNotChosen,
        PluginSourceProblem::NotInThisBuild => Key::PluginSourceNotInThisBuild,
        PluginSourceProblem::NotRunning => Key::PluginSourceNotRunning,
        PluginSourceProblem::TextNotDrawn => Key::PluginSourceTextNotDrawn,
    };
    Some(text(key, current()))
}

/// The plugins of `installed` that a source can show, by name.
fn shown_by_sources(installed: Vec<InstalledPlugin>) -> Vec<CaptureTarget> {
    let mut list: Vec<CaptureTarget> = installed
        .into_iter()
        .map(|plugin| plugin.manifest)
        .filter(|manifest| manifest.capabilities.contains(&Capability::VideoSource))
        .map(|manifest| CaptureTarget {
            key: manifest.id.to_string(),
            label: manifest.name,
        })
        .collect();
    list.sort_by(|a, b| (&a.label, &a.key).cmp(&(&b.label, &b.key)));
    list
}

impl ScenesRail {
    /// Whether `item` of the active scene shows a plugin source.
    pub(super) fn shows_plugin(&self, item: SceneItemId) -> bool {
        let content = self
            .active_scene()
            .and_then(|scene| scene.item(item))
            .map(|item| &item.content);
        let Some(ItemContent::Source(source)) = content else {
            return false;
        };
        self.snapshot
            .source(*source)
            .is_some_and(|source| matches!(source.kind, SourceKind::Plugin { .. }))
    }

    /// Read the installed plugins again. Reading them opens their
    /// manifests, so it is done off the interface's thread.
    pub(super) fn refresh_plugins(&mut self, cx: &mut Context<'_, Self>) {
        if self.plugins_task.is_some() {
            return;
        }
        let Some(catalog) = cx.global::<UiServices>().plugins.clone() else {
            self.captures.plugins =
                Targets::Failed(text(Key::PluginSourceNotInThisBuild, current()).to_owned());
            return;
        };
        let spawned = cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { catalog.installed() })
                .await;
            this.update(cx, |rail, cx| {
                rail.plugins_task = None;
                rail.captures.plugins = match read {
                    Ok(installed) => Targets::Listed(shown_by_sources(installed)),
                    Err(_) => {
                        Targets::Failed(text(Key::PluginSourceUnreadable, current()).to_owned())
                    }
                };
                rail.rehighlight();
                cx.notify();
            })
            .ok();
        });
        self.plugins_task = Some(spawned);
    }

    /// Show plugin number `index` of the list in the plugin source
    /// `source`.
    pub(super) fn choose_plugin(
        &mut self,
        source: SourceId,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::Plugin { plugin }) = self.source_kind(source) else {
            return;
        };
        let Targets::Listed(list) = &self.captures.plugins else {
            return;
        };
        let Some(chosen) = list.get(index).cloned() else {
            return;
        };
        if plugin.is_some_and(|now| now.key == chosen.key) {
            return;
        }
        let kind = SourceKind::Plugin {
            plugin: Some(chosen),
        };
        self.set_kind(source, kind, cx);
    }
}

// The rail test opens the sample scenes, which only debug builds have.
#[cfg(all(test, debug_assertions))]
#[path = "plugin_settings_tests.rs"]
mod tests;
