//! The effects of plugins on the graphics card, in the source inspector
//! (ADR-0467): what each lets the user set on this item, its presets, its
//! actions, and why it is not drawn when it is not.
//!
//! Every value belongs to the filter of the item, so two items with the same
//! effect each have theirs. What a drag, a held key or typing changes is one
//! step of the scene's history.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, ClickEvent, Context, Div, Entity, Role, SharedString,
    Subscription, Task, WeakEntity, Window,
};
use openrecord_application::ports::plugin_pictures::PictureProblem;
use openrecord_application::ports::plugin_sounds::{PluginSoundSource, PluginSoundState};
use openrecord_application::services::card_effects::{EffectStanding, ItemEffect};
use openrecord_application::services::plugin_actions::ActionId;
use openrecord_application::services::scene::GestureId;
use openrecord_domain::plugin::effect::{
    color_of, EffectControl, EffectDescription, EffectPreset, EffectSetting,
};
use openrecord_domain::plugin::settings::SettingValues;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{PluginFilter, SourceFilter};

use super::draw::{caption, keep_press, text_button};
use super::model::{file_name, Shown};
use super::plugin_filters::FilterPlugin;
use super::{SourceInspector, Stop};
use crate::components::{
    select, NumberRange, OnChange, SettingChoice, SettingControl, SettingControls, SettingEvent,
    SettingRow,
};
use crate::locale::{current, say, say_with, Key};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// What the card of an effect shows, besides its name and its switch.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct EffectRow {
    plugin: PluginId,
    pub(super) settings: Vec<SettingRow>,
    presets: Vec<SharedString>,
    /// The preset whose values it has, if it has those of one.
    pub(super) preset: Option<usize>,
    /// The name and the label of each action.
    actions: Vec<(ActionId, SharedString)>,
    /// Whether something is set, to put back.
    set: bool,
    /// Whether what keeps it from being drawn can be tried again.
    pub(super) again: bool,
}

/// The controls of the effect of one card.
#[derive(Debug)]
struct Card {
    plugin: PluginId,
    controls: Entity<SettingControls>,
    _events: Subscription,
}

/// The effects of the inspected item.
#[derive(Debug, Default)]
pub(super) struct EffectCards {
    /// By the place of the filter in the chain.
    cards: HashMap<usize, Card>,
    /// What is dragged, held or typed.
    gesture: Option<(usize, SharedString, GestureId)>,
    /// What is wrong with the pictures chosen, by path.
    pub(super) problems: BTreeMap<String, PictureProblem>,
}

/// The effects among the plugins that filter, for their names and the
/// buttons that add them.
pub(super) fn offered(cx: &gpui::App) -> Vec<FilterPlugin> {
    let effects = cx.global::<UiServices>().card_effects.offered();
    let known = |effect: openrecord_application::services::card_effects::OfferedEffect| {
        let state = if effect.description.is_some() {
            PluginSoundState::Running
        } else {
            PluginSoundState::Off
        };
        FilterPlugin {
            plugin: PluginSoundSource {
                plugin: effect.plugin,
                name: effect.name,
                state,
                late: 0,
            },
            standing: None,
            effect: true,
        }
    };
    effects.into_iter().map(known).collect()
}

/// What the card says of an effect that stands so, `None` for one whose
/// plugin is not installed, and whose source is `hidden` meanwhile.
fn words(standing: Option<&EffectStanding>, hidden: bool) -> SharedString {
    if !hidden {
        return shown_words(standing);
    }
    let why = match standing {
        None => Key::EffectWhyMissing,
        Some(EffectStanding::Failed(why)) => {
            return format!("{} {why}", say(Key::RefusedItemHidden)).into();
        }
        Some(EffectStanding::Off) => Key::EffectWhyOff,
        Some(EffectStanding::Preparing) => Key::EffectWhyPreparing,
        Some(EffectStanding::NoFile) => Key::EffectWhyNoFile,
        Some(EffectStanding::FileUnreadable) => Key::EffectWhyFile,
        Some(EffectStanding::TooSlow) => Key::EffectWhySlow,
        Some(EffectStanding::NotHere) => Key::EffectWhyNotHere,
        Some(EffectStanding::Ready | EffectStanding::NotDrawn) => Key::EffectWhyNotDrawn,
    };
    format!("{} {}", say(Key::RefusedItemHidden), say(why)).into()
}

/// The same for a source shown without the effect.
fn shown_words(standing: Option<&EffectStanding>) -> SharedString {
    let Some(standing) = standing else {
        return say(Key::InspectPluginMissing).into();
    };
    let key = match standing {
        EffectStanding::Ready => Key::EffectReady,
        EffectStanding::Preparing => Key::EffectPreparing,
        EffectStanding::Off => Key::InspectPluginOff,
        EffectStanding::Failed(why) => {
            return say_with(Key::EffectFailed, &[("error", why)]).into();
        }
        EffectStanding::NoFile => Key::EffectNoFile,
        EffectStanding::FileUnreadable => Key::EffectFileUnreadable,
        EffectStanding::TooSlow => Key::EffectTooSlow,
        EffectStanding::NotHere => Key::EffectNotHere,
        EffectStanding::NotDrawn => Key::EffectNotDrawn,
    };
    say(key).into()
}

const fn problem_words(problem: PictureProblem) -> Option<Key> {
    match problem {
        PictureProblem::NotFound => Some(Key::PluginPictureNotFound),
        PictureProblem::NotAPicture => Some(Key::PluginPictureNotOne),
        // A copy handed to a program has a limit; this one is not copied.
        _ => None,
    }
}

/// `setting` as a row, with the value it has in `values`.
fn row(
    setting: &EffectSetting,
    values: &SettingValues,
    problems: &BTreeMap<String, PictureProblem>,
) -> SettingRow {
    let language = current().code();
    let value = setting.value_in(values);
    let control = match &setting.control {
        EffectControl::Number {
            min,
            max,
            step,
            default,
        } => SettingControl::Number {
            range: NumberRange {
                min: f64::from(*min),
                max: f64::from(*max),
                step: f64::from(*step),
            },
            default: f64::from(*default),
            value: value.parse().unwrap_or(f64::from(*default)),
        },
        EffectControl::Color { default } => SettingControl::Color {
            value: color_of(&value).unwrap_or(*default),
        },
        EffectControl::Toggle { .. } => SettingControl::Toggle {
            on: value == "true",
        },
        EffectControl::Choice { options, .. } => SettingControl::Choice {
            options: options
                .iter()
                .map(|option| SettingChoice {
                    value: option.value.clone(),
                    label: option.label.in_language(language).to_owned().into(),
                })
                .collect(),
            value,
        },
        EffectControl::Picture | EffectControl::Shader => SettingControl::File {
            name: (!value.is_empty()).then(|| file_name(&value)),
            problem: problems
                .get(&value)
                .and_then(|problem| problem_words(*problem))
                .map(|key| say(key).into()),
        },
    };
    SettingRow {
        key: setting.key.clone().into(),
        label: setting.label.in_language(language).to_owned().into(),
        control,
    }
}

/// The values of `preset` over `values`: its own, the first one of what it
/// does not name, and the files the user chose.
fn with_preset(
    described: &EffectDescription,
    preset: &EffectPreset,
    values: &SettingValues,
) -> SettingValues {
    let files = described.settings.iter().filter(|setting| {
        matches!(
            setting.control,
            EffectControl::Picture | EffectControl::Shader
        )
    });
    let mut taken: SettingValues = files
        .filter_map(|setting| values.get_key_value(&setting.key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    taken.extend(preset.values.clone());
    taken
}

/// The plugin filter at `slot` of `chain`, and how many of the same plugin
/// come before it.
fn effect_at(chain: &[SourceFilter], slot: usize) -> Option<(&PluginFilter, usize)> {
    let SourceFilter::Plugin(made) = chain.get(slot)? else {
        return None;
    };
    let same = |filter: &&SourceFilter| matches!(filter, SourceFilter::Plugin(other) if other.plugin == made.plugin);
    Some((made, chain[..slot].iter().filter(same).count()))
}

impl SourceInspector {
    /// Show the item again as soon as an effect is ready, fails or goes.
    pub(super) fn watch_effects(cx: &mut Context<'_, Self>) -> Task<()> {
        let mut changes = cx.global::<UiServices>().card_effects.changes();
        cx.spawn(async move |this, cx| {
            while changes.changed().await {
                let shown = this.update(cx, |inspector, cx| {
                    if inspector.target.is_some() {
                        inspector.know_effects(cx);
                        inspector.sync(cx);
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        })
    }

    /// Bring the list of plugins that filter to the effects there are now.
    pub(super) fn know_effects(&mut self, cx: &mut Context<'_, Self>) {
        let Some(known) = &mut self.plugins else {
            return;
        };
        let before = known.clone();
        known.retain(|plugin| !plugin.effect);
        known.extend(offered(cx));
        if *known != before {
            cx.notify();
        }
    }

    /// Give the cards of `shown` that are effects what they show.
    pub(super) fn show_effects(&mut self, shown: &mut Shown, cx: &mut Context<'_, Self>) {
        let services = cx.global::<UiServices>();
        let (effects, actions) = (
            services.card_effects.clone(),
            Arc::clone(&services.plugin_actions),
        );
        let descriptions: HashMap<PluginId, Option<Arc<EffectDescription>>> = effects
            .offered()
            .into_iter()
            .map(|effect| (effect.plugin, effect.description))
            .collect();
        for slot in 0..shown.filters.len() {
            let Some((made, _)) = effect_at(&shown.chain, slot) else {
                self.effects.cards.remove(&slot);
                continue;
            };
            let described = descriptions.get(&made.plugin);
            let hides = effects.hides(made);
            if described.is_none() && !hides {
                self.effects.cards.remove(&slot);
                continue;
            }
            let described = described.and_then(Option::as_ref);
            let standing = self
                .effect_of(&shown.chain, slot)
                .and_then(|of| effects.standing(&of, &made.settings));
            let filter = &mut shown.filters[slot];
            // Switched off, it is not asked for: the source shows.
            let undrawn = standing != Some(EffectStanding::Ready);
            let hidden = hides && filter.enabled && undrawn;
            filter.plugin = Some(words(standing.as_ref(), hidden));
            let values = &made.settings;
            let language = current().code();
            let mut effect = EffectRow {
                plugin: made.plugin.clone(),
                settings: Vec::new(),
                presets: Vec::new(),
                preset: None,
                actions: Vec::new(),
                set: !values.is_empty(),
                again: hidden
                    || matches!(
                        standing,
                        Some(
                            EffectStanding::TooSlow
                                | EffectStanding::Failed(_)
                                | EffectStanding::NotDrawn
                        )
                    ),
            };
            if let Some(described) = described {
                let rows = described.shown(values).into_iter();
                effect.settings = rows
                    .map(|one| row(one, values, &self.effects.problems))
                    .collect();
                let presets = described.presets.iter();
                effect.presets = presets
                    .map(|preset| preset.label.in_language(language).to_owned().into())
                    .collect();
                effect.preset = described.presets.iter().position(|preset| {
                    let taken = with_preset(described, preset, values);
                    described.params(&taken) == described.params(values)
                });
                effect.actions = actions
                    .of(&made.plugin)
                    .into_iter()
                    .map(|action| {
                        let label = action.label.in_language(language).to_owned();
                        (action.id, label.into())
                    })
                    .collect();
            }
            self.give_rows(slot, &effect, cx);
            filter.effect = Some(effect);
        }
        let count = shown.filters.len();
        self.effects.cards.retain(|slot, _| *slot < count);
    }

    /// A new filter of `plugin`, as the plugin says it is.
    pub(super) fn new_plugin_filter(plugin: PluginId, cx: &gpui::App) -> SourceFilter {
        let mut made = PluginFilter::new(plugin);
        made.hides = cx.global::<UiServices>().card_effects.hides(&made);
        SourceFilter::Plugin(made)
    }

    /// The controls of the card at `slot`, showing `effect`.
    fn give_rows(&mut self, slot: usize, effect: &EffectRow, cx: &mut Context<'_, Self>) {
        let same = |card: &&Card| card.plugin == effect.plugin;
        let known = self.effects.cards.get(&slot).filter(same);
        let controls = known.map(|card| card.controls.clone());
        let controls = controls.unwrap_or_else(|| {
            let controls = cx.new(|_| SettingControls::new());
            let events = cx.subscribe(&controls, move |inspector, _, event: &SettingEvent, cx| {
                inspector.on_effect_setting(slot, event.clone(), cx);
            });
            let card = Card {
                plugin: effect.plugin.clone(),
                controls: controls.clone(),
                _events: events,
            };
            self.effects.cards.insert(slot, card);
            controls
        });
        controls.update(cx, |controls, cx| {
            controls.set_rows(effect.settings.clone(), cx);
        });
    }

    /// Which effect of which item the filter at `slot` of `chain` is.
    fn effect_of(&self, chain: &[SourceFilter], slot: usize) -> Option<ItemEffect> {
        let (made, place) = effect_at(chain, slot)?;
        Some(ItemEffect {
            opened: self.opened,
            item: self.target?.1,
            plugin: made.plugin.clone(),
            place,
        })
    }

    pub(super) fn end_effect_gesture(&mut self) {
        if let Some((_, _, gesture)) = self.effects.gesture.take() {
            self.service.end_gesture(gesture);
        }
    }

    pub(super) fn on_effect_setting(
        &mut self,
        slot: usize,
        event: SettingEvent,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            SettingEvent::Set { key, value, held } => {
                let going = self.effects.gesture.as_ref();
                if !held || going.is_some_and(|(at, of, _)| *at != slot || *of != key) {
                    self.end_effect_gesture();
                }
                if held && self.effects.gesture.is_none() {
                    let gesture = self.service.begin_gesture();
                    self.effects.gesture = Some((slot, key.clone(), gesture));
                }
                let gesture = self
                    .effects
                    .gesture
                    .as_ref()
                    .map(|(_, _, gesture)| *gesture);
                self.set_effect_value(slot, &key, value, gesture, cx);
            }
            SettingEvent::Released => self.end_effect_gesture(),
            SettingEvent::ChooseFile { key } => self.choose_effect_file(slot, &key, cx),
        }
    }

    /// The description of the effect at `slot`, while its plugin is on.
    fn described(&self, slot: usize, cx: &Context<'_, Self>) -> Option<Arc<EffectDescription>> {
        let (made, _) = effect_at(&self.shown.as_ref()?.chain, slot)?;
        let offered = cx.global::<UiServices>().card_effects.offered();
        let found = offered.into_iter().find(|one| one.plugin == made.plugin)?;
        found.description
    }

    fn set_effect_value(
        &mut self,
        slot: usize,
        key: &str,
        value: String,
        gesture: Option<GestureId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(described) = self.described(slot, cx) else {
            return;
        };
        let known = |key: &str| described.settings.iter().any(|setting| setting.key == key);
        self.change_effect(
            slot,
            gesture,
            |filter| filter.set(key.to_owned(), value, known),
            cx,
        );
    }

    fn change_effect(
        &mut self,
        slot: usize,
        gesture: Option<GestureId>,
        change: impl FnOnce(&mut PluginFilter),
        cx: &mut Context<'_, Self>,
    ) {
        let effects = cx.global::<UiServices>().card_effects.clone();
        self.edit_filter(
            slot,
            gesture,
            |filter| match filter {
                SourceFilter::Plugin(made) => {
                    let mut made = made.clone();
                    change(&mut made);
                    // Kept for when the plugin is gone.
                    made.hides = effects.hides(&made);
                    Some(SourceFilter::Plugin(made))
                }
                _ => None,
            },
            cx,
        );
        // Also puts back what was refused.
        if let Some(mut shown) = self.shown.take() {
            self.show_effects(&mut shown, cx);
            self.shown = Some(shown);
        }
    }

    pub(super) fn take_preset(&mut self, slot: usize, preset: usize, cx: &mut Context<'_, Self>) {
        self.end_effect_gesture();
        let Some(described) = self.described(slot, cx) else {
            return;
        };
        let Some(preset) = described.presets.get(preset) else {
            return;
        };
        let take = |made: &mut PluginFilter| {
            made.settings = with_preset(&described, preset, &made.settings);
        };
        self.change_effect(slot, None, take, cx);
    }

    fn reset_effect(&mut self, slot: usize, cx: &mut Context<'_, Self>) {
        self.end_effect_gesture();
        self.change_effect(slot, None, |made| made.settings.clear(), cx);
    }

    fn try_effect_again(&self, slot: usize, cx: &Context<'_, Self>) {
        let chain = self.shown.as_ref().map(|shown| shown.chain.as_slice());
        if let Some(of) = chain.and_then(|chain| self.effect_of(chain, slot)) {
            cx.global::<UiServices>().card_effects.try_again(&of);
        }
    }

    /// Ask for the file of the setting `key` of the effect at `slot`.
    fn choose_effect_file(&self, slot: usize, key: &SharedString, cx: &mut Context<'_, Self>) {
        let described = self.described(slot, cx);
        let label = described.as_ref().and_then(|described| {
            let mut settings = described.settings.iter();
            let setting = settings.find(|setting| setting.key == **key)?;
            Some(setting.label.in_language(current().code()).to_owned())
        });
        let Some(label) = label else {
            return;
        };
        let plugin_at = move |inspector: &Self| {
            let chain = &inspector.shown.as_ref()?.chain;
            effect_at(chain, slot).map(|(made, _)| made.plugin.clone())
        };
        let asked = (self.target, self.opened, plugin_at(self));
        let key = key.clone();
        let prompt = say_with(Key::SettingFilePrompt, &[("label", &label)]);
        let picked = pick_path(OpenRequest::file(prompt), cx);
        cx.spawn(async move |this, cx| {
            let picked = picked.await;
            this.update(cx, |inspector, cx| {
                let notice = match picked {
                    Picked::Cancelled => return,
                    Picked::Failed => Key::SlideshowNoDialog,
                    Picked::Chosen(path) => {
                        if let Some(file) = path.to_str() {
                            // The one it was asked for, still.
                            let now = (inspector.target, inspector.opened, plugin_at(inspector));
                            if now == asked {
                                inspector.set_effect_value(slot, &key, file.to_owned(), None, cx);
                            }
                            return;
                        }
                        Key::SlideshowBadPath
                    }
                };
                inspector.notice = Some(notice.into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The pictures the effects of the item read, to look at.
    pub(super) fn effect_pictures(&self, cx: &gpui::App) -> Vec<String> {
        let Some(shown) = &self.shown else {
            return Vec::new();
        };
        let offered = cx.global::<UiServices>().card_effects.offered();
        let pictures = shown.chain.iter().filter_map(|filter| {
            let SourceFilter::Plugin(made) = filter else {
                return None;
            };
            let effect = offered.iter().find(|one| one.plugin == made.plugin)?;
            let key = &effect.description.as_ref()?.picture()?.key;
            made.settings.get(key).filter(|file| !file.is_empty())
        });
        pictures.cloned().collect()
    }

    /// What the card at `slot` shows of its effect.
    pub(super) fn effect_section(
        &mut self,
        slot: usize,
        effect: &EffectRow,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut section = div()
            .debug_selector(move || format!("inspector-effect-{slot}"))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(spacing::XS));
        if effect.again {
            let label = say(Key::EffectTryAgain).into();
            let press = move |inspector: &mut Self, cx: &mut Context<'_, Self>| {
                inspector.try_effect_again(slot, cx);
            };
            let stop = Stop::EffectAgain(slot);
            section =
                section.child(self.effect_button(stop, label, press, order, palette, window, cx));
        }
        if !effect.presets.is_empty() {
            section = section.child(self.preset_row(slot, effect, order, palette, window, cx));
        }
        if let Some(card) = self.effects.cards.get(&slot) {
            let controls = card.controls.clone();
            let focuses = controls.update(cx, SettingControls::focus_order);
            for (number, focus) in focuses.into_iter().enumerate() {
                let stop = Stop::EffectSetting(slot, number);
                if focus.is_focused(window) && self.focused != Some(stop) {
                    if let Some(at) = controls.read(cx).bounds_of(&focus, cx) {
                        self.bring_into_view(at);
                    }
                }
                self.stops.insert(stop, focus);
                order.push(stop);
            }
            if !effect.settings.is_empty() {
                section = section.child(controls);
            }
        }
        let mut buttons = div().flex().flex_none().flex_wrap().gap(px(2.0));
        for (number, (id, label)) in effect.actions.iter().enumerate() {
            let id = id.clone();
            let press = move |_: &mut Self, cx: &mut Context<'_, Self>| {
                cx.global::<UiServices>().plugin_actions.press(&id);
            };
            let stop = Stop::EffectAction(slot, number);
            let label = label.clone();
            buttons =
                buttons.child(self.effect_button(stop, label, press, order, palette, window, cx));
        }
        if effect.set {
            let label = say(Key::EffectReset).into();
            let press = move |inspector: &mut Self, cx: &mut Context<'_, Self>| {
                inspector.reset_effect(slot, cx);
            };
            let stop = Stop::EffectReset(slot);
            buttons =
                buttons.child(self.effect_button(stop, label, press, order, palette, window, cx));
        }
        section.child(buttons)
    }

    #[allow(clippy::too_many_arguments)]
    fn effect_button(
        &mut self,
        stop: Stop,
        label: SharedString,
        press: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let name = match stop {
            Stop::EffectAgain(slot) => format!("inspector-effect-again-{slot}"),
            Stop::EffectAction(slot, number) => format!("inspector-effect-action-{slot}-{number}"),
            _ => format!("inspector-effect-reset-{}", stop.slot().unwrap_or_default()),
        };
        let selector = name.clone();
        let element = text_button(SharedString::from(name), false, false, palette)
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .on_click(cx.listener(move |inspector, _: &ClickEvent, _, cx| press(inspector, cx)))
            .child(label);
        self.reach(keep_press(element), stop, order, palette, window, cx)
            .into_any_element()
    }

    /// The menu of the presets, on the one whose values the effect has.
    fn preset_row(
        &mut self,
        slot: usize,
        effect: &EffectRow,
        order: &mut Vec<Stop>,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let stop = Stop::EffectPreset(slot);
        let focus = self.stop(stop, cx);
        order.push(stop);
        let mut options = effect.presets.clone();
        // Its own values, which are those of no preset.
        let own = effect.preset.is_none();
        if own {
            options.insert(0, say(Key::EffectOwnValues).into());
        }
        let selected = effect.preset.unwrap_or(0);
        let this: WeakEntity<Self> = cx.weak_entity();
        let taken: OnChange<usize> = Rc::new(move |chosen, _, cx| {
            let Some(preset) = chosen.checked_sub(usize::from(own)) else {
                return;
            };
            this.update(cx, |inspector, cx| inspector.take_preset(slot, preset, cx))
                .ok();
        });
        let ringed = self.keyboard && focus.is_focused(window);
        let id = format!("inspector-effect-preset-{slot}");
        let menu = select(id, &options, selected, &focus, ringed, palette, &taken)
            .aria_label(say(Key::EffectPreset))
            .filling();
        div()
            .debug_selector(move || format!("inspector-effect-presets-{slot}"))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .child(caption(say(Key::EffectPreset), palette.text_muted))
            .child(div().flex_1().min_w(px(0.0)).child(menu))
    }
}

/// What is wrong with `files`. Looks at them: not on the interface's thread.
pub(super) fn problems_of(
    files: Vec<String>,
    pictures: Option<&dyn openrecord_application::ports::plugin_pictures::PluginPictures>,
) -> BTreeMap<String, PictureProblem> {
    let Some(pictures) = pictures else {
        return BTreeMap::new();
    };
    let look = |file: String| {
        let problem = pictures.picture_problem(Path::new(&file))?;
        Some((file, problem))
    };
    files.into_iter().filter_map(look).collect()
}
