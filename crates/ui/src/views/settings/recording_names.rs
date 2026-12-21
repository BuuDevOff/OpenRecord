//! The File names section of the Recording page (`TASK.md` 8.1f): the
//! pattern recordings are named with, an example of the name it gives,
//! Save and Use default.
//!
//! The pattern comes from the recordings folder port and is saved through
//! it, on the background executor. It is checked as it is typed, so a
//! start never fails on it. The pattern and the example are shown on the
//! user's own screen; nothing here logs them.

use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Entity, SharedString, Stateful, Subscription};
use openrecord_application::ports::recordings_folder::{
    RecordingsFolderError, RecordingsFolderSettings,
};
use openrecord_domain::naming::{FileNameTemplate, NameFields, TemplateError, MAX_TEMPLATE_CHARS};

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{
    button, field, glass_panel, section_header, ButtonKind, FieldMessage, FieldState, TextInput,
    TextInputEvent,
};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Room in the field: more than the longest valid pattern, so that an
/// over-long paste is reported rather than cut to a pattern that passes.
const FIELD_BYTES: usize = MAX_TEMPLATE_CHARS * 4 + 64;
/// Under the field.
pub(super) const HELP: &str = "Use {date}, {time}, {canvas}, {scene} and {counter}. A name \
                               that is taken gets a number; no file is overwritten.";
/// Before the first read.
pub(super) const READING: &str = "Reading the file name pattern…";
/// After a save.
pub(super) const SAVED: &str = "Saved. The next recording is named with it.";
/// What the example is named after: a fixed time, so it reads the same
/// every time the page is shown.
const EXAMPLE: NameFields<'static> = NameFields {
    year: 2026,
    month: 12,
    day: 13,
    hour: 14,
    minute: 5,
    second: 9,
    canvas: None,
    scene: None,
};

/// The field and its subscription, which lives and dies with it.
#[derive(Debug)]
struct PatternField {
    input: Entity<TextInput>,
    _events: Subscription,
}

/// A line under the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NamesNotice {
    /// Something to know, said calmly.
    Calm(&'static str),
    /// Something failed.
    Problem(String),
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct NamesSection {
    /// The pattern as last read or saved; `None` until the first answer.
    saved: Option<FileNameTemplate>,
    /// A read is in flight.
    reading: bool,
    /// A save is in flight.
    saving: bool,
    /// The field, made once the saved pattern is read.
    field: Option<PatternField>,
    /// The line under the field.
    notice: Option<NamesNotice>,
}

impl NamesSection {
    /// Whether nothing was read and nothing asked yet.
    fn needs_read(&self) -> bool {
        self.saved.is_none() && !self.reading
    }

    /// A save of `template` returned `result`.
    fn finish_save(
        &mut self,
        result: Result<FileNameTemplate, RecordingsFolderError>,
    ) -> Option<FileNameTemplate> {
        self.saving = false;
        match result {
            Ok(saved) => {
                self.saved = Some(saved.clone());
                self.notice = Some(NamesNotice::Calm(SAVED));
                Some(saved)
            }
            Err(error) => {
                self.notice = Some(NamesNotice::Problem(save_problem(&error)));
                None
            }
        }
    }
}

/// What a typed pattern gives: the example file name, or why the pattern
/// cannot be used.
pub(super) fn example(text: &str) -> Result<String, TemplateError> {
    FileNameTemplate::parse(text).map(|template| template.file_name(&EXAMPLE, 1, "mp4"))
}

/// The pattern to save when `text` is typed and `saved` is kept: `None`
/// when nothing changed.
pub(super) fn edited(text: &str, saved: Option<&FileNameTemplate>) -> Option<String> {
    let saved = saved?;
    (text.trim() != saved.as_str()).then(|| text.to_owned())
}

/// What the section says when a save failed.
fn save_problem(error: &RecordingsFolderError) -> String {
    match error {
        RecordingsFolderError::NotSaved(reason) => {
            format!("Could not save the pattern: {reason}.")
        }
        RecordingsFolderError::Problem(_) | RecordingsFolderError::Unavailable => {
            "File name patterns cannot be saved in this build.".to_owned()
        }
    }
}

impl SettingsView {
    /// Read the saved pattern on the background executor.
    fn read_recording_names(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        self.names.reading = true;
        cx.spawn(async move |this, cx| {
            let template = cx
                .background_executor()
                .spawn(async move { folders.file_name_template() })
                .await;
            this.update(cx, |view, cx| {
                view.names.reading = false;
                view.make_pattern_input(&template, cx);
                view.names.saved = Some(template);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A new field holding `template`.
    fn make_pattern_input(&mut self, template: &FileNameTemplate, cx: &mut Context<'_, Self>) {
        let input = cx.new(|cx| {
            TextInput::plain(
                FileNameTemplate::DEFAULT,
                "File name pattern",
                FIELD_BYTES,
                cx,
            )
            .with_text(template.as_str())
        });
        let events = cx.subscribe(
            &input,
            |view, input, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submitted => view.save_recording_names(None, cx),
                TextInputEvent::Changed => {
                    let state = if example(input.read(cx).text()).is_ok() {
                        FieldState::Normal
                    } else {
                        FieldState::Invalid
                    };
                    input.update(cx, |input, cx| input.set_state(state, cx));
                    view.names.notice = None;
                    cx.notify();
                }
                TextInputEvent::Cancelled => {}
            },
        );
        self.names.field = Some(PatternField {
            input,
            _events: events,
        });
    }

    /// The field's text, when it differs from the saved pattern.
    fn edited_pattern(&self, cx: &Context<'_, Self>) -> Option<String> {
        let input = &self.names.field.as_ref()?.input;
        edited(input.read(cx).text(), self.names.saved.as_ref())
    }

    /// Save `chosen`, or the field's text when `None`.
    fn save_recording_names(
        &mut self,
        chosen: Option<FileNameTemplate>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.names.saving {
            return;
        }
        let Some(folders) = folders(cx) else {
            return;
        };
        let template = if let Some(template) = chosen {
            template
        } else {
            let Some(text) = self.edited_pattern(cx) else {
                return;
            };
            // The field already shows why a pattern is refused.
            let Ok(template) = FileNameTemplate::parse(&text) else {
                return;
            };
            template
        };
        self.names.saving = true;
        self.names.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { folders.save_file_name_template(&template) })
                .await;
            this.update(cx, |view, cx| {
                if let Some(saved) = view.names.finish_save(result) {
                    let typed = view
                        .names
                        .field
                        .as_ref()
                        .map(|field| field.input.read(cx).text().trim().to_owned());
                    // Use default replaces what is typed; a saved edit
                    // keeps the field as it is.
                    if typed.as_deref() != Some(saved.as_str()) {
                        view.make_pattern_input(&saved, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The File names section.
    pub(super) fn names_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        if self.names.needs_read() {
            self.read_recording_names(cx);
        }
        let panel = glass_panel(palette).child(section_header("File names", None, palette));
        let Some(input) = self.names.field.as_ref().map(|field| field.input.clone()) else {
            return panel.child(note(READING, palette));
        };
        let typed = input.read(cx).text().to_owned();
        let example = example(&typed);
        let message = match &example {
            Ok(_) => FieldMessage::Help(HELP.into()),
            Err(error) => FieldMessage::Error(error.to_string().into()),
        };
        let idle = !self.names.saving;
        let can_save = idle && example.is_ok() && self.edited_pattern(cx).is_some();
        let can_reset = idle
            && !(typed.trim() == FileNameTemplate::DEFAULT
                && self
                    .names
                    .saved
                    .as_ref()
                    .is_some_and(FileNameTemplate::is_default));
        let save = self.names_button("recording-names-save", "Save", can_save, palette, cx);
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| view.save_recording_names(None, cx)))
        } else {
            save
        };
        let reset = self.names_button(
            "recording-names-default",
            "Use default",
            can_reset,
            palette,
            cx,
        );
        let reset = if can_reset {
            reset.on_click(cx.listener(|view, _, _, cx| {
                view.save_recording_names(Some(FileNameTemplate::default()), cx);
            }))
        } else {
            reset
        };
        let example_line: SharedString = match example {
            Ok(name) => format!("For example: {name}").into(),
            Err(_) => "".into(),
        };
        let notice = self.names.notice.clone().map(|notice| match notice {
            NamesNotice::Calm(text) => note(text, palette).into_any_element(),
            NamesNotice::Problem(text) => {
                error_note("recording-names-problem", text, palette).into_any_element()
            }
        });
        panel
            .child(field("File name pattern", input, message, palette))
            .child(note(example_line, palette))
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

    fn names_button(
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

/// The recordings folder port, if the services are wired.
fn folders(cx: &App) -> Option<Arc<dyn RecordingsFolderSettings>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.recordings_folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_pattern_shows_the_names_recordings_always_had() {
        assert_eq!(
            example(FileNameTemplate::DEFAULT),
            Ok("Open Record 2026-12-13 14-05-09.mp4".to_owned())
        );
        assert_eq!(example("Take {counter}"), Ok("Take 001.mp4".to_owned()));
        // Canvas and scene are empty in this build, and leave no gap.
        assert_eq!(example("{scene} {date}"), Ok("2026-12-13.mp4".to_owned()));
    }

    #[test]
    fn a_pattern_that_cannot_name_a_file_says_why() {
        assert_eq!(example("a/b"), Err(TemplateError::ForbiddenCharacter));
        assert_eq!(example("{user}"), Err(TemplateError::UnknownToken));
        assert_eq!(example("  "), Err(TemplateError::Empty));
    }

    #[test]
    fn only_a_changed_pattern_can_be_saved() {
        let saved = FileNameTemplate::default();
        assert_eq!(edited(FileNameTemplate::DEFAULT, Some(&saved)), None);
        assert_eq!(edited("  Open Record {date} {time} ", Some(&saved)), None);
        assert_eq!(
            edited("Take {counter}", Some(&saved)),
            Some("Take {counter}".to_owned())
        );
        // Nothing is saved before the pattern was read.
        assert_eq!(edited("Take {counter}", None), None);
    }

    #[test]
    fn a_save_says_it_applies_next_time_or_why_it_failed() {
        let mut section = NamesSection {
            saving: true,
            ..NamesSection::default()
        };
        let take = FileNameTemplate::parse("Take {counter}").unwrap();
        assert_eq!(section.finish_save(Ok(take.clone())), Some(take.clone()));
        assert!(!section.saving);
        assert_eq!(section.saved, Some(take.clone()));
        assert_eq!(section.notice, Some(NamesNotice::Calm(SAVED)));

        section.saving = true;
        let failed = section.finish_save(Err(RecordingsFolderError::NotSaved(
            "the disk is full".into(),
        )));
        assert_eq!(failed, None);
        assert_eq!(section.saved, Some(take));
        assert_eq!(
            section.notice,
            Some(NamesNotice::Problem(
                "Could not save the pattern: the disk is full.".into()
            ))
        );
        section.finish_save(Err(RecordingsFolderError::Unavailable));
        assert_eq!(
            section.notice,
            Some(NamesNotice::Problem(
                "File name patterns cannot be saved in this build.".into()
            ))
        );
    }

    #[test]
    fn the_section_reads_once_until_answered() {
        let mut section = NamesSection::default();
        assert!(section.needs_read());
        section.reading = true;
        assert!(!section.needs_read());
        section.reading = false;
        section.saved = Some(FileNameTemplate::default());
        assert!(!section.needs_read());
    }

    #[test]
    fn the_section_says_true_short_sentences() {
        for line in [HELP, READING, SAVED] {
            assert!(line.starts_with(char::is_uppercase), "{line}");
            assert!(line.ends_with('.') || line.ends_with('…'), "{line}");
        }
        for token in openrecord_domain::naming::Token::ALL {
            assert!(HELP.contains(token.as_str()), "{}", token.as_str());
        }
    }
}
