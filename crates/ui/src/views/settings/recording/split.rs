//! The File splitting section of the Recording page (TASK.md 8.1f,
//! ADR-0176): after how many minutes, or how many MB, a recording moves
//! on to a new file, with Save and Turn off.
//!
//! The setting comes from the preferences port and is saved through it,
//! on the background executor. A field left empty sets no limit; both
//! empty turn splitting off. The fields are checked as they are typed.
//! The next recording reads the setting; a recording that runs keeps the
//! one it started with. The section speaks the interface's language
//! (ADR-0118).

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Entity, Focusable, Stateful, Subscription};
use openrecord_application::ports::preferences::{FileSplitting, PreferencesStore};

use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// Room in a field: more than any valid value, so that a long paste is
/// reported rather than cut to a number that passes.
const FIELD_BYTES: usize = 16;
/// The Save button.
pub(in crate::views::settings) const SPLIT_SAVE: &str = "recording-split-save";
/// The Turn off button.
pub(in crate::views::settings) const SPLIT_OFF: &str = "recording-split-off";

/// Which field a problem is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum SplitField {
    /// The minutes.
    Minutes,
    /// The size, in MB.
    Size,
}

/// Why typed values cannot be saved, and in which field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) struct SplitProblem {
    pub(in crate::views::settings) field: SplitField,
    pub(in crate::views::settings) message: Key,
}

/// The splitting typed as `minutes` and `size` (MB): `None` when both
/// are empty, splitting off; or the first problem found, the minutes
/// first.
pub(in crate::views::settings) fn parse_splitting(
    minutes: &str,
    size: &str,
) -> Result<Option<FileSplitting>, SplitProblem> {
    let number = |typed: &str, field, low: u32, high: u32, out_of_range| {
        let typed = typed.trim();
        if typed.is_empty() {
            return Ok(None);
        }
        if !typed.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(SplitProblem {
                field,
                message: Key::SplitNotANumber,
            });
        }
        // Digits only: a parse can fail only on a number too large.
        typed
            .parse::<u32>()
            .ok()
            .filter(|value| (low..=high).contains(value))
            .map(Some)
            .ok_or(SplitProblem {
                field,
                message: out_of_range,
            })
    };
    let minutes = number(
        minutes,
        SplitField::Minutes,
        1,
        FileSplitting::MAX_MINUTES,
        Key::SplitMinutesOutOfRange,
    )?;
    let max_mib = number(
        size,
        SplitField::Size,
        FileSplitting::MIN_MIB,
        FileSplitting::MAX_MIB,
        Key::SplitSizeOutOfRange,
    )?;
    let splitting = FileSplitting { minutes, max_mib };
    Ok(splitting.is_valid().then_some(splitting))
}

/// What a field shows for `value`: the number, or nothing.
fn shown(value: Option<u32>) -> String {
    value.map_or_else(String::new, |value| value.to_string())
}

/// A line under the section: what happened, said in the language of the
/// moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) enum SplitNotice {
    /// The setting was saved.
    Saved,
    /// The setting was not saved, for a reason the port gave.
    NotSaved(String),
}

impl SplitNotice {
    /// What the line says in `language`.
    pub(in crate::views::settings) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::SplitSaved, language).to_owned(),
            Self::NotSaved(reason) => {
                fill(Key::SplitNotSaved, language, &[("reason", reason.as_str())])
            }
        }
    }
}

/// The two fields and their subscriptions, which live and die with them.
#[derive(Debug)]
struct SplitFields {
    minutes: Entity<TextInput>,
    size: Entity<TextInput>,
    /// The language their accessible names are in.
    language: Language,
    _events: [Subscription; 2],
}

/// Where the first read of the setting is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Read {
    /// Not asked yet.
    #[default]
    NotAsked,
    /// In flight.
    Asked,
    /// Answered: the setting shown is the one in use.
    Answered,
}

/// The section's state.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct SplitSection {
    /// Where the first read is.
    read: Read,
    /// The setting in use, as last read or saved; `None` when not split.
    saved: Option<FileSplitting>,
    /// A save is in flight.
    saving: bool,
    /// The fields, made once the setting is read.
    fields: Option<SplitFields>,
    /// The line under the section.
    notice: Option<SplitNotice>,
    /// Save or Turn off was pressed: once the save answers, the button
    /// may be gone, so the keyboard goes back to the minutes field.
    refocus: bool,
}

impl SplitSection {
    /// Whether nothing was read and nothing asked yet.
    pub(in crate::views::settings) fn needs_read(&self) -> bool {
        self.read == Read::NotAsked
    }

    /// The first read answered with `splitting`.
    fn read(&mut self, splitting: Option<FileSplitting>) {
        self.read = Read::Answered;
        self.saved = splitting;
    }

    /// A save is asked. Returns whether it may start: none is in flight.
    pub(in crate::views::settings) fn begin_save(&mut self) -> bool {
        if self.saving {
            return false;
        }
        self.saving = true;
        self.notice = None;
        true
    }

    /// A save of `splitting` returned `result`. Returns whether it was
    /// saved.
    pub(in crate::views::settings) fn finish_save(
        &mut self,
        splitting: Option<FileSplitting>,
        result: Result<(), String>,
    ) -> bool {
        self.saving = false;
        match result {
            Ok(()) => {
                self.read = Read::Answered;
                self.saved = splitting;
                self.notice = Some(SplitNotice::Saved);
                true
            }
            Err(reason) => {
                self.notice = Some(SplitNotice::NotSaved(reason));
                false
            }
        }
    }

    /// Whether Save and Turn off may be pressed, for what `parsed` gives.
    pub(in crate::views::settings) fn can(
        &self,
        parsed: Result<Option<FileSplitting>, SplitProblem>,
    ) -> (bool, bool) {
        let idle = !self.saving && self.read == Read::Answered;
        let can_save = idle && parsed.is_ok_and(|typed| typed != self.saved);
        let can_turn_off = idle && !(parsed == Ok(None) && self.saved.is_none());
        (can_save, can_turn_off)
    }

    /// The line under the section.
    #[cfg(test)]
    pub(in crate::views::settings) fn notice(&self) -> Option<&SplitNotice> {
        self.notice.as_ref()
    }

    /// The setting as last read or saved.
    #[cfg(test)]
    pub(in crate::views::settings) fn saved(&self) -> Option<FileSplitting> {
        self.saved
    }

    /// The minutes field and the size field, once made.
    #[cfg(test)]
    pub(in crate::views::settings) fn inputs(&self) -> Option<[&Entity<TextInput>; 2]> {
        self.fields
            .as_ref()
            .map(|fields| [&fields.minutes, &fields.size])
    }
}

impl SettingsView {
    /// Read the saved setting on the background executor. A setting that
    /// cannot be read shows splitting off, which the recorder then uses.
    fn read_splitting(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.recording.split.read = Read::Asked;
        cx.spawn(async move |this, cx| {
            let splitting = cx
                .background_executor()
                .spawn(async move { preferences.file_splitting() })
                .await
                .ok()
                .flatten();
            this.update(cx, |view, cx| {
                view.make_split_fields(splitting, cx);
                view.recording.split.read(splitting);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// New fields holding `splitting`.
    fn make_split_fields(&mut self, splitting: Option<FileSplitting>, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let make = |value: Option<u32>, label: Key, cx: &mut Context<'_, Self>| {
            cx.new(|cx| {
                TextInput::plain("", text(label, language), FIELD_BYTES, cx)
                    .with_text(&shown(value))
            })
        };
        let minutes = make(
            splitting.and_then(|splitting| splitting.minutes),
            Key::SplitMinutesLabel,
            cx,
        );
        let size = make(
            splitting.and_then(|splitting| splitting.max_mib),
            Key::SplitSizeLabel,
            cx,
        );
        let subscribe = |input: &Entity<TextInput>, cx: &mut Context<'_, Self>| {
            cx.subscribe(input, |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submitted => view.save_splitting(false, cx),
                TextInputEvent::Changed => {
                    view.recording.split.notice = None;
                    view.mark_split_fields(cx);
                    cx.notify();
                }
                TextInputEvent::Cancelled => {}
            })
        };
        let events = [subscribe(&minutes, cx), subscribe(&size, cx)];
        self.recording.split.fields = Some(SplitFields {
            minutes,
            size,
            language,
            _events: events,
        });
    }

    /// The typed values: the minutes' text, the size's text.
    fn typed_splitting(&self, cx: &Context<'_, Self>) -> Option<(String, String)> {
        let fields = self.recording.split.fields.as_ref()?;
        Some((
            fields.minutes.read(cx).text().to_owned(),
            fields.size.read(cx).text().to_owned(),
        ))
    }

    /// Show which field holds a problem.
    fn mark_split_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some((minutes, size)) = self.typed_splitting(cx) else {
            return;
        };
        let wrong = parse_splitting(&minutes, &size)
            .err()
            .map(|problem| problem.field);
        let Some(fields) = self.recording.split.fields.as_ref() else {
            return;
        };
        for (input, which) in [
            (&fields.minutes, SplitField::Minutes),
            (&fields.size, SplitField::Size),
        ] {
            let state = if wrong == Some(which) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }

    /// Save the typed setting, or turn splitting off with `turn_off`.
    fn save_splitting(&mut self, turn_off: bool, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        let splitting = if turn_off {
            None
        } else {
            let Some((minutes, size)) = self.typed_splitting(cx) else {
                return;
            };
            // The fields already show why values are refused.
            let Ok(splitting) = parse_splitting(&minutes, &size) else {
                return;
            };
            if self.recording.split.read == Read::Answered
                && splitting == self.recording.split.saved
            {
                return;
            }
            splitting
        };
        if !self.recording.split.begin_save() {
            self.recording.split.refocus = false;
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_file_splitting(splitting) })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                if view.recording.split.finish_save(splitting, result) {
                    let typed = view
                        .typed_splitting(cx)
                        .and_then(|(minutes, size)| parse_splitting(&minutes, &size).ok());
                    // Turn off empties the fields; a saved edit keeps them.
                    if typed != Some(splitting) {
                        view.make_split_fields(splitting, cx);
                    }
                }
                if std::mem::take(&mut view.recording.split.refocus) {
                    if let Some(fields) = view.recording.split.fields.as_ref() {
                        view.pending_focus = Some(fields.minutes.read(cx).focus_handle(cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The File splitting section.
    pub(in crate::views::settings) fn split_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.recording.split.needs_read() {
            self.read_splitting(cx);
        }
        let language = locale::language(cx);
        let panel = settings_panel(palette).child(section_title(
            text(Key::SplitSection, language),
            None,
            palette,
        ));
        let Some(fields) = self.recording.split.fields.as_mut() else {
            return panel.child(note(text(Key::SplitReading, language), palette));
        };
        let (minutes_input, size_input) = (fields.minutes.clone(), fields.size.clone());
        if fields.language != language {
            // The language changed since the fields were made: rename them.
            fields.language = language;
            for (input, label) in [
                (&minutes_input, Key::SplitMinutesLabel),
                (&size_input, Key::SplitSizeLabel),
            ] {
                input.update(cx, |input, cx| {
                    input.set_labels("", text(label, language), cx);
                });
            }
        }
        let (minutes, size) = self.typed_splitting(cx).unwrap_or_default();
        let parsed = parse_splitting(&minutes, &size);
        let message = |which, help: Key| match parsed {
            Err(problem) if problem.field == which => {
                FieldMessage::Error(text(problem.message, language).into())
            }
            _ => FieldMessage::Help(text(help, language).into()),
        };
        let (can_save, can_turn_off) = self.recording.split.can(parsed);
        let save = self.split_button(
            SPLIT_SAVE,
            text(Key::CommonSave, language),
            can_save,
            palette,
            cx,
        );
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| {
                view.recording.split.refocus = true;
                view.save_splitting(false, cx);
            }))
        } else {
            save
        };
        let off = self.split_button(
            SPLIT_OFF,
            text(Key::SplitTurnOff, language),
            can_turn_off,
            palette,
            cx,
        );
        let off = if can_turn_off {
            off.on_click(cx.listener(|view, _, _, cx| {
                view.recording.split.refocus = true;
                view.save_splitting(true, cx);
            }))
        } else {
            off
        };
        let notice = self.recording.split.notice.as_ref().map(|notice| {
            let said = notice.text(language);
            match notice {
                SplitNotice::Saved => note(said, palette).into_any_element(),
                SplitNotice::NotSaved(_) => {
                    error_note("recording-split-problem", said, palette).into_any_element()
                }
            }
        });
        panel
            .child(note(text(Key::SplitHelp, language), palette))
            .child(field(
                text(Key::SplitMinutesLabel, language),
                minutes_input,
                message(SplitField::Minutes, Key::SplitMinutesHelp),
                palette,
            ))
            .child(field(
                text(Key::SplitSizeLabel, language),
                size_input,
                message(SplitField::Size, Key::SplitSizeHelp),
                palette,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(spacing::S))
                    .child(off)
                    .child(save),
            )
            .children(notice)
    }

    fn split_button(
        &mut self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let element = button(id, label, ButtonKind::Secondary, !enabled, palette);
        if !enabled {
            return element;
        }
        let focus = self.focus.get(id, 0, cx);
        self.focusable(element, &focus, radius::MD, palette)
    }
}

/// The preferences port, if the services are wired.
fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}
