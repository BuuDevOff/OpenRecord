//! The Instant Delay page of Settings (`TASK.md` 17.10b, 17.10c, 17.10e;
//! ADR-0225): the target delay entered in seconds and in `MM:SS`, kept
//! in sync, with a slider by the second and steps of one second; the
//! unit delays are shown in; the user's presets; and whether a large
//! drop in protection asks first; and the folder of the ring file, with
//! the free space on its drive (17.3e, ADR-0242); and the delay of each
//! channel with Competitive Protection (17.8, ADR-0282); and how the
//! delayed content is kept, within what limits, and the sources kept live
//! past the delay (17.9b, ADR-0243, ADR-0302).
//!
//! The settings come from the preferences port and are saved through it,
//! on the background executor. The delay is a draft until Save: typing,
//! the slider, the steps and a preset change the draft only, so a drag
//! writes nothing to the disk. A field that does not read as a delay
//! keeps its text and says why with the domain's message (17.1b), and
//! the other field and the slider show the last delay the fields agreed
//! on. Saving a delay that is a large drop from the saved one
//! (`is_large_drop`) asks first, inline, the safe choice first and
//! focused; Escape keeps the saved delay. The unit, the presets and the
//! switch are saved as soon as they change.
//!
//! One line says when the delays apply: from the next Go Live, the quick
//! control changing a stream that runs (ADR-0300), or not in a build
//! whose services hold no Instant Delay. Everything is reachable from the
//! keyboard and named for screen readers, in the interface's language
//! (ADR-0118).

mod destinations;
mod draft;
mod effects;
mod folder;
mod kept_live;
mod moved;
mod preset_keys;
mod presets;
mod slider;
mod storage;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, Entity, Focusable, FontWeight, Global,
    KeyDownEvent, Role, SharedString, Stateful, Subscription, Toggled,
};
use openrecord_application::ports::preferences::{
    is_large_drop, DelayPreferences, PreferencesStore, PresetError,
};
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use self::draft::{error_key, shown, DelayDraft, EntryField};
use super::page::{column, error_note, note, page_header, page_note};
use super::{SettingsCategory, SettingsView};
use crate::components::{
    button, field, glass_panel, section_header, segmented, toggle, ButtonKind, FieldMessage,
    FieldState, OnChange, TextInput, TextInputEvent, SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::production::hotkeys::set_preset_shortcuts;

/// Room in a delay field: more than any delay, so that a long paste is
/// reported rather than cut to a number that passes.
const FIELD_BYTES: usize = 16;

/// The focus handle of the unit choice.
const UNIT: &str = "delay-unit";
/// The step that takes a second away.
const LESS: &str = "delay-less";
/// The step that adds a second.
const MORE: &str = "delay-more";
/// The slider.
const SLIDER: &str = "delay-slider";
/// Save.
const SAVE: &str = "delay-save";
/// Revert.
const REVERT: &str = "delay-revert";
/// Keep the saved delay, in the confirmation.
const KEEP: &str = "delay-drop-keep";
/// Lower it, in the confirmation.
const LOWER: &str = "delay-drop-lower";
/// The switch that asks before a large drop.
const ASK: &str = "delay-ask";

/// The line under the delay: what the last save did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DelayNotice {
    /// The settings were saved.
    Saved,
    /// They were not, for a reason the port gave.
    NotSaved(String),
}

impl DelayNotice {
    /// What the line says in `language`.
    pub(super) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::DelaySaved, language).to_owned(),
            Self::NotSaved(reason) => {
                fill(Key::DelayNotSaved, language, &[("reason", reason.as_str())])
            }
        }
    }
}

/// What a save changes, for what follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// The target delay, the unit or the switch.
    Setting,
    /// A preset was added: its name field empties.
    PresetAdded,
    /// A preset was renamed: its field closes.
    PresetRenamed,
    /// A preset was deleted.
    PresetDeleted,
    /// The preset at this place got a shortcut, or lost the one it had.
    PresetKeys(usize),
}

/// Why an edit of the saved settings was not made.
#[derive(Debug)]
enum Unmade {
    /// The target, put over the one saved now, is a large drop the user
    /// wants to be asked about.
    LargeDrop(DelayPreferences, StreamDelay),
    /// The preset does not fit the ones saved now.
    Preset(PresetError),
    /// The store refused, for this reason.
    NotSaved(String),
}

/// Counts the saves of this page, for the quick control of the
/// Production tab, which reads the settings again at each.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct DelaySettingsSaved(u64);

impl Global for DelaySettingsSaved {}

/// Tell the quick control that this page saved something it shows.
fn note_saved(cx: &mut App) {
    let saves = cx.default_global::<DelaySettingsSaved>().0;
    cx.set_global(DelaySettingsSaved(saves.wrapping_add(1)));
}

/// The fields of the page and their subscriptions, which live and die
/// with them.
#[derive(Debug)]
struct DelayFields {
    seconds: Entity<TextInput>,
    minutes: Entity<TextInput>,
    /// The name of a new preset.
    name: Entity<TextInput>,
    /// The language their accessible names are in.
    language: Language,
    _events: [Subscription; 3],
}

impl DelayFields {
    /// The input of `field`.
    fn input(&self, field: EntryField) -> &Entity<TextInput> {
        match field {
            EntryField::Seconds => &self.seconds,
            EntryField::MinutesSeconds => &self.minutes,
        }
    }
}

/// A preset being renamed.
#[derive(Debug)]
struct Rename {
    index: usize,
    input: Entity<TextInput>,
    problem: Option<PresetError>,
    _event: Subscription,
}

/// The page's state.
#[derive(Debug, Default)]
pub(super) struct DelayPage {
    /// The settings as last read or saved; `None` until the first answer.
    saved: Option<DelayPreferences>,
    /// The page was left since `saved` was read: the quick control may
    /// have saved another delay, so the page reads again when shown.
    stale: bool,
    /// A read is in flight.
    reading: bool,
    /// A save is in flight.
    saving: bool,
    /// The delay being edited.
    draft: DelayDraft,
    /// The fields, made once the settings are read.
    fields: Option<DelayFields>,
    /// A lower delay waiting for the user to confirm the drop.
    confirming: Option<StreamDelay>,
    /// The preset being renamed.
    renaming: Option<Rename>,
    /// Why the last preset could not be added.
    add_problem: Option<PresetError>,
    /// The preset whose new shortcut is being recorded, and why the last
    /// keys were refused.
    keys: Option<preset_keys::Recording>,
    /// The line under the delay.
    notice: Option<DelayNotice>,
    /// The ring file's folder (ADR-0242).
    folder: folder::FolderRow,
    /// The delay of each channel and Competitive Protection (ADR-0282).
    plan: destinations::PlanRow,
    /// How the delayed content is kept (ADR-0302).
    policy: storage::PolicyRow,
    /// What plays beside the delayed content (ADR-0301).
    effects: effects::EffectsRow,
    /// The sources kept live past the delay (ADR-0243).
    live: kept_live::LiveRow,
}

impl DelayPage {
    /// Whether the settings are to be read: never yet, or not since the
    /// page was left.
    fn needs_read(&self) -> bool {
        (self.saved.is_none() || self.stale) && !self.reading && !self.saving
    }

    /// Whether the user changed the delay without saving it.
    fn is_edited(&self) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|saved| self.draft != DelayDraft::new(saved.target))
    }

    /// The page is left: a question it asked and a rename it opened are
    /// dropped, and the settings are read again when it comes back. A
    /// delay being edited stays.
    pub(super) fn leave(&mut self) {
        self.stale = true;
        self.confirming = None;
        self.renaming = None;
        self.keys = None;
        self.plan.leave();
        self.policy.leave();
        self.live.leave();
    }
}

#[cfg(test)]
impl DelayPage {
    /// The settings as last read or saved.
    fn saved(&self) -> Option<&DelayPreferences> {
        self.saved.as_ref()
    }

    /// The delay being edited.
    fn draft(&self) -> DelayDraft {
        self.draft
    }

    /// The lower delay waiting for confirmation.
    fn confirming(&self) -> Option<StreamDelay> {
        self.confirming
    }

    /// The text of the seconds and the `MM:SS` fields.
    fn texts(&self, cx: &App) -> Option<[String; 2]> {
        let fields = self.fields.as_ref()?;
        Some(EntryField::ALL.map(|field| fields.input(field).read(cx).text().to_owned()))
    }

    /// The seconds field, the `MM:SS` field and the preset name field.
    fn inputs(&self) -> Option<[Entity<TextInput>; 3]> {
        let fields = self.fields.as_ref()?;
        Some([
            fields.seconds.clone(),
            fields.minutes.clone(),
            fields.name.clone(),
        ])
    }

    /// The rename field, while one is open.
    fn rename_input(&self) -> Option<Entity<TextInput>> {
        self.renaming.as_ref().map(|rename| rename.input.clone())
    }

    /// The line under the delay.
    fn notice(&self) -> Option<&DelayNotice> {
        self.notice.as_ref()
    }

    /// Why the last preset was not added.
    fn add_problem(&self) -> Option<PresetError> {
        self.add_problem
    }
}

/// The preferences port, if the services are wired.
fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

/// The page's line: when the saved delay applies while the app runs an
/// Instant Delay (ADR-0258), else that this build does not delay yet.
fn note_key(cx: &App) -> Key {
    let runs = cx
        .try_global::<UiServices>()
        .is_some_and(|services| services.instant_delay.is_some());
    if runs {
        Key::DelayAppliesAtGoLive
    } else {
        Key::DelayNotRunning
    }
}

impl SettingsView {
    /// Read the saved settings on the background executor. Settings that
    /// cannot be read show the defaults.
    fn read_delay(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.delay.reading = true;
        self.delay.stale = false;
        cx.spawn(async move |this, cx| {
            let settings = cx
                .background_executor()
                .spawn(async move { preferences.delay_preferences() })
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            this.update(cx, |view, cx| {
                view.delay.reading = false;
                if view.delay.saving {
                    // A save started meanwhile: what it saves is newer.
                    return;
                }
                let edited = view.delay.is_edited();
                let target = settings.target;
                view.delay.saved = Some(settings);
                if view.delay.fields.is_none() {
                    view.delay.draft = DelayDraft::new(target);
                    view.make_delay_fields(cx);
                } else if !edited && view.delay.draft.value() != target {
                    view.set_delay_draft(target, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// New fields holding the draft, and an empty preset name.
    fn make_delay_fields(&mut self, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let value = self.delay.draft.value();
        let entry = |field: EntryField, cx: &mut Context<'_, Self>| {
            cx.new(|cx| {
                TextInput::plain("", text(field.label(), language), FIELD_BYTES, cx)
                    .with_text(&field.unit().format(value))
            })
        };
        let seconds = entry(EntryField::Seconds, cx);
        let minutes = entry(EntryField::MinutesSeconds, cx);
        let name = cx.new(|cx| {
            TextInput::plain(
                "",
                text(Key::DelayPresetNameLabel, language),
                presets::NAME_BYTES,
                cx,
            )
        });
        let subscribe =
            |input: &Entity<TextInput>, field: EntryField, cx: &mut Context<'_, Self>| {
                cx.subscribe(
                    input,
                    move |view, _, event: &TextInputEvent, cx| match event {
                        TextInputEvent::Changed => view.delay_typed(field, cx),
                        TextInputEvent::Submitted => view.save_delay_target(cx),
                        TextInputEvent::Cancelled => {}
                    },
                )
            };
        let events = [
            subscribe(&seconds, EntryField::Seconds, cx),
            subscribe(&minutes, EntryField::MinutesSeconds, cx),
            cx.subscribe(&name, |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => {
                    view.delay.add_problem = None;
                    cx.notify();
                }
                TextInputEvent::Submitted => view.add_delay_preset(cx),
                TextInputEvent::Cancelled => {}
            }),
        ];
        self.delay.fields = Some(DelayFields {
            seconds,
            minutes,
            name,
            language,
            _events: events,
        });
    }

    /// The text of `field` changed: the draft follows it when it reads as
    /// a delay, and the other field with it.
    fn delay_typed(&mut self, field: EntryField, cx: &mut Context<'_, Self>) {
        let Some(fields) = self.delay.fields.as_ref() else {
            return;
        };
        let typed = fields.input(field).read(cx).text().to_owned();
        let (input, other) = (
            fields.input(field).clone(),
            fields.input(field.other()).clone(),
        );
        let state = if self.delay.draft.typed(field, &typed).is_some() {
            FieldState::Normal
        } else {
            FieldState::Invalid
        };
        // The other field shows the last delay the fields agreed on, even
        // when it was left holding text that is not one: one field at a
        // time says what is wrong.
        let other_text = field.other().unit().format(self.delay.draft.value());
        other.update(cx, |other, cx| {
            other.set_text(&other_text, cx);
            other.set_state(FieldState::Normal, cx);
        });
        input.update(cx, |input, cx| input.set_state(state, cx));
        self.delay.confirming = None;
        self.delay.notice = None;
        cx.notify();
    }

    /// Set the draft to `value` from a slider, a step or a preset: both
    /// fields take it.
    fn set_delay_draft(&mut self, value: StreamDelay, cx: &mut Context<'_, Self>) {
        self.delay.draft.set(value);
        if let Some(fields) = self.delay.fields.as_ref() {
            for field in EntryField::ALL {
                fields.input(field).update(cx, |input, cx| {
                    input.set_text(&field.unit().format(value), cx);
                    input.set_state(FieldState::Normal, cx);
                });
            }
        }
        self.delay.confirming = None;
        self.delay.notice = None;
        cx.notify();
    }

    /// Save the draft as the target delay, or ask first when it is a
    /// large drop from the saved one and the user wants to be asked.
    fn save_delay_target(&mut self, cx: &mut Context<'_, Self>) {
        let Some(saved) = self.delay.saved.clone() else {
            return;
        };
        let target = self.delay.draft.value();
        if self.delay.saving || !self.delay.draft.is_valid() || target == saved.target {
            return;
        }
        if saved.confirm_large_drop && is_large_drop(saved.target, target) {
            self.ask_delay_drop(target, cx);
            return;
        }
        self.persist_delay(
            move |saved| {
                // The delay saved now may be higher than the one shown.
                if saved.confirm_large_drop && is_large_drop(saved.target, target) {
                    return Err(Unmade::LargeDrop(saved.clone(), target));
                }
                saved.target = target;
                Ok(())
            },
            Change::Setting,
            cx,
        );
    }

    /// Ask before `target`, a large drop from the saved delay.
    fn ask_delay_drop(&mut self, target: StreamDelay, cx: &mut Context<'_, Self>) {
        self.delay.confirming = Some(target);
        self.pending_focus = Some(self.focus.get(KEEP, 0, cx));
        cx.notify();
    }

    /// The user confirmed the drop: save it.
    fn confirm_delay_drop(&mut self, cx: &mut Context<'_, Self>) {
        let Some(target) = self.delay.confirming.take() else {
            return;
        };
        self.focus_delay_field(cx);
        self.set_delay_setting(move |saved| saved.target = target, cx);
    }

    /// The user kept the saved delay: the draft goes back to it.
    fn keep_delay(&mut self, cx: &mut Context<'_, Self>) {
        let Some(saved) = self.delay.saved.as_ref().map(|saved| saved.target) else {
            return;
        };
        self.set_delay_draft(saved, cx);
        self.focus_delay_field(cx);
    }

    /// Move the keyboard to the seconds field once the frame is drawn.
    fn focus_delay_field(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(fields) = self.delay.fields.as_ref() {
            self.pending_focus = Some(fields.seconds.read(cx).focus_handle(cx));
        }
    }

    /// Save one setting, changed by `edit`.
    fn set_delay_setting(
        &mut self,
        edit: impl FnOnce(&mut DelayPreferences) + Send + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        self.persist_delay(
            move |saved| {
                edit(saved);
                Ok(())
            },
            Change::Setting,
            cx,
        );
    }

    /// Make `edit` to the settings saved now, on the background executor:
    /// the quick control of the Production tab saves its delay in the
    /// same record, so the copy this page shows is never written back
    /// whole. `change` says what follows a success.
    fn persist_delay(
        &mut self,
        edit: impl FnOnce(&mut DelayPreferences) -> Result<(), Unmade> + Send + 'static,
        change: Change,
        cx: &mut Context<'_, Self>,
    ) {
        if self.delay.saving {
            return;
        }
        let (Some(preferences), Some(shown)) = (preferences(cx), self.delay.saved.clone()) else {
            return;
        };
        self.delay.saving = true;
        self.delay.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Settings that cannot be read are saved over with the
                    // ones shown.
                    let mut next = match preferences.delay_preferences() {
                        Ok(saved) => saved.unwrap_or_default(),
                        Err(_) => shown,
                    };
                    edit(&mut next)?;
                    preferences
                        .save_delay_preferences(&next)
                        .map_err(|error| Unmade::NotSaved(error.to_string()))?;
                    Ok(next)
                })
                .await;
            this.update(cx, |view, cx| {
                view.delay.saving = false;
                match result {
                    Ok(next) => {
                        let edited = view.delay.is_edited();
                        let target = next.target;
                        view.delay.saved = Some(next);
                        if !edited && view.delay.draft.value() != target {
                            view.set_delay_draft(target, cx);
                        }
                        view.delay.notice = Some(DelayNotice::Saved);
                        view.after_delay_save(change, cx);
                        if let Some(saved) = &view.delay.saved {
                            set_preset_shortcuts(cx, &saved.presets);
                        }
                        note_saved(cx);
                    }
                    Err(Unmade::LargeDrop(saved, target)) => {
                        view.delay.saved = Some(saved);
                        view.ask_delay_drop(target, cx);
                    }
                    Err(Unmade::Preset(problem)) => {
                        // The presets shown are not the ones saved.
                        view.delay.stale = true;
                        let reason = text(draft::preset_error_key(problem), locale::language(cx));
                        view.delay.notice = Some(DelayNotice::NotSaved(reason.to_owned()));
                    }
                    Err(Unmade::NotSaved(reason)) => {
                        view.delay.notice = Some(DelayNotice::NotSaved(reason));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Instant Delay page.
    pub(super) fn render_instant_delay(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        if self.delay.needs_read() {
            self.read_delay(cx);
        }
        let language = locale::language(cx);
        self.rename_delay_fields(language, cx);
        let category = SettingsCategory::InstantDelay;
        column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            .child(page_note(text(note_key(cx), language), palette))
            .child(self.delay_section(palette, cx))
            .child(self.delay_plan_section(palette, cx))
            .child(self.delay_presets_section(palette, cx))
            .child(self.delay_drop_section(palette, cx))
            .child(self.delay_storage_section(palette, cx))
            .child(self.delay_effects_section(palette, cx))
            .children(self.delay_live_section(palette, cx))
            .children(self.delay_failure_section(palette, cx))
            .child(self.delay_folder_section(palette, cx))
            .into_any_element()
    }

    /// The language changed since the fields were made: rename them.
    fn rename_delay_fields(&mut self, language: Language, cx: &mut Context<'_, Self>) {
        let Some(fields) = self.delay.fields.as_mut() else {
            return;
        };
        if fields.language == language {
            return;
        }
        fields.language = language;
        let named = [
            (fields.seconds.clone(), EntryField::Seconds.label()),
            (fields.minutes.clone(), EntryField::MinutesSeconds.label()),
            (fields.name.clone(), Key::DelayPresetNameLabel),
        ];
        for (input, label) in named {
            input.update(cx, |input, cx| {
                input.set_labels("", text(label, language), cx);
            });
        }
    }

    /// The delay: the unit, the two fields, the steps and the slider,
    /// the confirmation of a drop, Revert and Save.
    fn delay_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::DelaySection, language),
            None,
            palette,
        ));
        let (Some(saved), Some(fields)) = (self.delay.saved.clone(), self.delay.fields.as_ref())
        else {
            return panel.child(note(text(Key::DelayReading, language), palette));
        };
        let problem = self.delay.draft.problem();
        let mut entries = div().flex().flex_wrap().gap(px(spacing::L));
        for field_of in EntryField::ALL {
            let message = match problem {
                Some((wrong, error)) if wrong == field_of => {
                    FieldMessage::Error(text(error_key(error), language).into())
                }
                _ => FieldMessage::Help(text(field_of.help(), language).into()),
            };
            entries = entries.child(div().w(px(220.0)).child(field(
                text(field_of.label(), language),
                fields.input(field_of).clone(),
                message,
                palette,
            )));
        }
        let mut panel = panel
            .child(self.delay_unit_row(saved.unit, palette, cx))
            .child(entries)
            .child(self.delay_steps_row(saved.unit, palette, cx));
        if let Some(target) = self.delay.confirming {
            panel = panel.child(self.delay_drop_confirmation(
                saved.target,
                target,
                saved.unit,
                palette,
                cx,
            ));
        }
        let notice = self.delay.notice.as_ref().map(|notice| {
            let said = notice.text(language);
            match notice {
                DelayNotice::Saved => note(said, palette).into_any_element(),
                DelayNotice::NotSaved(_) => {
                    error_note("delay-problem", said, palette).into_any_element()
                }
            }
        });
        panel
            .child(self.delay_actions(&saved, palette, cx))
            .children(notice)
    }

    /// The unit delays are shown in, saved as soon as it is chosen.
    fn delay_unit_row(
        &mut self,
        unit: DelayUnit,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let labels: Vec<SharedString> = [Key::DelayUnitSeconds, Key::DelayUnitMinutes]
            .into_iter()
            .map(|key| text(key, language).into())
            .collect();
        let selected = DelayUnit::ALL
            .iter()
            .position(|known| *known == unit)
            .unwrap_or_default();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index, _, cx| {
            let Some(unit) = DelayUnit::ALL.get(index).copied() else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                let shown = view.delay.saved.as_ref().map(|saved| saved.unit);
                if shown.is_some_and(|shown| shown != unit) {
                    view.set_delay_setting(move |saved| saved.unit = unit, cx);
                }
            });
        });
        let focus = self.focus.get(UNIT, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::DelayUnitTitle, language);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(spacing::M))
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .child(
                segmented(UNIT, &labels, selected, &focus, ringed, palette, &on_select)
                    .aria_label(title),
            )
    }

    /// One second less, the slider, one second more, and the delay as
    /// the page shows it.
    fn delay_steps_row(
        &mut self,
        unit: DelayUnit,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let value = self.delay.draft.value();
        let readout: SharedString = shown(value, unit, language).into();
        let less = self.delay_step(LESS, "\u{2212}", Key::DelayLess, value, -1, palette, cx);
        let more = self.delay_step(MORE, "+", Key::DelayMore, value, 1, palette, cx);
        let this = cx.entity().downgrade();
        let on_change: OnChange<StreamDelay> = std::rc::Rc::new(move |next, _, cx| {
            let _ = this.update(cx, |view, cx| view.set_delay_draft(next, cx));
        });
        let focus = self.focus.get(SLIDER, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let slider = slider::delay_slider(
            SLIDER,
            value,
            readout.clone(),
            text(Key::DelaySliderName, language).into(),
            &focus,
            ringed,
            palette,
            &on_change,
        );
        div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(less)
            .child(div().flex_1().min_w_0().child(slider))
            .child(more)
            .child(
                div()
                    .flex_none()
                    .w(px(64.0))
                    .text_size(px(font_size::BODY))
                    .font_weight(FontWeight::MEDIUM)
                    .child(readout),
            )
    }

    /// A step button moving the draft by `by` seconds, named `name`; at
    /// the end of the range it is dimmed and takes no focus.
    #[allow(clippy::too_many_arguments)] // one button, each part named
    fn delay_step(
        &mut self,
        id: &'static str,
        glyph: &'static str,
        name: Key,
        value: StreamDelay,
        by: i64,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let next = value.stepped(by);
        let disabled = next == value;
        let element = button(id, glyph, ButtonKind::Secondary, disabled, palette)
            .aria_label(text(name, locale::language(cx)));
        if disabled {
            return element;
        }
        let focus = self.focus.get(id, 0, cx);
        self.focusable(element, &focus, radius::MD, palette)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.set_delay_draft(next, cx);
                // At the end of the range the step is dimmed and lets go
                // of the focus: the slider takes it.
                if next.stepped(by) == next {
                    view.pending_focus = Some(view.focus.get(SLIDER, 0, cx));
                }
            }))
    }

    /// Revert and Save.
    fn delay_actions(
        &mut self,
        saved: &DelayPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let draft = self.delay.draft;
        let idle = !self.delay.saving && self.delay.confirming.is_none();
        let edited = !draft.is_valid() || draft.value() != saved.target;
        let can_save = idle && draft.is_valid() && draft.value() != saved.target;
        let revert = self.delay_button(
            REVERT,
            Key::DelayRevert,
            ButtonKind::Secondary,
            idle && edited,
            palette,
            cx,
        );
        let revert = if idle && edited {
            revert.on_click(cx.listener(|view, _, _, cx| view.keep_delay(cx)))
        } else {
            revert
        };
        let save = self.delay_button(
            SAVE,
            Key::CommonSave,
            ButtonKind::Primary,
            can_save,
            palette,
            cx,
        );
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| {
                // Save is dimmed once saved: the seconds field takes the
                // focus, unless a question takes it first.
                view.focus_delay_field(cx);
                view.save_delay_target(cx);
            }))
        } else {
            save
        };
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(spacing::S))
            .child(revert)
            .child(save)
    }

    /// A button of the page labelled `label`; a disabled one takes no
    /// focus.
    fn delay_button(
        &mut self,
        id: &'static str,
        label: Key,
        kind: ButtonKind,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let element = button(
            id,
            text(label, locale::language(cx)),
            kind,
            !enabled,
            palette,
        );
        if !enabled {
            return element;
        }
        let focus = self.focus.get(id, 0, cx);
        self.focusable(element, &focus, radius::MD, palette)
    }

    /// The question before a large drop from `from` to `to`: Keep first,
    /// then Lower; Escape keeps.
    fn delay_drop_confirmation(
        &mut self,
        from: StreamDelay,
        to: StreamDelay,
        unit: DelayUnit,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let language = locale::language(cx);
        let (from, to) = (shown(from, unit, language), shown(to, unit, language));
        let question = fill(
            Key::DelayDropQuestion,
            language,
            &[("from", from.as_str()), ("to", to.as_str())],
        );
        let keep_label = fill(Key::DelayDropKeep, language, &[("from", from.as_str())]);
        let lower_label = fill(Key::DelayDropConfirm, language, &[("to", to.as_str())]);
        let keep_focus = self.focus.get(KEEP, 0, cx);
        let keep = self
            .focusable(
                button(KEEP, keep_label, ButtonKind::Secondary, false, palette),
                &keep_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.keep_delay(cx)));
        let lower_focus = self.focus.get(LOWER, 0, cx);
        let lower = self
            .focusable(
                button(LOWER, lower_label, ButtonKind::Danger, false, palette),
                &lower_focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.confirm_delay_drop(cx)));
        let question: SharedString = question.into();
        div()
            .id("delay-drop-confirmation")
            .role(Role::Group)
            .aria_label(question.clone())
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .p(px(spacing::S))
            .rounded(px(radius::MD))
            .bg(palette.selected)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    view.keep_delay(cx);
                }
            }))
            .child(
                div()
                    .id("delay-drop-question")
                    .role(Role::Alert)
                    .child(question),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(spacing::S))
                    .child(keep)
                    .child(lower),
            )
    }

    /// Whether a large drop asks first, saved as soon as it changes.
    fn delay_drop_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::DelayDropSection, language),
            None,
            palette,
        ));
        let Some(saved) = self.delay.saved.clone() else {
            return panel;
        };
        let on = saved.confirm_large_drop;
        let focus = self.focus.get(ASK, 0, cx);
        let switch = self
            .focusable(
                toggle(ASK, on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::DelayDropAsk, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.set_delay_setting(move |saved| saved.confirm_large_drop = !on, cx);
            }));
        panel
            .child(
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
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text(Key::DelayDropAsk, language)),
                            )
                            .child(note(text(Key::DelayDropAskHelp, language), palette)),
                    )
                    .child(switch),
            )
            .children(self.delay_lowering_rows(palette, cx))
    }
}
