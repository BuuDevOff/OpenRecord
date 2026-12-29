//! The Output section of the Recording page (ADR-0149): the format
//! recordings are written in (ADR-0123) and their codec (ADR-0343, in
//! `codec.rs`), the replay buffer's length and
//! memory cap (ADR-0121), and whether finished recordings are converted
//! to a classic MP4 on their own (ADR-0122).
//!
//! The choices come from the preferences port and are saved
//! through it, on the background executor, one save at a time. The
//! format and the conversion are saved as soon as they are picked; the
//! replay fields are checked as they are typed and saved with Save or
//! Enter. The next recording reads the format; a recording that runs
//! keeps its own. The section speaks the interface's language
//! (ADR-0118).

use crate::views::settings::page::{section_title, settings_panel};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Div, Entity, Focusable, FontWeight, SharedString, Stateful,
};
use gpui::{Subscription, WeakEntity};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::{PreferencesStore, ReplayPreferences};
use openrecord_application::ports::recorder::{RecordingCodec, RecordingContainer};
use openrecord_application::services::remux::AutoRemux;

use crate::components::{
    button, choice, field, ButtonKind, FieldMessage, FieldState, OnChange, TextInput,
    TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::production::actions::SAVE_CLIP;
use crate::views::production::hotkeys::{shown_shortcut, BackgroundShortcuts};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::{program_facts, SettingsView};

/// Room in a replay field: more than any valid value, so that a long
/// paste is reported rather than cut to a number that passes.
const FIELD_BYTES: usize = 16;

/// The focus names of the section's controls, in Tab order.
pub(in crate::views::settings) const CONTAINER_FOCUS: &str = "recording-output-container";
/// The replay buffer's Save button.
pub(in crate::views::settings) const REPLAY_SAVE: &str = "recording-output-replay-save";
/// The replay buffer's Use defaults button.
pub(in crate::views::settings) const REPLAY_DEFAULTS: &str = "recording-output-replay-default";
/// The choice of clips without a recording.
pub(in crate::views::settings) const CLIPS_FOCUS: &str = "recording-output-clips";
/// The automatic conversion's choice.
pub(in crate::views::settings) const REMUX_FOCUS: &str = "recording-output-remux";

/// The automatic conversion's choices, in the order they are offered.
pub(in crate::views::settings) const REMUX_CHOICES: [AutoRemux; 2] =
    [AutoRemux::Off, AutoRemux::To(Container::Mp4)];

/// Which replay field a problem is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum ReplayField {
    /// The length, in seconds.
    Seconds,
    /// The memory cap, in MB.
    Memory,
}

/// Why typed replay values cannot be saved, and in which field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) struct ReplayProblem {
    pub(in crate::views::settings) field: ReplayField,
    pub(in crate::views::settings) message: Key,
}

/// The replay values typed as `seconds` and `memory`, or the first
/// problem found, the length first.
pub(in crate::views::settings) fn parse_replay(
    seconds: &str,
    memory: &str,
) -> Result<ReplayPreferences, ReplayProblem> {
    let number = |typed: &str, field, low: u32, high: u32, out_of_range| {
        let typed = typed.trim();
        if typed.is_empty() || !typed.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ReplayProblem {
                field,
                message: Key::ReplayNotANumber,
            });
        }
        // Digits only: a parse can fail only on a number too large.
        typed
            .parse::<u32>()
            .ok()
            .filter(|value| (low..=high).contains(value))
            .ok_or(ReplayProblem {
                field,
                message: out_of_range,
            })
    };
    let seconds = number(
        seconds,
        ReplayField::Seconds,
        1,
        ReplayPreferences::MAX_SECONDS,
        Key::ReplaySecondsOutOfRange,
    )?;
    let max_mib = number(
        memory,
        ReplayField::Memory,
        ReplayPreferences::MIN_MIB,
        ReplayPreferences::MAX_MIB,
        Key::ReplayMemoryOutOfRange,
    )?;
    Ok(ReplayPreferences { seconds, max_mib })
}

/// A choice of the section, to save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum OutputChoice {
    /// The format of the next recordings.
    Container(RecordingContainer),
    /// The codec of the next recordings.
    Codec(RecordingCodec),
    /// The replay buffer's length and cap.
    Replay(ReplayPreferences),
    /// Whether clips are kept with no recording and no stream.
    Clips(bool),
    /// The automatic conversion.
    Remux(AutoRemux),
}

/// A line under the section: what happened, said in the language of the
/// moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::settings) enum OutputNotice {
    /// The choice was saved.
    Saved,
    /// The choice was not saved, for a reason the port gave.
    NotSaved(String),
}

impl OutputNotice {
    /// What the line says in `language`.
    pub(in crate::views::settings) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::OutputSaved, language).to_owned(),
            Self::NotSaved(reason) => fill(
                Key::OutputNotSaved,
                language,
                &[("reason", reason.as_str())],
            ),
        }
    }
}

/// The choices as saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::views::settings) struct OutputChoices {
    pub(in crate::views::settings) container: RecordingContainer,
    pub(in crate::views::settings) codec: RecordingCodec,
    pub(in crate::views::settings) replay: ReplayPreferences,
    pub(in crate::views::settings) clips: bool,
    pub(in crate::views::settings) remux: AutoRemux,
}

impl OutputChoices {
    /// These choices with `choice` made.
    fn with(mut self, choice: OutputChoice) -> Self {
        match choice {
            OutputChoice::Container(container) => self.container = container,
            OutputChoice::Codec(codec) => self.codec = codec,
            OutputChoice::Replay(replay) => self.replay = replay,
            OutputChoice::Clips(clips) => self.clips = clips,
            OutputChoice::Remux(remux) => self.remux = remux,
        }
        self
    }
}

/// The two replay fields and their subscriptions, which live and die
/// with them.
#[derive(Debug)]
struct ReplayFields {
    seconds: Entity<TextInput>,
    memory: Entity<TextInput>,
    /// The language their accessible names are in.
    language: Language,
    _events: [Subscription; 2],
}

/// The section's state.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct OutputSection {
    /// The choices in use, as last read or saved; `None` until the first
    /// answer.
    saved: Option<OutputChoices>,
    /// A read is in flight.
    reading: bool,
    /// The choice being saved.
    saving: Option<OutputChoice>,
    /// The replay fields, made once the choices are read.
    fields: Option<ReplayFields>,
    /// The line under the section.
    notice: Option<OutputNotice>,
    /// Save or Use defaults of the replay was pressed: once the save
    /// answers, the button may be gone, so the keyboard goes back to the
    /// length field.
    refocus: bool,
    /// The page waits, or waited, for the encoders to be listed.
    pub(super) waits_for_encoders: bool,
}

impl OutputSection {
    /// Whether nothing was read and nothing asked yet.
    fn needs_read(&self) -> bool {
        self.saved.is_none() && !self.reading
    }

    /// What the controls show: the choice being saved over what is saved.
    pub(in crate::views::settings) fn shown(&self) -> Option<OutputChoices> {
        let saved = self.saved?;
        Some(self.saving.map_or(saved, |choice| saved.with(choice)))
    }

    /// Begin saving `choice`. Returns `false` when it changes nothing, or
    /// when another save is in flight.
    pub(in crate::views::settings) fn begin_save(&mut self, choice: OutputChoice) -> bool {
        let Some(saved) = self.saved else {
            return false;
        };
        if self.saving.is_some() || saved.with(choice) == saved {
            return false;
        }
        self.saving = Some(choice);
        self.notice = None;
        true
    }

    /// The save of `choice` returned `result`.
    pub(in crate::views::settings) fn finish_save(
        &mut self,
        choice: OutputChoice,
        result: Result<(), String>,
    ) {
        self.saving = None;
        match result {
            Ok(()) => {
                self.saved = self.saved.map(|saved| saved.with(choice));
                self.notice = Some(OutputNotice::Saved);
            }
            Err(reason) => self.notice = Some(OutputNotice::NotSaved(reason)),
        }
    }

    /// The choices were read as `choices`.
    #[cfg(test)]
    pub(in crate::views::settings) fn set_read(&mut self, choices: OutputChoices) {
        self.saved = Some(choices);
    }

    /// The notice under the section.
    #[cfg(test)]
    pub(in crate::views::settings) fn notice(&self) -> Option<&OutputNotice> {
        self.notice.as_ref()
    }

    /// The replay length field and the memory field, once made.
    #[cfg(test)]
    pub(in crate::views::settings) fn inputs(&self) -> Option<[&Entity<TextInput>; 2]> {
        self.fields
            .as_ref()
            .map(|fields| [&fields.seconds, &fields.memory])
    }
}

/// Save `choice` through `preferences`, as kept: a default is kept as no
/// choice, as the other preferences are.
fn store(preferences: &dyn PreferencesStore, choice: OutputChoice) -> Result<(), String> {
    match choice {
        OutputChoice::Container(container) => preferences.save_recording_container(
            (container != RecordingContainer::default()).then_some(container),
        ),
        OutputChoice::Codec(codec) => preferences.save_recording_codec(codec),
        OutputChoice::Replay(replay) => preferences
            .save_replay_preferences((replay != ReplayPreferences::DEFAULT).then_some(replay)),
        OutputChoice::Clips(on) => preferences.save_clipping(on),
        OutputChoice::Remux(remux) => preferences.save_auto_remux(remux),
    }
    .map_err(|error| error.to_string())
}

/// The saved choices. One that cannot be read shows its default, which
/// is also what the app then uses.
fn load(preferences: &dyn PreferencesStore) -> OutputChoices {
    OutputChoices {
        container: preferences
            .recording_container()
            .ok()
            .flatten()
            .unwrap_or_default(),
        codec: preferences.recording_codec().unwrap_or_default(),
        replay: preferences
            .replay_preferences()
            .ok()
            .flatten()
            .unwrap_or_default(),
        clips: preferences.clipping().unwrap_or_default(),
        remux: preferences.auto_remux().unwrap_or_default(),
    }
}

/// How the automatic conversion `choice` is offered in `language`.
pub(in crate::views::settings) fn remux_label(
    choice: AutoRemux,
    language: Language,
) -> &'static str {
    match choice {
        AutoRemux::Off => text(Key::RemuxOff, language),
        AutoRemux::To(_) => text(Key::RemuxClassicMp4, language),
    }
}

impl SettingsView {
    /// Read the saved choices on the background executor.
    fn read_output_choices(&mut self, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.recording.output.reading = true;
        cx.spawn(async move |this, cx| {
            let choices = cx
                .background_executor()
                .spawn(async move { load(preferences.as_ref()) })
                .await;
            this.update(cx, |view, cx| {
                view.recording.output.reading = false;
                view.make_replay_fields(choices.replay, cx);
                view.recording.output.saved = Some(choices);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A choice was saved from elsewhere: a page that was read is read
    /// again; the others are as they are shown.
    pub(in crate::views) fn recording_choices_changed(&mut self, cx: &mut Context<'_, Self>) {
        if self.recording.output.saved.is_some() {
            self.read_output_choices(cx);
        }
    }

    /// New replay fields holding `replay`.
    fn make_replay_fields(&mut self, replay: ReplayPreferences, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let make = |value: u32, label: Key, cx: &mut Context<'_, Self>| {
            cx.new(|cx| {
                TextInput::plain("", text(label, language), FIELD_BYTES, cx)
                    .with_text(&value.to_string())
            })
        };
        let seconds = make(replay.seconds, Key::ReplaySecondsLabel, cx);
        let memory = make(replay.max_mib, Key::ReplayMemoryLabel, cx);
        let subscribe = |input: &Entity<TextInput>, cx: &mut Context<'_, Self>| {
            cx.subscribe(input, |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submitted => view.save_typed_replay(cx),
                TextInputEvent::Changed => {
                    view.recording.output.notice = None;
                    view.mark_replay_fields(cx);
                    cx.notify();
                }
                TextInputEvent::Cancelled => {}
            })
        };
        let events = [subscribe(&seconds, cx), subscribe(&memory, cx)];
        self.recording.output.fields = Some(ReplayFields {
            seconds,
            memory,
            language,
            _events: events,
        });
    }

    /// The typed replay values: the length's text, the memory's text.
    fn typed_replay(&self, cx: &App) -> Option<(String, String)> {
        let fields = self.recording.output.fields.as_ref()?;
        Some((
            fields.seconds.read(cx).text().to_owned(),
            fields.memory.read(cx).text().to_owned(),
        ))
    }

    /// Show which replay field holds a problem.
    fn mark_replay_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some((seconds, memory)) = self.typed_replay(cx) else {
            return;
        };
        let wrong = parse_replay(&seconds, &memory)
            .err()
            .map(|problem| problem.field);
        let Some(fields) = self.recording.output.fields.as_ref() else {
            return;
        };
        for (input, field) in [
            (&fields.seconds, ReplayField::Seconds),
            (&fields.memory, ReplayField::Memory),
        ] {
            let state = if wrong == Some(field) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }

    /// Save the typed replay values, if they can be used.
    fn save_typed_replay(&mut self, cx: &mut Context<'_, Self>) {
        let Some((seconds, memory)) = self.typed_replay(cx) else {
            return;
        };
        // The fields already show why values are refused.
        if let Ok(replay) = parse_replay(&seconds, &memory) {
            self.save_output(OutputChoice::Replay(replay), cx);
        }
    }

    /// Save `choice` on the background executor.
    pub(in crate::views::settings) fn save_output(
        &mut self,
        choice: OutputChoice,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        if !self.recording.output.begin_save(choice) {
            self.recording.output.refocus = false;
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { store(preferences.as_ref(), choice) })
                .await;
            this.update(cx, |view, cx| {
                let saved = result.is_ok();
                view.recording.output.finish_save(choice, result);
                if saved && choice == OutputChoice::Clips(true) {
                    // The key is pressed with a game in front.
                    BackgroundShortcuts::get(cx).update(cx, |shortcuts, cx| {
                        shortcuts.set_clips(cx);
                    });
                }
                if let (true, OutputChoice::Replay(replay)) = (saved, choice) {
                    let typed = view
                        .typed_replay(cx)
                        .and_then(|(seconds, memory)| parse_replay(&seconds, &memory).ok());
                    // Use defaults replaces what is typed; a saved edit
                    // keeps the fields as they are.
                    if typed != Some(replay) {
                        view.make_replay_fields(replay, cx);
                    }
                }
                if std::mem::take(&mut view.recording.output.refocus) {
                    if let Some(fields) = view.recording.output.fields.as_ref() {
                        view.pending_focus = Some(fields.seconds.read(cx).focus_handle(cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Output section.
    pub(in crate::views::settings) fn output_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.recording.output.needs_read() {
            self.read_output_choices(cx);
        }
        let language = locale::language(cx);
        let panel = settings_panel(palette).child(section_title(
            text(Key::OutputSection, language),
            None,
            palette,
        ));
        let Some(shown) = self.recording.output.shown() else {
            return panel.child(note(text(Key::OutputReading, language), palette));
        };
        let view = cx.entity().downgrade();
        let container = self.container_choice(shown.container, &view, language, palette, cx);
        let codec = self.recording_codec_choice(shown, &view, language, palette, cx);
        let replay = self.replay_fields(palette, cx);
        let remux = self.remux_choice(shown.remux, &view, language, palette, cx);
        let notice = self.recording.output.notice.as_ref().map(|notice| {
            let said = notice.text(language);
            match notice {
                OutputNotice::Saved => note(said, palette).into_any_element(),
                OutputNotice::NotSaved(_) => {
                    error_note("recording-output-problem", said, palette).into_any_element()
                }
            }
        });
        panel
            .child(container)
            .children(codec)
            .child(replay)
            .child(remux)
            .children(notice)
    }

    /// The format of the next recordings.
    fn container_choice(
        &mut self,
        current: RecordingContainer,
        view: &WeakEntity<Self>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = RecordingContainer::ALL
            .iter()
            .map(|container| {
                SharedString::new_static(match container {
                    RecordingContainer::ClassicMp4 => text(Key::RemuxClassicMp4, language),
                    other => other.choice_name(),
                })
            })
            .collect();
        let selected = RecordingContainer::ALL
            .iter()
            .position(|container| *container == current)
            .unwrap_or_default();
        let on_select = chooser(view, |index| {
            RecordingContainer::ALL
                .get(index)
                .copied()
                .map(OutputChoice::Container)
        });
        let focus = self.focus.get(CONTAINER_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::OutputContainerLabel, language);
        let choices = choice(
            "recording-container",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(title);
        let mut column =
            labelled(title, choices).child(note(text(Key::OutputContainerHelp, language), palette));
        if current == RecordingContainer::WebM {
            column = column.child(note(text(Key::OutputWebmHelp, language), palette));
        }
        column
    }

    /// Whether the next recordings, alone, have an encoder of their own,
    /// which does not fill the replay buffer.
    fn next_in_own_codec(&self, cx: &Context<'_, Self>) -> bool {
        self.recording.output.shown().is_some_and(|choices| {
            let av1 = cx
                .try_global::<UiServices>()
                .and_then(|services| services.output_encoder.records_av1());
            choices.in_own_codec(av1 == Some(true))
        })
    }

    /// The replay buffer's two fields and their buttons.
    fn replay_fields(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let Some(fields) = self.recording.output.fields.as_mut() else {
            return div();
        };
        let (seconds_input, memory_input) = (fields.seconds.clone(), fields.memory.clone());
        if fields.language != language {
            // The language changed since the fields were made: rename them.
            fields.language = language;
            for (input, label) in [
                (&seconds_input, Key::ReplaySecondsLabel),
                (&memory_input, Key::ReplayMemoryLabel),
            ] {
                input.update(cx, |input, cx| {
                    input.set_labels("", text(label, language), cx);
                });
            }
        }
        let (seconds, memory) = self.typed_replay(cx).unwrap_or_default();
        let parsed = parse_replay(&seconds, &memory);
        let message = |field, help: Key| match parsed {
            Err(problem) if problem.field == field => {
                FieldMessage::Error(text(problem.message, language).into())
            }
            _ => FieldMessage::Help(text(help, language).into()),
        };
        let output = &self.recording.output;
        let idle = output.saving.is_none();
        let saved = output.saved.map(|saved| saved.replay);
        let can_save = idle && parsed.is_ok_and(|replay| Some(replay) != saved);
        let can_reset = idle
            && !(parsed == Ok(ReplayPreferences::DEFAULT)
                && saved == Some(ReplayPreferences::DEFAULT));
        let source = program_facts::replay_source(program_facts::current(cx))
            .or(self.next_in_own_codec(cx).then_some(Key::ReplayStreamOnly));
        let stream_only = source.map(|key| {
            note(text(key, language), palette)
                .debug_selector(|| "recording-replay-stream-only".to_owned())
        });
        let save = self.output_button(
            REPLAY_SAVE,
            text(Key::CommonSave, language),
            can_save,
            palette,
            cx,
        );
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| {
                view.recording.output.refocus = true;
                view.save_typed_replay(cx);
            }))
        } else {
            save
        };
        let reset = self.output_button(
            REPLAY_DEFAULTS,
            text(Key::SpaceUseDefaults, language),
            can_reset,
            palette,
            cx,
        );
        let reset = if can_reset {
            reset.on_click(cx.listener(|view, _, _, cx| {
                view.recording.output.refocus = true;
                view.save_output(OutputChoice::Replay(ReplayPreferences::DEFAULT), cx);
            }))
        } else {
            reset
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::ReplaySection, language)),
            )
            .children(stream_only)
            .child(field(
                text(Key::ReplaySecondsLabel, language),
                seconds_input,
                message(ReplayField::Seconds, Key::ReplaySecondsHelp),
                palette,
            ))
            .child(field(
                text(Key::ReplayMemoryLabel, language),
                memory_input,
                message(ReplayField::Memory, Key::ReplayMemoryHelp),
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
    }

    /// Whether the last moments are kept with no recording and no stream
    /// (ADR-0364), first in the Saved clips section; `None` where this
    /// build cannot, and until the choices were read.
    pub(super) fn clips_choice(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        cx.try_global::<UiServices>()?.media.clips.as_ref()?;
        let on = self.recording.output.shown()?.clips;
        let language = locale::language(cx);
        let view = &cx.entity().downgrade();
        let labels =
            [Key::ClipsOff, Key::ClipsOn].map(|key| SharedString::new_static(text(key, language)));
        let on_select = chooser(view, |index| Some(OutputChoice::Clips(index == 1)));
        let focus = self.focus.get(CLIPS_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::ClipsLabel, language);
        let choices = choice(
            "recording-clips",
            &labels,
            usize::from(on),
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(title);
        let help = fill(
            Key::ClipsHelp,
            language,
            &[("shortcut", &shown_shortcut(cx, SAVE_CLIP).label)],
        );
        Some(labelled(title, choices).child(note(help, palette)))
    }

    /// Whether finished recordings are converted on their own.
    fn remux_choice(
        &mut self,
        current: AutoRemux,
        view: &WeakEntity<Self>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = REMUX_CHOICES
            .iter()
            .map(|choice| SharedString::new_static(remux_label(*choice, language)))
            .collect();
        let selected = REMUX_CHOICES
            .iter()
            .position(|choice| *choice == current)
            .unwrap_or_default();
        let on_select = chooser(view, |index| {
            REMUX_CHOICES.get(index).copied().map(OutputChoice::Remux)
        });
        let focus = self.focus.get(REMUX_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::RemuxLabel, language);
        let choices = choice(
            "recording-remux",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(title);
        let in_vp9 = self
            .recording
            .output
            .shown()
            .is_some_and(OutputChoices::in_vp9);
        labelled(title, choices)
            .child(note(text(Key::RemuxHelp, language), palette))
            .children((in_vp9 && current != AutoRemux::Off).then(|| {
                note(text(Key::RemuxNotVp9, language), palette)
                    .debug_selector(|| "recording-remux-not-vp9".to_owned())
            }))
    }

    fn output_button(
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

/// A segmented control's handler: saves the choice `pick` gives for the
/// option picked.
pub(super) fn chooser(
    view: &WeakEntity<SettingsView>,
    pick: impl Fn(usize) -> Option<OutputChoice> + 'static,
) -> OnChange<usize> {
    let view = view.clone();
    Rc::new(move |index: usize, _, cx| {
        if let Some(choice) = pick(index) {
            // The view only goes away with its window.
            let _ = view.update(cx, |view, cx| view.save_output(choice, cx));
        }
    })
}

/// `control` under its title.
pub(super) fn labelled(title: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(control)
}

/// The preferences port, if the services are wired.
fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}
