//! A plugin source's settings in its item's menu (ADR-0306): the
//! installed plugins that provide a video source, the one shown marked.
//!
//! They are read on the background executor each time the menu opens; the
//! menu shows the previous list meanwhile. One that is turned off is
//! listed too: the source then says that it does not run.

use std::collections::BTreeMap;
use std::path::Path;

use gpui::Context;
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostError};
use openrecord_application::ports::plugin_pictures::{PictureProblem, PluginSourceProblem};
use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::settings::{keep, SettingKind, SettingValues, SourceSetting};
use openrecord_domain::plugin::Capability;
use openrecord_domain::scene::ItemContent;
use openrecord_domain::source::{CaptureTarget, SourceKind};

use super::menus::{entry, hinted, Command, MenuLine};
use super::source_settings::{file_name, target_lines, Targets, IN_USE};
use super::{Pane, ScenesRail};
use crate::locale::{current, say, text, Key};
use crate::services::UiServices;
use crate::views::production::selection::ItemOn;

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
    target_lines(source, plugin, plugins, captions)
}

/// What the installed plugins let the user set, by plugin identifier.
pub(super) type PluginSettings = BTreeMap<String, Vec<SourceSetting>>;

/// Why the pictures chosen for plugins cannot be given to them, by path.
pub(super) type PictureProblems = BTreeMap<String, PictureProblem>;

/// `problem` in a sentence.
pub(in crate::views::production) const fn picture_problem(problem: PictureProblem) -> Key {
    match problem {
        PictureProblem::NotFound => Key::PluginPictureNotFound,
        PictureProblem::NotAPicture => Key::PluginPictureNotOne,
        PictureProblem::TooLarge => Key::PluginPictureTooLarge,
        PictureProblem::NotThatKind => Key::PluginFileNotThatKind,
    }
}

/// The settings the plugin of `source` offers, with the ones in use
/// marked: a caption, then an entry per option. A picture among `problems`
/// says why it is not shown. A plugin that offers more than a menu can hold
/// has one entry, which opens the inspector (ADR-0468).
pub(super) fn setting_lines(
    source: SourceId,
    offered: &[SourceSetting],
    values: &SettingValues,
    problems: &PictureProblems,
) -> Vec<MenuLine> {
    let language = current().code();
    let mut lines = Vec::new();
    if offered.iter().any(SourceSetting::is_of_0_1_4) {
        // Sliders, colors and texts are no lines of a menu.
        let open = say(Key::PluginSettingsOpen);
        lines.push(MenuLine::Separator);
        lines.push(entry(open, &[], Command::InspectItem));
        return lines;
    }
    for (index, setting) in offered.iter().enumerate() {
        let label = setting.label.in_language(language).to_owned();
        let value = setting.value_in(values);
        let option = |label: String, option: usize, used: bool| {
            let command = Command::PluginSetting(source, (index, option));
            hinted(entry(label, &[], command), used.then(|| say(IN_USE)))
        };
        lines.push(MenuLine::Separator);
        match &setting.kind {
            SettingKind::Choice { options, .. } => {
                lines.push(MenuLine::Caption(label));
                lines.extend(options.iter().enumerate().map(|(number, one)| {
                    let label = one.label.in_language(language).to_owned();
                    option(label, number, one.value == value)
                }));
            }
            SettingKind::Toggle { .. } => {
                let on = value == "true";
                lines.push(option(label, usize::from(!on), on));
            }
            SettingKind::Picture => {
                lines.push(MenuLine::Caption(label));
                if let Some(name) = file_name(&value) {
                    lines.push(MenuLine::Caption(name));
                    let problem = problems.get(&value).copied();
                    let problem = problem.map(|problem| say(picture_problem(problem)).into());
                    lines.extend(problem.map(MenuLine::Caption));
                    lines.push(option(say(Key::PluginSettingNoPicture).into(), 1, false));
                }
                lines.push(option(say(Key::RailChooseImage).into(), 0, false));
            }
            // Set in the inspector, as said above.
            _ => {}
        }
    }
    lines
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
    /// Whether `item` shows a plugin source.
    pub(super) fn shows_plugin(&self, item: ItemOn) -> bool {
        let content = self.item_on(item).map(|item| &item.content);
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
        self.captures.plugin_actions = cx.global::<UiServices>().plugin_actions.all();
        if self.plugins_task.is_some() {
            return;
        }
        let Some(catalog) = cx.global::<UiServices>().plugins.clone() else {
            self.captures.plugins =
                Targets::Failed(text(Key::PluginSourceNotInThisBuild, current()).to_owned());
            return;
        };
        let pictures = cx.global::<UiServices>().plugin_pictures.clone();
        let spawned = cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let installed = catalog.installed()?;
                    let settings = pictures.map(|pictures| {
                        let ids = installed.iter().map(|plugin| &plugin.manifest.id);
                        ids.map(|id| (id.to_string(), pictures.settings(id)))
                            .collect::<PluginSettings>()
                    });
                    Ok::<_, PluginHostError>((installed, settings.unwrap_or_default()))
                })
                .await;
            this.update(cx, |rail, cx| {
                rail.plugins_task = None;
                rail.captures.plugins = match read {
                    Ok((installed, settings)) => {
                        rail.captures.plugin_settings = settings;
                        rail.look_at_pictures(cx);
                        Targets::Listed(shown_by_sources(installed))
                    }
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

    /// Look, off the interface's thread, at the pictures chosen for the
    /// plugins, on their own: one on a network may take long to answer.
    fn look_at_pictures(&self, cx: &mut Context<'_, Self>) {
        let Some(pictures) = cx.global::<UiServices>().plugin_pictures.clone() else {
            return;
        };
        let mut files = Vec::new();
        for source in self.snapshot.sources() {
            if let SourceKind::Plugin {
                plugin: Some(plugin),
                settings,
            } = &source.kind
            {
                let offered = self.captures.plugin_settings.get(&plugin.key);
                let offered = offered.into_iter().flatten();
                let of = offered.filter(|setting| setting.kind == SettingKind::Picture);
                files.extend(of.filter_map(|setting| settings.get(&setting.key).cloned()));
            }
        }
        files.retain(|file| !file.is_empty());
        cx.spawn(async move |this, cx| {
            let look = async move {
                let problems = files.into_iter().filter_map(|file| {
                    let problem = pictures.picture_problem(Path::new(&file))?;
                    Some((file, problem))
                });
                problems.collect::<PictureProblems>()
            };
            let problems = cx.background_executor().spawn(look).await;
            this.update(cx, |rail, cx| {
                rail.captures.picture_problems = problems;
                rail.rehighlight();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Show plugin number `index` of the list in the plugin source
    /// `source`.
    pub(super) fn choose_plugin(
        &mut self,
        source: SourceId,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::Plugin { plugin, .. }) = self.source_kind(source) else {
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
            // The settings of the one before are not this one's.
            settings: SettingValues::new(),
        };
        self.set_kind(source, kind, cx);
    }

    /// Choose option `option` of setting `index` of the plugin source
    /// `source`, as [`setting_lines`] numbers them.
    pub(super) fn set_plugin_setting(
        &mut self,
        source: SourceId,
        (index, option): (usize, usize),
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::Plugin {
            plugin: Some(plugin),
            ..
        }) = self.source_kind(source)
        else {
            return;
        };
        let offered = self.captures.plugin_settings.get(&plugin.key);
        let Some(setting) = offered.and_then(|offered| offered.get(index)).cloned() else {
            return;
        };
        let value = match &setting.kind {
            SettingKind::Choice { options, .. } => {
                let Some(chosen) = options.get(option) else {
                    return;
                };
                chosen.value.clone()
            }
            SettingKind::Toggle { .. } => (option == 1).to_string(),
            SettingKind::Picture if option == 1 => String::new(),
            SettingKind::Picture => {
                let key = setting.key;
                self.pick_image(cx, move |rail, file, cx| {
                    rail.keep_plugin_picture(source, plugin.key, key, file, cx);
                });
                return;
            }
            _ => return,
        };
        self.keep_plugin_setting(source, &plugin.key, setting.key, value, cx);
    }

    /// Keep the picture `file` under `key` for `source`, or say why its
    /// plugin cannot be given it.
    fn keep_plugin_picture(
        &mut self,
        source: SourceId,
        plugin: String,
        key: String,
        file: String,
        cx: &mut Context<'_, Self>,
    ) {
        let pictures = cx.global::<UiServices>().plugin_pictures.clone();
        let opened = self.collection.opened;
        cx.spawn(async move |this, cx| {
            let look = async move {
                let problem = pictures.and_then(|it| it.picture_problem(Path::new(&file)));
                (file, problem)
            };
            let (file, problem) = cx.background_executor().spawn(look).await;
            this.update(cx, |rail, cx| {
                if !rail.still_edits(opened) {
                    return;
                }
                if let Some(problem) = problem {
                    rail.notice = Some((Pane::Sources, say(picture_problem(problem)).into()));
                    cx.notify();
                    return;
                }
                rail.captures.picture_problems.remove(&file);
                rail.keep_plugin_setting(source, &plugin, key, file, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Keep `value` under `key` for `source`, if it still shows `plugin`.
    fn keep_plugin_setting(
        &mut self,
        source: SourceId,
        plugin: &str,
        key: String,
        value: String,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(SourceKind::Plugin {
            plugin: Some(shown),
            mut settings,
        }) = self.source_kind(source)
        else {
            return;
        };
        if shown.key != plugin {
            return;
        }
        let offered = self.captures.plugin_settings.get(plugin);
        keep(
            &mut settings,
            key,
            value,
            offered.map_or(&[], Vec::as_slice),
        );
        let kind = SourceKind::Plugin {
            plugin: Some(shown),
            settings,
        };
        self.set_kind(source, kind, cx);
    }
}

// The rail test opens the sample scenes, which only debug builds have.
#[cfg(all(test, debug_assertions))]
#[path = "plugin_settings_tests.rs"]
mod tests;
