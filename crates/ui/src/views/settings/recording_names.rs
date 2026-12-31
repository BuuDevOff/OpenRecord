//! The File names section of the Recording page (`TASK.md` 8.1f): the
//! pattern recordings are named with, an example of the name it gives,
//! Save and Use default.
//!
//! The pattern comes from the recordings folder port and is saved through
//! it, on the background executor. It is checked as it is typed, so a
//! start never fails on it. The pattern and the example are shown on the
//! user's own screen; nothing here logs them. The section speaks the
//! interface's language (ADR-0118).

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, Entity, SharedString, Stateful, Subscription};
use openrecord_application::ports::recorder::RecordingContainer;
use openrecord_application::ports::recordings_folder::{
    RecordingsFolderError, RecordingsFolderSettings,
};
use openrecord_domain::naming::{FileNameTemplate, NameFields, TemplateError, MAX_TEMPLATE_CHARS};

use super::page::{error_note, note};
use super::SettingsView;
use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Room in the field: more than the longest valid pattern, so that an
/// over-long paste is reported rather than cut to a pattern that passes.
const FIELD_BYTES: usize = MAX_TEMPLATE_CHARS * 4 + 64;
/// What the example is named after: a fixed time, so it reads the same
/// every time the page is shown, and a canvas and a scene, as every
/// recording has.
fn example_fields(language: Language) -> NameFields<'static> {
    NameFields {
        year: 2026,
        month: 12,
        day: 13,
        hour: 14,
        minute: 5,
        second: 9,
        canvas: Some(text(Key::NamesExampleCanvas, language)),
        scene: Some(text(Key::NamesExampleScene, language)),
    }
}

/// The field and its subscription, which lives and dies with it.
#[derive(Debug)]
struct PatternField {
    input: Entity<TextInput>,
    /// The language its accessible name is in.
    language: Language,
    _events: Subscription,
}

/// A line under the field: what happened, said in the language of the
/// moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NamesNotice {
    /// The pattern was saved.
    Saved,
    /// The pattern was not saved, for a reason the adapter wrote.
    NotSaved(String),
    /// Patterns cannot be saved in this build.
    Unavailable,
}

impl NamesNotice {
    /// What the line says in `language`.
    pub(super) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::NamesSaved, language).to_owned(),
            Self::NotSaved(reason) => {
                fill(Key::NamesNotSaved, language, &[("reason", reason.as_str())])
            }
            Self::Unavailable => text(Key::NamesUnavailable, language).to_owned(),
        }
    }

    /// Whether something failed.
    fn is_problem(&self) -> bool {
        !matches!(self, Self::Saved)
    }
}

/// The key of `error`'s sentence. In English it reads as the domain's
/// own text.
pub(in crate::views) fn template_error_key(error: TemplateError) -> Key {
    match error {
        TemplateError::Empty => Key::TemplateEmpty,
        TemplateError::TooLong => Key::TemplateTooLong,
        TemplateError::ForbiddenCharacter => Key::TemplateForbiddenCharacter,
        TemplateError::ControlCharacter => Key::TemplateControlCharacter,
        TemplateError::UnmatchedBrace => Key::TemplateUnmatchedBrace,
        TemplateError::UnknownToken => Key::TemplateUnknownToken,
    }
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
                self.notice = Some(NamesNotice::Saved);
                Some(saved)
            }
            Err(error) => {
                self.notice = Some(save_problem(&error));
                None
            }
        }
    }
}

#[cfg(test)]
impl NamesSection {
    /// The pattern field, once made.
    pub(super) fn input(&self) -> Option<&Entity<TextInput>> {
        self.field.as_ref().map(|field| &field.input)
    }
}

/// What a typed pattern gives: the example file name, or why the pattern
/// cannot be used. The file is one of `container`, the format chosen
/// under Output.
pub(super) fn example(
    typed: &str,
    container: RecordingContainer,
    language: Language,
) -> Result<String, TemplateError> {
    FileNameTemplate::parse(typed)
        .map(|template| template.file_name(&example_fields(language), 1, container.extension()))
}

/// The pattern to save when `text` is typed and `saved` is kept: `None`
/// when nothing changed.
pub(super) fn edited(text: &str, saved: Option<&FileNameTemplate>) -> Option<String> {
    let saved = saved?;
    (text.trim() != saved.as_str()).then(|| text.to_owned())
}

/// What the section says when a save failed.
fn save_problem(error: &RecordingsFolderError) -> NamesNotice {
    match error {
        RecordingsFolderError::NotSaved(reason) => NamesNotice::NotSaved(reason.clone()),
        RecordingsFolderError::Problem(_) | RecordingsFolderError::Unavailable => {
            NamesNotice::Unavailable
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
        let language = locale::language(cx);
        let input = cx.new(|cx| {
            TextInput::plain(
                FileNameTemplate::DEFAULT,
                text(Key::NamesField, language),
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
                    let typed = FileNameTemplate::parse(input.read(cx).text());
                    let state = if typed.is_ok() {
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
            language,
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
        let language = locale::language(cx);
        let container = self.recording.container();
        let panel = settings_panel(palette).child(section_title(
            text(Key::NamesSection, language),
            None,
            palette,
        ));
        let Some(field_state) = self.names.field.as_mut() else {
            return panel.child(note(text(Key::NamesReading, language), palette));
        };
        let input = field_state.input.clone();
        if field_state.language != language {
            // The language changed since the field was made: rename it.
            field_state.language = language;
            input.update(cx, |input, cx| {
                input.set_labels(
                    FileNameTemplate::DEFAULT,
                    text(Key::NamesField, language),
                    cx,
                );
            });
        }
        let typed = input.read(cx).text().to_owned();
        let example = example(&typed, container, language);
        let message = match &example {
            Ok(_) => FieldMessage::Help(text(Key::NamesHelp, language).into()),
            Err(error) => FieldMessage::Error(text(template_error_key(*error), language).into()),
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
        let save = self.names_button(
            "recording-names-save",
            text(Key::CommonSave, language),
            can_save,
            palette,
            cx,
        );
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| view.save_recording_names(None, cx)))
        } else {
            save
        };
        let reset = self.names_button(
            "recording-names-default",
            text(Key::CommonUseDefault, language),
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
            Ok(name) => fill(Key::NamesExample, language, &[("name", name.as_str())]).into(),
            Err(_) => "".into(),
        };
        let notice = self.names.notice.as_ref().map(|notice| {
            let said = notice.text(language);
            if notice.is_problem() {
                error_note("recording-names-problem", said, palette).into_any_element()
            } else {
                note(said, palette).into_any_element()
            }
        });
        panel
            .child(field(
                text(Key::NamesField, language),
                input,
                message,
                palette,
            ))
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
        let example =
            |typed: &str| super::example(typed, RecordingContainer::default(), Language::English);
        assert_eq!(
            example(FileNameTemplate::DEFAULT),
            Ok("Open Record 2026-12-13 14-05-09.mp4".to_owned())
        );
        assert_eq!(example("Take {counter}"), Ok("Take 001.mp4".to_owned()));
        assert_eq!(
            example("{scene} on {canvas}"),
            Ok("Game on PC.mp4".to_owned())
        );
    }

    #[test]
    fn the_example_has_the_extension_of_the_chosen_format() {
        for container in RecordingContainer::ALL {
            let name = example("Take", container, Language::English).unwrap();
            assert_eq!(name, format!("Take.{}", container.extension()));
        }
    }

    #[test]
    fn a_pattern_that_cannot_name_a_file_says_why() {
        let example =
            |typed: &str| super::example(typed, RecordingContainer::default(), Language::English);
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
        assert_eq!(section.notice, Some(NamesNotice::Saved));
        assert_eq!(
            NamesNotice::Saved.text(Language::English),
            "Saved. The next recording is named with it."
        );

        section.saving = true;
        let failed = section.finish_save(Err(RecordingsFolderError::NotSaved(
            "the disk is full".into(),
        )));
        assert_eq!(failed, None);
        assert_eq!(section.saved, Some(take));
        assert_eq!(
            section.notice.as_ref().map(|n| n.text(Language::English)),
            Some("Could not save the pattern: the disk is full.".into())
        );
        section.finish_save(Err(RecordingsFolderError::Unavailable));
        assert_eq!(
            section.notice.as_ref().map(|n| n.text(Language::English)),
            Some("File name patterns cannot be saved in this build.".into())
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
        for language in Language::ALL {
            let help = text(Key::NamesHelp, language);
            for line in [
                help,
                text(Key::NamesReading, language),
                text(Key::NamesSaved, language),
            ] {
                assert!(line.starts_with(char::is_uppercase), "{line}");
                assert!(line.ends_with('.') || line.ends_with('…'), "{line}");
            }
            for token in openrecord_domain::naming::Token::ALL {
                assert!(help.contains(token.as_str()), "{}", token.as_str());
            }
        }
    }

    const ERRORS: [TemplateError; 6] = [
        TemplateError::Empty,
        TemplateError::TooLong,
        TemplateError::ForbiddenCharacter,
        TemplateError::ControlCharacter,
        TemplateError::UnmatchedBrace,
        TemplateError::UnknownToken,
    ];

    #[test]
    fn a_pattern_error_reads_in_english_as_the_domain_says_it() {
        for error in ERRORS {
            let key = template_error_key(error);
            assert_eq!(text(key, Language::English), error.to_string());
            assert_ne!(text(key, Language::French), error.to_string(), "{error:?}");
        }
    }

    #[test]
    fn the_section_speaks_french() {
        let fr = Language::French;
        assert_eq!(text(Key::NamesSection, fr), "Noms de fichiers");
        assert_eq!(
            text(template_error_key(TemplateError::Empty), fr),
            "Saisissez un modèle de nom de fichier."
        );
        assert_eq!(
            NamesNotice::NotSaved("disk error".into()).text(fr),
            "Impossible d’enregistrer le modèle\u{a0}: disk error."
        );
        assert_eq!(
            fill(Key::NamesExample, fr, &[("name", "Prise 001.mp4")]),
            "Par exemple\u{a0}: Prise 001.mp4"
        );
    }
}
