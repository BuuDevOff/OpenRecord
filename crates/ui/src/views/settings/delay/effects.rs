//! What plays while a delay builds and how a stream moves inside its delay,
//! on the Instant Delay page (`TASK.md` 17.7a to 17.7d, 17.10b; ADR-0301):
//! the filler, the replays, their sign and speed, the speed of a gradual
//! catch-up, and whether marked spans are jumped over.
//!
//! Each choice is saved at once through the preferences port, on the
//! background executor. The profile of the storage section bounds them: a
//! choice the profile does not play is kept and not shown, and a line says
//! which profile plays it. The next stream delayed uses them.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, FontWeight, Role, SharedString, Toggled};
use openrecord_application::ports::preferences::{
    DelayEffectsPreferences, DelayFiller, DelayProfile, PreferencesStore,
};
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_domain::ids::SceneId;

use super::super::page::{error_note, note};
use super::super::recording::path_box;
use super::super::SettingsView;
use crate::components::{
    button, glass_panel, section_header, segmented, toggle, ButtonKind, OnChange, SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// The focus handle of the choice of the filler.
pub(super) const FILLER: &str = "delay-filler";
/// The focus handle of the button that picks the filler's file.
pub(super) const FILLER_FILE: &str = "delay-filler-file";
/// The focus handles of the scenes that can fill a delay.
pub(super) const FILLER_SCENE: &str = "delay-filler-scene";
/// The focus handle of the replays' speed.
pub(super) const SLOW: &str = "delay-slow-motion";
/// The focus handle of the catch-up's speed.
pub(super) const CATCH_UP: &str = "delay-catch-up";
/// The focus handle of how often a moment is replayed.
pub(super) const REPLAYS: &str = "delay-replays";

/// The speeds of a replay the page offers, in hundredths.
const SLOW_SPEEDS: [Option<u16>; 4] = [None, Some(75), Some(50), Some(25)];
/// The speeds of a catch-up the page offers.
const CATCH_UP_SPEEDS: [Option<u16>; 5] = [None, Some(105), Some(125), Some(150), Some(200)];
/// How often a moment may be replayed, as the page offers it.
const REPLAY_COUNTS: [u8; 4] = [0, 1, 2, 5];

/// A switch of the section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Switch {
    /// Replay only what the viewers saw.
    BroadcastOnly,
    /// Draw the REPLAY sign.
    Sign,
    /// Jump over marked spans while catching up.
    SkipMarked,
}

impl Switch {
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::BroadcastOnly => "delay-replay-broadcast-only",
            Self::Sign => "delay-replay-sign",
            Self::SkipMarked => "delay-skip-marked",
        }
    }

    const fn title(self) -> Key {
        match self {
            Self::BroadcastOnly => Key::DelayReplayBroadcastOnly,
            Self::Sign => Key::DelayReplaySign,
            Self::SkipMarked => Key::DelaySkipMarked,
        }
    }

    const fn help(self) -> Key {
        match self {
            Self::BroadcastOnly => Key::DelayReplayBroadcastOnlyHelp,
            Self::Sign => Key::DelayReplaySignHelp,
            Self::SkipMarked => Key::DelaySkipMarkedHelp,
        }
    }

    const fn is_on(self, effects: &DelayEffectsPreferences) -> bool {
        match self {
            Self::BroadcastOnly => effects.broadcast_only,
            Self::Sign => effects.replay_sign,
            Self::SkipMarked => effects.skip_marked,
        }
    }

    fn set(self, effects: &mut DelayEffectsPreferences, on: bool) {
        match self {
            Self::BroadcastOnly => effects.broadcast_only = on,
            Self::Sign => effects.replay_sign = on,
            Self::SkipMarked => effects.skip_marked = on,
        }
    }
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct EffectsRow {
    /// The effects as last read or saved; `None` until the first answer.
    shown: Option<DelayEffectsPreferences>,
    /// Picture or video is chosen and no file yet.
    picking: bool,
    busy: bool,
    problem: Option<String>,
}

impl EffectsRow {
    #[cfg(test)]
    pub(super) fn shown(&self) -> Option<&DelayEffectsPreferences> {
        self.shown.as_ref()
    }

    /// The filler shown as selected: replay, media, scene.
    fn selected(&self) -> usize {
        match self.shown.as_ref().map(|effects| &effects.filler) {
            _ if self.picking => 1,
            Some(DelayFiller::Media(_)) => 1,
            Some(DelayFiller::Scene { .. }) => 2,
            Some(DelayFiller::Replay) | None => 0,
        }
    }
}

/// `speed` in hundredths as a multiple, written as `language` writes it.
pub(super) fn speed_text(speed: u16, language: Language) -> String {
    let written = format!("{:.2}", f64::from(speed) / 100.0);
    let written = written.trim_end_matches('0').trim_end_matches('.');
    match language {
        Language::English => format!("{written}x"),
        Language::French => format!("{}\u{a0}×", written.replace('.', ",")),
    }
}

/// Where `value` is among `offered`: the nearest one below it when a file
/// holds another.
fn place<T: Copy + PartialOrd>(offered: &[T], value: T) -> usize {
    offered
        .iter()
        .position(|known| *known == value)
        .or_else(|| offered.iter().rposition(|known| *known < value))
        .unwrap_or_default()
}

fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

/// The scenes that can fill a delay, by name, and the key of the collection
/// they are of.
fn scenes(cx: &App) -> (Option<CollectionKey>, Vec<(SceneId, SharedString)>) {
    cx.try_global::<UiServices>().map_or_default(|services| {
        let (key, collection) = services.scenes.service.keyed_snapshot();
        let scenes = collection
            .scenes()
            .iter()
            .map(|scene| (scene.id, SharedString::from(scene.name.clone())))
            .collect();
        (key, scenes)
    })
}

/// The scene `filler` names among `scenes`, those of the collection `key`:
/// `Err` when it is not one of them, `None` when it names no scene. The
/// same number in another collection is another scene (ADR-0129).
fn chosen_scene(
    filler: &DelayFiller,
    key: Option<&CollectionKey>,
    scenes: &[(SceneId, SharedString)],
) -> Option<Result<SceneId, ()>> {
    let DelayFiller::Scene { scene, collection } = filler else {
        return None;
    };
    let here = collection.as_ref() == key && scenes.iter().any(|(id, _)| id == scene);
    Some(if here { Ok(*scene) } else { Err(()) })
}

impl SettingsView {
    /// What plays while the delayed content does not, and how the stream
    /// moves inside it.
    pub(super) fn delay_effects_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let row = &self.delay.effects;
        if row.shown.is_none() && !row.busy && row.problem.is_none() {
            self.read_delay_effects(cx);
        }
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::DelayEffectsSection, language),
            None,
            palette,
        ));
        let problem = self
            .delay
            .effects
            .problem
            .clone()
            .map(|reason| error_note("delay-effects-problem", reason, palette));
        let Some(effects) = self.delay.effects.shown.clone() else {
            return panel
                .children(problem)
                .child(note(text(Key::DelayReading, language), palette));
        };
        let profile = self.delay.policy.profile();
        let mut panel = panel;
        if profile.allows_clips() {
            panel = panel
                .child(self.delay_filler(&effects, language, palette, cx))
                .child(self.delay_replays(&effects, language, palette, cx));
        } else {
            panel = panel.child(note(text(Key::DelayEffectsCompetitive, language), palette));
        }
        if profile.allows_composition() {
            panel = panel
                .child(self.delay_switch(Switch::Sign, &effects, language, palette, cx))
                .child(self.delay_speeds(
                    SLOW,
                    Key::DelaySlowMotion,
                    Key::DelaySlowMotionHelp,
                    (&SLOW_SPEEDS, effects.slow_motion, Key::DelayOwnSpeed),
                    |effects, speed| effects.slow_motion = speed,
                    palette,
                    cx,
                ))
                .child(self.delay_speeds(
                    CATCH_UP,
                    Key::DelayCatchUp,
                    Key::DelayCatchUpHelp,
                    (&CATCH_UP_SPEEDS, effects.catch_up, Key::DelayCatchUpDrops),
                    |effects, speed| effects.catch_up = speed,
                    palette,
                    cx,
                ));
        } else if profile == DelayProfile::Balanced {
            panel = panel.child(note(text(Key::DelayEffectsBalanced, language), palette));
        }
        panel
            .child(self.delay_switch(Switch::SkipMarked, &effects, language, palette, cx))
            .children(problem)
    }

    /// The filler: the last moments, a file or a scene.
    fn delay_filler(
        &mut self,
        effects: &DelayEffectsPreferences,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let selected = self.delay.effects.selected();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                if index != selected {
                    view.choose_delay_filler(index, cx);
                }
            });
        });
        let choice = self.delay_choice(
            FILLER,
            Key::DelayFiller,
            &[
                text(Key::DelayFillerReplay, language).into(),
                text(Key::DelayFillerMedia, language).into(),
                text(Key::DelayFillerScene, language).into(),
            ],
            selected,
            &on_select,
            palette,
            cx,
        );
        let help = match selected {
            1 => Key::DelayFillerMediaHelp,
            2 => Key::DelayFillerSceneHelp,
            _ => Key::DelayFillerReplayHelp,
        };
        let block = div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(choice)
            .child(note(text(help, language), palette));
        match selected {
            1 => {
                let path = match &effects.filler {
                    DelayFiller::Media(path) => Some(path.display().to_string()),
                    DelayFiller::Replay | DelayFiller::Scene { .. } => None,
                };
                let label = text(Key::DelayFillerChooseFile, language);
                let focus = self.focus.get(FILLER_FILE, 0, cx);
                let pick = button(FILLER_FILE, label, ButtonKind::Secondary, false, palette)
                    .role(Role::Button)
                    .aria_label(label);
                let pick = self
                    .focusable(pick, &focus, radius::MD, palette)
                    .on_click(cx.listener(|_, _, _, cx| Self::pick_delay_filler(cx)));
                block
                    .children(path.map(|path| path_box(path.into(), palette)))
                    .child(div().flex().child(pick))
            }
            2 => block.child(self.delay_filler_scenes(effects, language, palette, cx)),
            _ => block,
        }
    }

    /// The scenes that can fill a delay, the chosen one lit.
    fn delay_filler_scenes(
        &mut self,
        effects: &DelayEffectsPreferences,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let (collection, scenes) = scenes(cx);
        let mut row = div().flex().flex_wrap().gap(px(spacing::S));
        if scenes.is_empty() {
            return row.child(note(text(Key::DelayFillerNoScene, language), palette));
        }
        let chosen = chosen_scene(&effects.filler, collection.as_ref(), &scenes);
        for (scene, name) in scenes {
            let on = chosen == Some(Ok(scene));
            let kind = if on {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            let focus = self.focus.get(FILLER_SCENE, scene.get(), cx);
            let element = button(
                (FILLER_SCENE, scene.get()),
                name.clone(),
                kind,
                false,
                palette,
            )
            .role(Role::RadioButton)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .aria_label(name);
            let filler = DelayFiller::Scene {
                scene,
                collection: collection.clone(),
            };
            row = row.child(
                self.focusable(element, &focus, radius::MD, palette)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let filler = filler.clone();
                        view.edit_delay_effects(move |effects| effects.filler = filler, cx);
                    })),
            );
        }
        let warning = (chosen == Some(Err(()))).then(|| {
            error_note(
                "delay-filler-gone",
                text(Key::DelayFillerSceneGone, language),
                palette,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(row)
            .children(warning)
    }

    /// How often a moment may be replayed, and which moments.
    fn delay_replays(
        &mut self,
        effects: &DelayEffectsPreferences,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = REPLAY_COUNTS
            .iter()
            .map(|count| match count {
                0 => text(Key::DelayReplaysNever, language).into(),
                count => count.to_string().into(),
            })
            .collect();
        let selected = place(&REPLAY_COUNTS, effects.max_replays);
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                if let Some(count) = REPLAY_COUNTS.get(index).copied() {
                    view.edit_delay_effects(move |effects| effects.max_replays = count, cx);
                }
            });
        });
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(self.delay_choice(
                REPLAYS,
                Key::DelayReplays,
                &labels,
                selected,
                &on_select,
                palette,
                cx,
            ))
            .child(note(text(Key::DelayReplaysHelp, language), palette))
            .child(self.delay_switch(Switch::BroadcastOnly, effects, language, palette, cx))
    }

    /// A choice of a speed among `offered`, the first one being none.
    #[allow(clippy::too_many_arguments)] // one choice, each part named
    fn delay_speeds(
        &mut self,
        id: &'static str,
        title: Key,
        help: Key,
        (offered, speed_now, none): (&'static [Option<u16>], Option<u16>, Key),
        set: fn(&mut DelayEffectsPreferences, Option<u16>),
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = offered
            .iter()
            .map(|speed| match speed {
                None => text(none, language).into(),
                Some(speed) => speed_text(*speed, language).into(),
            })
            .collect();
        let selected = speed_now.map_or(0, |speed_now| {
            offered
                .iter()
                .position(|speed| *speed == Some(speed_now))
                .unwrap_or_else(|| {
                    // A file may hold a speed between two offered ones.
                    offered
                        .iter()
                        .enumerate()
                        .skip(1)
                        .min_by_key(|(_, speed)| speed.unwrap_or_default().abs_diff(speed_now))
                        .map_or(0, |(at, _)| at)
                })
        });
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                if let Some(speed) = offered.get(index).copied() {
                    view.edit_delay_effects(move |effects| set(effects, speed), cx);
                }
            });
        });
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(self.delay_choice(id, title, &labels, selected, &on_select, palette, cx))
            .child(note(text(help, language), palette))
    }

    /// A titled choice.
    #[allow(clippy::too_many_arguments)] // one choice, each part named
    fn delay_choice(
        &mut self,
        id: &'static str,
        title: Key,
        labels: &[SharedString],
        selected: usize,
        on_select: &OnChange<usize>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let focus = self.focus.get(id, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(title, locale::language(cx));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(spacing::M))
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(
                segmented(id, labels, selected, &focus, ringed, palette, on_select)
                    .aria_label(title),
            )
    }

    fn delay_switch(
        &mut self,
        switch: Switch,
        effects: &DelayEffectsPreferences,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let on = switch.is_on(effects);
        let title = text(switch.title(), language);
        let focus = self.focus.get(switch.id(), 0, cx);
        let control = self
            .focusable(
                toggle(switch.id(), on, palette)
                    .role(Role::Switch)
                    .aria_label(title)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.edit_delay_effects(move |effects| switch.set(effects, !on), cx);
            }));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(note(text(switch.help(), language), palette)),
            )
            .child(control)
    }

    /// The filler at `index` of the choice: a file is asked for, a scene is
    /// the first until another is pressed.
    fn choose_delay_filler(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.delay.effects.picking = index == 1;
        match index {
            0 => self.edit_delay_effects(|effects| effects.filler = DelayFiller::Replay, cx),
            1 => {
                cx.notify();
                Self::pick_delay_filler(cx);
            }
            _ => {
                let (collection, scenes) = scenes(cx);
                if let Some((scene, _)) = scenes.first() {
                    let filler = DelayFiller::Scene {
                        scene: *scene,
                        collection,
                    };
                    self.edit_delay_effects(move |effects| effects.filler = filler, cx);
                }
            }
        }
    }

    /// Pick a picture or a video in the system's dialog and keep it.
    fn pick_delay_filler(cx: &mut Context<'_, Self>) {
        let prompt = text(Key::DelayFillerPrompt, locale::language(cx));
        let picked = pick_path(OpenRequest::file(prompt), cx);
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |view, cx| {
                view.delay.effects.picking = false;
                if let Picked::Chosen(path) = picked {
                    view.keep_delay_filler(path, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn keep_delay_filler(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        self.edit_delay_effects(move |effects| effects.filler = DelayFiller::Media(path), cx);
    }

    fn read_delay_effects(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.delay.effects.busy = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { preferences.delay_effects() })
                .await;
            this.update(cx, |view, cx| {
                view.delay.effects.busy = false;
                match read {
                    Ok(effects) => {
                        view.delay.effects.shown = Some(effects.unwrap_or_default());
                    }
                    Err(error) => {
                        view.delay.effects.problem = Some(fill(
                            Key::DelayPolicyNotRead,
                            locale::language(cx),
                            &[("reason", error.to_string().as_str())],
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Save the effects saved now changed by `edit`, on the background
    /// executor; one save at a time.
    fn edit_delay_effects(
        &mut self,
        edit: impl FnOnce(&mut DelayEffectsPreferences) + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(preferences), Some(held)) = (preferences(cx), self.delay.effects.shown.clone())
        else {
            return;
        };
        if self.delay.effects.busy {
            return;
        }
        self.delay.effects.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Settings that cannot be read are saved over with the
                    // ones shown.
                    let mut next = preferences
                        .delay_effects()
                        .map_or(held, Option::unwrap_or_default);
                    edit(&mut next);
                    preferences.save_delay_effects(&next).map(|()| next)
                })
                .await;
            this.update(cx, |view, cx| {
                view.delay.effects.busy = false;
                match result {
                    Ok(next) => {
                        view.delay.effects.problem = None;
                        view.delay.effects.shown = Some(next);
                    }
                    Err(error) => {
                        view.delay.effects.problem = Some(fill(
                            Key::DelayPolicyNotSaved,
                            locale::language(cx),
                            &[("reason", error.to_string().as_str())],
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
