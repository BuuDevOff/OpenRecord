//! The Disk space section of the Recording page (ADR-0084, `TASK.md`
//! 8.4b): under how much free space Record says space is low, and under
//! how much it stops, with Save and Use defaults.
//!
//! The levels come from the preferences port and are saved through it,
//! on the background executor. They are checked as they are typed. The
//! next recording uses them; the running one keeps the levels it
//! started with. The section speaks the interface's language
//! (ADR-0118).

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Entity, Stateful, Subscription};
use openrecord_application::ports::preferences::{DiskSpaceLimits, PreferencesStore};

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Room in a field: more than any valid level, so that a long paste is
/// reported rather than cut to a number that passes.
const FIELD_BYTES: usize = 16;
/// Under the warning field.
pub(super) const WARN_HELP: Key = Key::SpaceWarnHelp;
/// Under the stop field.
pub(super) const STOP_HELP: Key = Key::SpaceStopHelp;
/// Before the first read.
pub(super) const READING: Key = Key::SpaceReading;
/// After a save.
pub(super) const SAVED: Key = Key::SpaceSaved;
/// A field that holds no whole number.
pub(super) const NOT_A_NUMBER: Key = Key::SpaceNotANumber;
/// A stop level under 1 GB.
pub(super) const STOP_TOO_LOW: Key = Key::SpaceStopTooLow;
/// A warning level at or under the stop level.
pub(super) const WARN_NOT_ABOVE: Key = Key::SpaceWarnNotAbove;
/// A level above the largest.
pub(super) const TOO_HIGH: Key = Key::SpaceTooHigh;
/// A stop level that leaves no room for the warning above it.
pub(super) const STOP_TOO_HIGH: Key = Key::SpaceStopTooHigh;

/// Which field a problem is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    /// Says space is low.
    Warn,
    /// Stops the recording.
    Stop,
}

/// Why typed levels cannot be saved, and in which field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LevelProblem {
    pub(super) level: Level,
    pub(super) message: Key,
}

/// The levels typed as `warn` and `stop`, or the first problem found.
pub(super) fn parse_levels(warn: &str, stop: &str) -> Result<DiskSpaceLimits, LevelProblem> {
    let number = |text: &str, level| {
        let text = text.trim();
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(LevelProblem {
                level,
                message: NOT_A_NUMBER,
            });
        }
        // Digits only: a parse can fail only on a number too large.
        text.parse::<u16>()
            .ok()
            .filter(|gib| *gib <= DiskSpaceLimits::MAX_GIB)
            .ok_or(LevelProblem {
                level,
                message: TOO_HIGH,
            })
    };
    let stop_below_gib = number(stop, Level::Stop)?;
    if stop_below_gib < 1 {
        return Err(LevelProblem {
            level: Level::Stop,
            message: STOP_TOO_LOW,
        });
    }
    let warn_below_gib = number(warn, Level::Warn)?;
    let limits = DiskSpaceLimits {
        warn_below_gib,
        stop_below_gib,
    };
    if !limits.is_valid() {
        return Err(LevelProblem {
            level: if stop_below_gib >= DiskSpaceLimits::MAX_GIB {
                Level::Stop
            } else {
                Level::Warn
            },
            message: if stop_below_gib >= DiskSpaceLimits::MAX_GIB {
                STOP_TOO_HIGH
            } else {
                WARN_NOT_ABOVE
            },
        });
    }
    Ok(limits)
}

/// The two fields and their subscriptions, which live and die with them.
#[derive(Debug)]
struct LevelFields {
    warn: Entity<TextInput>,
    stop: Entity<TextInput>,
    /// The language their accessible names are in.
    language: Language,
    _events: [Subscription; 2],
}

/// A line under the fields: what happened, said in the language of the
/// moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SpaceNotice {
    /// The levels were saved.
    Saved,
    /// The levels were not saved, for a reason the port gave.
    NotSaved(String),
}

impl SpaceNotice {
    /// What the line says in `language`.
    pub(super) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(SAVED, language).to_owned(),
            Self::NotSaved(reason) => {
                fill(Key::SpaceNotSaved, language, &[("reason", reason.as_str())])
            }
        }
    }
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct SpaceSection {
    /// The levels in use, as last read or saved; `None` until the first
    /// answer.
    saved: Option<DiskSpaceLimits>,
    /// A read is in flight.
    reading: bool,
    /// A save is in flight.
    saving: bool,
    /// The fields, made once the levels are read.
    fields: Option<LevelFields>,
    /// The line under the fields.
    notice: Option<SpaceNotice>,
}

impl SpaceSection {
    /// Whether nothing was read and nothing asked yet.
    fn needs_read(&self) -> bool {
        self.saved.is_none() && !self.reading
    }

    /// A save of `limits` returned `result`; the levels to show after it.
    fn finish_save(
        &mut self,
        limits: DiskSpaceLimits,
        result: Result<(), String>,
    ) -> Option<DiskSpaceLimits> {
        self.saving = false;
        match result {
            Ok(()) => {
                self.saved = Some(limits);
                self.notice = Some(SpaceNotice::Saved);
                Some(limits)
            }
            Err(reason) => {
                self.notice = Some(SpaceNotice::NotSaved(reason));
                None
            }
        }
    }
}

#[cfg(test)]
impl SpaceSection {
    /// The warning field and the stop field, once made.
    pub(super) fn inputs(&self) -> Option<[&Entity<TextInput>; 2]> {
        self.fields
            .as_ref()
            .map(|fields| [&fields.warn, &fields.stop])
    }
}

impl SettingsView {
    /// Read the saved levels on the background executor. Levels that
    /// cannot be read show the defaults, which the recorder then uses.
    fn read_space_levels(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.space.reading = true;
        cx.spawn(async move |this, cx| {
            let limits = cx
                .background_executor()
                .spawn(async move { preferences.disk_space_limits() })
                .await
                .ok()
                .flatten()
                .unwrap_or_default();
            this.update(cx, |view, cx| {
                view.space.reading = false;
                view.make_level_fields(limits, cx);
                view.space.saved = Some(limits);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// New fields holding `limits`.
    fn make_level_fields(&mut self, limits: DiskSpaceLimits, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let make = |gib: u16, label: Key, cx: &mut Context<'_, Self>| {
            cx.new(|cx| {
                TextInput::plain("", text(label, language), FIELD_BYTES, cx)
                    .with_text(&gib.to_string())
            })
        };
        let warn = make(limits.warn_below_gib, Key::SpaceWarnLabel, cx);
        let stop = make(limits.stop_below_gib, Key::SpaceStopLabel, cx);
        let subscribe = |input: &Entity<TextInput>, cx: &mut Context<'_, Self>| {
            cx.subscribe(input, |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submitted => view.save_space_levels(None, cx),
                TextInputEvent::Changed => {
                    view.space.notice = None;
                    view.mark_level_fields(cx);
                    cx.notify();
                }
                TextInputEvent::Cancelled => {}
            })
        };
        let events = [subscribe(&warn, cx), subscribe(&stop, cx)];
        self.space.fields = Some(LevelFields {
            warn,
            stop,
            language,
            _events: events,
        });
    }

    /// The typed levels: the warning's text, the stop's text.
    fn typed_levels(&self, cx: &Context<'_, Self>) -> Option<(String, String)> {
        let fields = self.space.fields.as_ref()?;
        Some((
            fields.warn.read(cx).text().to_owned(),
            fields.stop.read(cx).text().to_owned(),
        ))
    }

    /// Show which field holds a problem.
    fn mark_level_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some((warn, stop)) = self.typed_levels(cx) else {
            return;
        };
        let wrong = parse_levels(&warn, &stop)
            .err()
            .map(|problem| problem.level);
        let Some(fields) = self.space.fields.as_ref() else {
            return;
        };
        for (input, level) in [(&fields.warn, Level::Warn), (&fields.stop, Level::Stop)] {
            let state = if wrong == Some(level) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }

    /// Save `chosen`, or the typed levels when `None`.
    fn save_space_levels(&mut self, chosen: Option<DiskSpaceLimits>, cx: &mut Context<'_, Self>) {
        if self.space.saving {
            return;
        }
        let Some(preferences) = preferences(cx) else {
            return;
        };
        let limits = if let Some(limits) = chosen {
            limits
        } else {
            let Some((warn, stop)) = self.typed_levels(cx) else {
                return;
            };
            // The fields already show why levels are refused.
            let Ok(limits) = parse_levels(&warn, &stop) else {
                return;
            };
            if Some(limits) == self.space.saved {
                return;
            }
            limits
        };
        self.space.saving = true;
        self.space.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // The defaults are kept as no choice, as the file name pattern.
            let stored = (limits != DiskSpaceLimits::DEFAULT).then_some(limits);
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_disk_space_limits(stored) })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                if let Some(saved) = view.space.finish_save(limits, result) {
                    let typed = view
                        .typed_levels(cx)
                        .and_then(|(warn, stop)| parse_levels(&warn, &stop).ok());
                    // Use defaults replaces what is typed; a saved edit
                    // keeps the fields as they are.
                    if typed != Some(saved) {
                        view.make_level_fields(saved, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Disk space section.
    pub(super) fn space_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        if self.space.needs_read() {
            self.read_space_levels(cx);
        }
        let language = locale::language(cx);
        let panel = settings_panel(palette).child(section_title(
            text(Key::SpaceSection, language),
            None,
            palette,
        ));
        let Some(fields) = self.space.fields.as_mut() else {
            return panel.child(note(text(READING, language), palette));
        };
        let (warn_input, stop_input) = (fields.warn.clone(), fields.stop.clone());
        if fields.language != language {
            // The language changed since the fields were made: rename them.
            fields.language = language;
            for (input, label) in [
                (&warn_input, Key::SpaceWarnLabel),
                (&stop_input, Key::SpaceStopLabel),
            ] {
                input.update(cx, |input, cx| {
                    input.set_labels("", text(label, language), cx);
                });
            }
        }
        let (warn, stop) = self.typed_levels(cx).unwrap_or_default();
        let parsed = parse_levels(&warn, &stop);
        let message = |level, help: Key| match parsed {
            Err(problem) if problem.level == level => {
                FieldMessage::Error(text(problem.message, language).into())
            }
            _ => FieldMessage::Help(text(help, language).into()),
        };
        let idle = !self.space.saving;
        let can_save = idle && parsed.is_ok_and(|limits| Some(limits) != self.space.saved);
        let can_reset = idle
            && !(parsed == Ok(DiskSpaceLimits::DEFAULT)
                && self.space.saved == Some(DiskSpaceLimits::DEFAULT));
        let save = self.space_button(
            "recording-space-save",
            text(Key::CommonSave, language),
            can_save,
            palette,
            cx,
        );
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| view.save_space_levels(None, cx)))
        } else {
            save
        };
        let reset = self.space_button(
            "recording-space-default",
            text(Key::SpaceUseDefaults, language),
            can_reset,
            palette,
            cx,
        );
        let reset = if can_reset {
            reset.on_click(cx.listener(|view, _, _, cx| {
                view.save_space_levels(Some(DiskSpaceLimits::DEFAULT), cx);
            }))
        } else {
            reset
        };
        let notice = self.space.notice.as_ref().map(|notice| {
            let said = notice.text(language);
            match notice {
                SpaceNotice::Saved => note(said, palette).into_any_element(),
                SpaceNotice::NotSaved(_) => {
                    error_note("recording-space-problem", said, palette).into_any_element()
                }
            }
        });
        panel
            .child(field(
                text(Key::SpaceWarnLabel, language),
                warn_input,
                message(Level::Warn, WARN_HELP),
                palette,
            ))
            .child(field(
                text(Key::SpaceStopLabel, language),
                stop_input,
                message(Level::Stop, STOP_HELP),
                palette,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(spacing::S))
                    .child(reset)
                    .child(save),
            )
            .children(notice)
    }

    fn space_button(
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

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(level: Level, message: Key) -> Result<DiskSpaceLimits, LevelProblem> {
        Err(LevelProblem { level, message })
    }

    #[test]
    fn typed_levels_give_the_limits_to_save() {
        assert_eq!(parse_levels("4", "1"), Ok(DiskSpaceLimits::DEFAULT));
        assert_eq!(
            parse_levels(" 20 ", "5"),
            Ok(DiskSpaceLimits {
                warn_below_gib: 20,
                stop_below_gib: 5,
            })
        );
        assert_eq!(
            parse_levels("1024", "1023"),
            Ok(DiskSpaceLimits {
                warn_below_gib: 1024,
                stop_below_gib: 1023,
            })
        );
    }

    #[test]
    fn levels_that_cannot_be_used_say_why_in_their_field() {
        assert_eq!(parse_levels("4", ""), problem(Level::Stop, NOT_A_NUMBER));
        assert_eq!(parse_levels("4", "1.5"), problem(Level::Stop, NOT_A_NUMBER));
        assert_eq!(parse_levels("-4", "1"), problem(Level::Warn, NOT_A_NUMBER));
        assert_eq!(parse_levels("4", "0"), problem(Level::Stop, STOP_TOO_LOW));
        assert_eq!(parse_levels("4", "4"), problem(Level::Warn, WARN_NOT_ABOVE));
        assert_eq!(parse_levels("2", "3"), problem(Level::Warn, WARN_NOT_ABOVE));
        assert_eq!(parse_levels("1025", "1"), problem(Level::Warn, TOO_HIGH));
        assert_eq!(
            parse_levels("4", "99999999"),
            problem(Level::Stop, TOO_HIGH)
        );
        assert_eq!(
            parse_levels("1024", "1024"),
            problem(Level::Stop, STOP_TOO_HIGH)
        );
        for typed in [("4", "1"), ("8", "2"), ("1024", "1")] {
            let limits = parse_levels(typed.0, typed.1).unwrap();
            assert!(limits.is_valid(), "{typed:?}");
        }
    }

    #[test]
    fn a_save_says_it_applies_next_time_or_why_it_failed() {
        let mut section = SpaceSection {
            saving: true,
            ..SpaceSection::default()
        };
        let limits = DiskSpaceLimits {
            warn_below_gib: 20,
            stop_below_gib: 5,
        };
        assert_eq!(section.finish_save(limits, Ok(())), Some(limits));
        assert!(!section.saving);
        assert_eq!(section.saved, Some(limits));
        assert_eq!(section.notice, Some(SpaceNotice::Saved));

        section.saving = true;
        let failed = section.finish_save(DiskSpaceLimits::DEFAULT, Err("the disk is full".into()));
        assert_eq!(failed, None);
        assert_eq!(section.saved, Some(limits));
        assert_eq!(
            section.notice.as_ref().map(|n| n.text(Language::English)),
            Some("Could not save the levels: the disk is full.".into())
        );
        assert_eq!(
            section.notice.as_ref().map(|n| n.text(Language::French)),
            Some("Impossible d’enregistrer les seuils\u{a0}: le disque est plein.".into())
        );
    }

    #[test]
    fn the_section_reads_once_until_answered() {
        let mut section = SpaceSection::default();
        assert!(section.needs_read());
        section.reading = true;
        assert!(!section.needs_read());
        section.reading = false;
        section.saved = Some(DiskSpaceLimits::DEFAULT);
        assert!(!section.needs_read());
    }

    #[test]
    fn the_section_says_true_short_sentences() {
        for language in Language::ALL {
            for key in [
                WARN_HELP,
                STOP_HELP,
                READING,
                SAVED,
                NOT_A_NUMBER,
                STOP_TOO_LOW,
                WARN_NOT_ABOVE,
                TOO_HIGH,
                STOP_TOO_HIGH,
            ] {
                let line = text(key, language);
                assert!(line.starts_with(char::is_uppercase), "{line}");
                assert!(line.ends_with('.') || line.ends_with('…'), "{line}");
            }
        }
        // English keeps the words of the section as it was written.
        assert_eq!(
            text(NOT_A_NUMBER, Language::English),
            "Type a whole number of GB."
        );
        assert_eq!(
            text(NOT_A_NUMBER, Language::French),
            "Saisissez un nombre entier de Go."
        );
    }
}
