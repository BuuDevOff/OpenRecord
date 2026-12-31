//! What a plugin lets the user set on the inspected source, as real controls
//! (ADR-0468).
//!
//! The plugin says what it offers once it runs: it is read again every
//! [`READ_PERIOD`] while the inspector is open, with the sounds of the mixer
//! and what is wrong with the files chosen, on the background executor.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use gpui::{div, prelude::*, Context, Div, Entity, SharedString, Subscription, Task, Window};
use openrecord_application::ports::plugin_pictures::{PictureProblem, PluginPictures};
use openrecord_application::ports::sound_choices::{sound_choices, SoundChoice};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::scene::GestureId;
use openrecord_domain::ids::SourceId;
use openrecord_domain::plugin::settings::{keep, shown, SettingKind, SettingValues, SourceSetting};
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{ItemContent, SceneCollection};
use openrecord_domain::source::{CaptureTarget, SourceKind};

use super::draw::caption;
use super::model::file_name;
use super::plugin_filters::READ_PERIOD;
use super::{SourceInspector, Stop};
use crate::components::{
    NumberRange, SettingChoice, SettingControl, SettingControls, SettingEvent, SettingRow,
};
use crate::locale::{current, say, say_with, Key};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::production::scenes::plugin_settings::picture_problem;

/// What was read of the plugin of the inspected source.
#[derive(Debug, Clone, Default, PartialEq)]
struct Read {
    offered: Vec<SourceSetting>,
    /// The value and the name of each sound of the mixer.
    sounds: Vec<(String, SharedString)>,
    /// What is wrong with the files chosen, by key.
    problems: BTreeMap<String, PictureProblem>,
}

/// The settings of the inspected source.
#[derive(Debug)]
pub(super) struct SourceSettings {
    controls: Entity<SettingControls>,
    read: Read,
    /// What is dragged, held or typed.
    gesture: Option<(SharedString, GestureId)>,
    /// Reads the plugin while the inspector is open.
    reading: Task<()>,
    _events: Subscription,
}

/// Where the values of a source are, and the plugin they are for.
struct Shows {
    source: SourceId,
    plugin: CaptureTarget,
    values: SettingValues,
}

impl SourceSettings {
    pub(super) fn new(cx: &mut Context<'_, SourceInspector>) -> Self {
        let controls = cx.new(|_| SettingControls::new());
        let events = cx.subscribe(&controls, |inspector, _, event: &SettingEvent, cx| {
            inspector.on_setting(event.clone(), cx);
        });
        Self {
            controls,
            read: Read::default(),
            gesture: None,
            reading: Task::ready(()),
            _events: events,
        }
    }
}

/// What is read of `plugin`, whose values are `values`. It may block.
fn read(
    pictures: &dyn PluginPictures,
    routing: Option<&AudioRoutingService>,
    plugin: &str,
    values: &SettingValues,
) -> Read {
    let Ok(plugin) = PluginId::parse(plugin) else {
        return Read::default();
    };
    let offered = pictures.settings(&plugin);
    let mut problems = BTreeMap::new();
    for setting in &offered {
        let file = setting.value_in(values);
        if let Some(problem) = problem_of(pictures, setting, &file) {
            problems.insert(setting.key.clone(), problem);
        }
    }
    let listens = offered.iter().any(|one| one.kind == SettingKind::Sound);
    let document = routing
        .filter(|_| listens)
        .map(AudioRoutingService::document);
    let sounds = document.map_or_default(|document| {
        let named = sound_choices(&document).into_iter().filter_map(|sound| {
            let name = match sound {
                SoundChoice::Mix => say(Key::SettingSoundMix).into(),
                sound => SharedString::from(sound.name_in(&document)?.to_owned()),
            };
            Some((sound.to_string(), name))
        });
        named.collect()
    });
    Read {
        offered,
        sounds,
        problems,
    }
}

/// Why `file` cannot be given for `setting`, if it is one and it cannot.
fn problem_of(
    pictures: &dyn PluginPictures,
    setting: &SourceSetting,
    file: &str,
) -> Option<PictureProblem> {
    if file.is_empty() {
        return None;
    }
    match &setting.kind {
        SettingKind::Picture => pictures.picture_problem(Path::new(file)),
        SettingKind::File { extensions } => pictures.file_problem(Path::new(file), extensions),
        _ => None,
    }
}

/// The sounds to pick from, with `value` even when the mixer has it no more.
fn sounds(known: &[(String, SharedString)], value: &str) -> Vec<SettingChoice> {
    let gone = || (value.to_owned(), say(Key::SettingSoundGone).into());
    let missing = (!known.iter().any(|(known, _)| known == value)).then(gone);
    let all = known.iter().cloned().chain(missing);
    all.map(|(value, label)| SettingChoice { value, label })
        .collect()
}

/// `setting` as a row, with the value it has in `values`.
fn row(setting: &SourceSetting, values: &SettingValues, read: &Read) -> SettingRow {
    let language = current().code();
    let value = setting.value_in(values);
    let control = match &setting.kind {
        SettingKind::Choice { options, .. } => SettingControl::Choice {
            options: options
                .iter()
                .map(|option| SettingChoice {
                    value: option.value.clone(),
                    label: option.label.in_language(language).to_owned().into(),
                })
                .collect(),
            value,
        },
        SettingKind::Toggle { .. } => SettingControl::Toggle {
            on: value == "true",
        },
        SettingKind::Number {
            min,
            max,
            step,
            default,
        } => SettingControl::Number {
            range: NumberRange {
                min: *min,
                max: *max,
                step: *step,
            },
            default: *default,
            value: value.parse().unwrap_or(*default),
        },
        SettingKind::Color { default } => SettingControl::Color {
            value: openrecord_domain::plugin::effect::color_of(&value).unwrap_or(*default),
        },
        SettingKind::Text { max_chars, .. } => SettingControl::Text {
            value,
            max_chars: usize::from(*max_chars),
        },
        SettingKind::Picture | SettingKind::File { .. } => SettingControl::File {
            name: (!value.is_empty()).then(|| file_name(&value)),
            problem: read
                .problems
                .get(&setting.key)
                .map(|problem| say(picture_problem(*problem)).into()),
        },
        SettingKind::Sound => SettingControl::Choice {
            options: sounds(&read.sounds, &value),
            value,
        },
    };
    SettingRow {
        key: setting.key.clone().into(),
        label: setting.label.in_language(language).to_owned().into(),
        control,
    }
}

impl SourceInspector {
    /// The plugin the inspected source shows, in `collection`.
    fn shows_plugin(&self, collection: &SceneCollection) -> Option<Shows> {
        let (scene, item) = self.target?;
        let ItemContent::Source(source) = collection.item(scene, item)?.content else {
            return None;
        };
        match &collection.source(source)?.kind {
            SourceKind::Plugin {
                plugin: Some(plugin),
                settings,
            } => Some(Shows {
                source,
                plugin: plugin.clone(),
                values: settings.clone(),
            }),
            _ => None,
        }
    }

    /// Read the plugin of the inspected source while the inspector is open.
    /// Closing it, or opening it on another item, drops the task.
    pub(super) fn watch_settings(&mut self, cx: &mut Context<'_, Self>) {
        self.settings.read = Read::default();
        self.settings.reading = Task::ready(());
        self.show_settings(cx);
        let services = cx.global::<UiServices>();
        let Some(pictures) = services.plugin_pictures.clone() else {
            return;
        };
        let routing = services.audio.routing.clone();
        self.settings.reading = cx.spawn(async move |this, cx| loop {
            let shows = this.read_with(cx, |inspector, _| inspector.shows_plugin(&inspector.read));
            let Ok(shows) = shows else {
                return;
            };
            if let Some(Shows { plugin, values, .. }) = shows {
                let (pictures, routing) = (Arc::clone(&pictures), routing.clone());
                let look =
                    async move { read(&*pictures, routing.as_deref(), &plugin.key, &values) };
                let read = cx.background_spawn(look).await;
                let shown = this.update(cx, |inspector, cx| {
                    if inspector.settings.read != read {
                        inspector.settings.read = read;
                        inspector.show_settings(cx);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
            cx.background_executor().timer(READ_PERIOD).await;
        });
    }

    /// Stop reading the plugin, and show none.
    pub(super) fn leave_settings(&mut self, cx: &mut Context<'_, Self>) {
        self.end_setting_gesture();
        self.settings.reading = Task::ready(());
        self.settings.read = Read::default();
        self.show_settings(cx);
    }

    /// Show the settings with the values the source has now.
    pub(super) fn show_settings(&mut self, cx: &mut Context<'_, Self>) {
        let read = &self.settings.read;
        let rows = self.shows_plugin(&self.read).map_or_default(|shows| {
            let shown = shown(&read.offered, &shows.values).into_iter();
            shown.map(|one| row(one, &shows.values, read)).collect()
        });
        self.settings
            .controls
            .update(cx, |controls, cx| controls.set_rows(rows, cx));
    }

    fn end_setting_gesture(&mut self) {
        if let Some((_, gesture)) = self.settings.gesture.take() {
            self.service.end_gesture(gesture);
        }
    }

    fn on_setting(&mut self, event: SettingEvent, cx: &mut Context<'_, Self>) {
        match event {
            SettingEvent::Set { key, value, held } => {
                let going = self.settings.gesture.as_ref();
                if !held || going.is_some_and(|(of, _)| *of != key) {
                    self.end_setting_gesture();
                }
                if held && self.settings.gesture.is_none() {
                    let gesture = self.service.begin_gesture();
                    self.settings.gesture = Some((key.clone(), gesture));
                }
                let gesture = self.settings.gesture.as_ref().map(|(_, gesture)| *gesture);
                self.set_setting(key.to_string(), value, gesture, cx);
            }
            SettingEvent::Released => self.end_setting_gesture(),
            SettingEvent::ChooseFile { key } => self.choose_setting_file(&key, cx),
        }
    }

    /// Keep `value` under `key` for the inspected source.
    fn set_setting(
        &mut self,
        key: String,
        value: String,
        gesture: Option<GestureId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(shows) = self.shows_plugin(&self.service.snapshot()) else {
            return;
        };
        let Shows {
            source,
            plugin,
            values: mut settings,
        } = shows;
        self.settings.read.problems.remove(&key);
        keep(&mut settings, key, value, &self.settings.read.offered);
        let plugin = Some(plugin);
        let kind = SourceKind::Plugin { plugin, settings };
        let result = self.service.set_source_kind(source, kind, gesture);
        self.report(result, cx);
        // Also puts back what was refused.
        self.show_settings(cx);
    }

    /// Ask for the file of the setting `key`, and look at it before it is
    /// kept.
    fn choose_setting_file(&mut self, key: &SharedString, cx: &mut Context<'_, Self>) {
        let mut offered = self.settings.read.offered.iter();
        let Some(setting) = offered.find(|one| one.key == **key).cloned() else {
            return;
        };
        let Some(pictures) = cx.global::<UiServices>().plugin_pictures.clone() else {
            return;
        };
        let (target, opened) = (self.target, self.opened);
        let prompt = say_with(
            Key::SettingFilePrompt,
            &[("label", setting.label.in_language(current().code()))],
        );
        let picked = pick_path(OpenRequest::file(prompt), cx);
        cx.spawn(async move |this, cx| {
            let notice = match picked.await {
                Picked::Cancelled => return,
                Picked::Failed => Key::SlideshowNoDialog,
                Picked::Chosen(path) => match path.to_str().map(str::to_owned) {
                    None => Key::SlideshowBadPath,
                    Some(file) => {
                        let key = setting.key.clone();
                        let look = async move {
                            let problem = problem_of(&*pictures, &setting, &file);
                            (file, problem)
                        };
                        let (file, problem) = cx.background_spawn(look).await;
                        if let Some(problem) = problem {
                            picture_problem(problem)
                        } else {
                            this.update(cx, |inspector, cx| {
                                // The one it was asked for, still.
                                if (inspector.target, inspector.opened) == (target, opened) {
                                    inspector.set_setting(key, file, None, cx);
                                }
                            })
                            .ok();
                            return;
                        }
                    }
                },
            };
            this.update(cx, |inspector, cx| {
                inspector.notice = Some(notice.into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The settings of the plugin, under their caption; `None` without any.
    pub(super) fn settings_section(
        &mut self,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let controls = self.settings.controls.clone();
        if controls.read(cx).is_empty() {
            return None;
        }
        let focuses = controls.update(cx, SettingControls::focus_order);
        for (number, focus) in focuses.into_iter().enumerate() {
            let stop = Stop::Setting(number);
            if focus.is_focused(window) && self.focused != Some(stop) {
                if let Some(at) = controls.read(cx).bounds_of(&focus, cx) {
                    self.bring_into_view(at);
                }
            }
            self.stops.insert(stop, focus);
            order.push(stop);
        }
        let name = self.shows_plugin(&self.read)?.plugin.label;
        let heading = say_with(Key::InspectPluginSettings, &[("name", &name)]);
        let section = div()
            .debug_selector(|| "inspector-settings".to_owned())
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::S))
            .child(caption(heading, palette.text_muted))
            .child(controls);
        Some(section)
    }

    /// The settings whose file cannot be given.
    #[cfg(test)]
    pub(super) fn settings_problems(&self) -> Vec<String> {
        self.settings.read.problems.keys().cloned().collect()
    }

    /// Scroll the panel by no more than what shows `at`.
    pub(super) fn bring_into_view(&self, at: gpui::Bounds<gpui::Pixels>) {
        let (view, mut offset) = (self.scroll.bounds(), self.scroll.offset());
        let margin = px(spacing::S);
        if at.bottom() > view.bottom() - margin {
            offset.y -= at.bottom() - view.bottom() + margin;
        }
        if at.top() < view.top() + margin {
            offset.y += view.top() + margin - at.top();
        }
        self.scroll.set_offset(offset);
    }
}
