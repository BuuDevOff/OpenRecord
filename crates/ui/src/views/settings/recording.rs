//! The Recording page of the Settings tab: the folder recordings go to
//! (ADR-0027). It shows the folder the next recording goes to and which
//! rule named it, and offers Choose…, Use default and Open folder. The
//! File names section below it is `recording_names`, and the Output
//! section (the recording format, the replay buffer and the automatic
//! conversion, ADR-0149) is `recording/output.rs`, the File splitting
//! section (ADR-0176) `recording/split.rs`, and the Canvases and tracks
//! section (ADR-0191) `recording_selection.rs`.
//!
//! The folder comes from the recordings folder port as plain values.
//! Every port call and every look at the disk runs on the background
//! executor, and the system folder dialog picks the folder. The page shows
//! the path, on the user's own screen; nothing here logs it.
//!
//! The whole page, with its File names and Disk space sections, speaks
//! the interface's language (ADR-0118): its strings come from the
//! catalog, and what happened is kept rather than a sentence, so a change
//! of language shows at the next frame.

use crate::views::settings::page::{category_header, section_title, settings_panel};
use std::path::PathBuf;
use std::sync::Arc;

use super::appearance::preferences_persistence;
use super::page::{column, error_note, note, page_note};
use super::{program_facts, SettingsCategory, SettingsView};
use crate::components::{button, ButtonKind};
use crate::locale::{self, fill, text, Key, Language, Reason};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::{Persistence, UiServices};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, FontWeight, Role, SharedString, Stateful,
};
use openrecord_application::ports::recorder::RecordingContainer;
use openrecord_application::ports::recordings_folder::{
    FolderProblem, FolderSource, RecordingsFolderError, RecordingsFolderSettings,
    RecordingsFolderState,
};

mod clip_background;
mod clip_canvases;
mod clip_disk;
mod clip_games;
#[cfg(test)]
mod clip_games_tests;
mod clip_space;
mod clips;
#[cfg(test)]
mod clips_tests;
mod codec;
#[cfg(test)]
mod codec_tests;
mod output;
#[cfg(test)]
mod output_tests;
// Outside the folder the catalog check covers, until its sentences are
// on the catalog (ADR-0191).
#[path = "recording_selection.rs"]
mod selection;
pub(in crate::views) use self::selection::routed_tracks;
/// The title of the canvases and tracks section, which Settings search
/// finds.
pub(super) use self::selection::TITLE as SELECTION_TITLE;
#[cfg(test)]
#[path = "recording_selection_tests.rs"]
mod selection_tests;
mod split;
#[cfg(test)]
mod split_tests;

/// A button of the page: what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FolderAction {
    /// Pick another folder in the system dialog.
    Choose,
    /// Go back to the default folder.
    Reset,
    /// Open the folder in the file manager.
    Open,
}

impl FolderAction {
    const ALL: [Self; 3] = [Self::Choose, Self::Reset, Self::Open];

    fn label(self, language: Language) -> &'static str {
        let key = match self {
            Self::Choose => Key::FolderChoose,
            Self::Reset => Key::CommonUseDefault,
            Self::Open => Key::FolderOpen,
        };
        text(key, language)
    }

    fn description(self, language: Language) -> &'static str {
        let key = match self {
            Self::Choose => Key::FolderChooseDescription,
            Self::Reset => Key::FolderResetDescription,
            Self::Open => Key::FolderOpenDescription,
        };
        text(key, language)
    }

    fn index(self) -> u64 {
        match self {
            Self::Choose => 0,
            Self::Reset => 1,
            Self::Open => 2,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Choose => "recording-folder-choose",
            Self::Reset => "recording-folder-reset",
            Self::Open => "recording-folder-open",
        }
    }
}

/// A line under the folder. It keeps what happened rather than a
/// sentence, so it is said in the language of the moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FolderMessage {
    /// The folder dialog could not be shown. Its error is not repeated:
    /// it may hold a path, and says nothing the user can act on.
    DialogFailed,
    /// An action failed: announced, in the error colour.
    Failed(FolderAction, RecordingsFolderError),
    /// Something to know, said calmly.
    Note(Key),
}

impl FolderMessage {
    /// What the line says in `language`.
    fn text(&self, language: Language) -> String {
        match self {
            Self::DialogFailed => text(Key::FolderDialogFailed, language).to_owned(),
            Self::Failed(action, error) => problem_text(*action, error, language),
            Self::Note(key) => text(*key, language).to_owned(),
        }
    }
}

/// The page's state.
#[derive(Debug, Default)]
pub(super) struct RecordingPage {
    /// The folder as last read, or why it could not be read; `None` until
    /// the first answer.
    state: Option<Result<RecordingsFolderState, RecordingsFolderError>>,
    /// The action in flight.
    busy: Option<FolderAction>,
    /// The line under the folder.
    message: Option<FolderMessage>,
    /// A read is in flight.
    reading: bool,
    /// Bumped by every read and every action: a read answers only if
    /// nothing was issued after it.
    issued: u64,
    /// The Output section.
    output: output::OutputSection,
    /// The File splitting section.
    split: split::SplitSection,
    /// The Canvases and tracks section.
    selection: selection::SelectionSection,
    /// The Saved clips section.
    clips: clips::ClipsSection,
    /// Its part about games.
    games: clip_games::GamesPart,
    /// Its part about space.
    limit: clip_space::LimitPart,
    /// Its part about the start with the system.
    start: clip_background::StartPart,
}

impl RecordingPage {
    /// The page is left: what other pages change is read again when it
    /// comes back.
    pub(super) fn leave(&mut self) {
        self.selection.leave();
        self.clips.leave();
        self.games.leave();
        self.start.leave();
    }

    /// The format the next recording is written in, as the Output section
    /// shows it.
    pub(super) fn container(&self) -> RecordingContainer {
        self.output
            .shown()
            .map_or_else(RecordingContainer::default, |choices| choices.container)
    }

    /// Whether the page has nothing to show and nothing asked yet.
    fn needs_read(&self) -> bool {
        self.state.is_none() && !self.reading
    }

    /// A read is issued. Returns its number.
    fn begin_read(&mut self) -> u64 {
        self.issued += 1;
        self.reading = true;
        self.issued
    }

    /// The read numbered `read` answered `result`. Returns whether what
    /// is shown changed.
    fn apply_read(
        &mut self,
        read: u64,
        result: Result<RecordingsFolderState, RecordingsFolderError>,
    ) -> bool {
        if read != self.issued {
            return false;
        }
        self.reading = false;
        let state = Some(result);
        if self.state == state {
            return false;
        }
        self.state = state;
        true
    }

    /// Begin `action`. Returns `false` when another one is in flight.
    fn begin(&mut self, action: FolderAction) -> bool {
        if self.busy.is_some() {
            return false;
        }
        self.issued += 1;
        self.reading = false;
        self.busy = Some(action);
        self.message = None;
        true
    }

    /// The dialog was closed without a folder.
    fn cancelled(&mut self) {
        self.busy = None;
    }

    /// The folder dialog could not be shown.
    fn dialog_failed(&mut self) {
        self.busy = None;
        self.message = Some(FolderMessage::DialogFailed);
    }

    /// Choose or Use default returned `result`.
    fn finish(
        &mut self,
        action: FolderAction,
        result: Result<RecordingsFolderState, RecordingsFolderError>,
    ) {
        self.busy = None;
        match result {
            Ok(state) => {
                self.state = Some(Ok(state));
                self.message = None;
            }
            Err(error) => {
                self.message = Some(FolderMessage::Failed(action, error));
            }
        }
    }

    /// Open folder looked for the folder named by `source`: it is there
    /// when `found`, and was opened.
    fn finish_open(&mut self, found: bool, source: FolderSource) {
        self.busy = None;
        let missing = match source {
            FolderSource::Default => Key::FolderDefaultNotMade,
            FolderSource::Chosen | FolderSource::Override => Key::FolderChosenMissing,
        };
        self.message = (!found).then_some(FolderMessage::Note(missing));
    }

    /// The folder to open, and the rule that named it.
    fn openable(&self) -> Option<(PathBuf, FolderSource)> {
        let Some(Ok(state)) = &self.state else {
            return None;
        };
        state.folder.clone().map(|folder| (folder, state.source))
    }
}

/// The key of `problem`'s sentence. In English it reads as the port's
/// own text.
pub(super) fn problem_key(problem: FolderProblem) -> Key {
    match problem {
        FolderProblem::NoFolder => Key::FolderProblemNoFolder,
        FolderProblem::SettingUnreadable => Key::FolderProblemSettingUnreadable,
        FolderProblem::Unavailable => Key::FolderProblemUnavailable,
        FolderProblem::NotAFolder => Key::FolderProblemNotAFolder,
        FolderProblem::Denied => Key::FolderProblemDenied,
        FolderProblem::Protected => Key::FolderProblemProtected,
        FolderProblem::ReadOnly => Key::FolderProblemReadOnly,
        FolderProblem::Full => Key::FolderProblemFull,
        FolderProblem::NotMade => Key::FolderProblemNotMade,
        FolderProblem::NotWritable => Key::FolderProblemNotWritable,
    }
}

/// `error` in one sentence of `language`. A reason the adapter wrote
/// itself (`NotSaved`) keeps its own words when the catalog has no others.
fn error_text(error: &RecordingsFolderError, language: Language) -> String {
    match error {
        RecordingsFolderError::Problem(problem) => text(problem_key(*problem), language).to_owned(),
        RecordingsFolderError::NotSaved(reason) => Reason::from(reason.clone()).said_in(language),
        RecordingsFolderError::Unavailable => text(Key::FolderUnavailable, language).to_owned(),
    }
}

/// What the page says when `action` failed with `error`.
fn problem_text(action: FolderAction, error: &RecordingsFolderError, language: Language) -> String {
    match error {
        RecordingsFolderError::Problem(problem) => fill(
            Key::FolderRefused,
            language,
            &[("problem", text(problem_key(*problem), language))],
        ),
        RecordingsFolderError::NotSaved(reason) => {
            let key = match action {
                FolderAction::Reset => Key::FolderNotSavedDefault,
                FolderAction::Choose | FolderAction::Open => Key::FolderNotSavedChosen,
            };
            fill(key, language, &[("reason", reason.as_str())])
        }
        RecordingsFolderError::Unavailable => error_text(error, language),
    }
}

/// The folder section as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FolderView {
    /// The folder, or what stands in its place.
    pub path: SharedString,
    /// Which rule named it, in one sentence.
    pub origin: &'static str,
    /// The actions that can be pressed now.
    pub enabled: [bool; 3],
}

impl FolderView {
    /// The section for `state` (`None` until the first read) while `busy`
    /// is in flight, in `language`.
    pub fn new(
        state: Option<&Result<RecordingsFolderState, RecordingsFolderError>>,
        busy: Option<FolderAction>,
        language: Language,
    ) -> Self {
        let idle = busy.is_none();
        match state {
            None => Self {
                path: text(Key::FolderReading, language).into(),
                origin: "",
                enabled: [false; 3],
            },
            Some(Err(error)) => Self {
                path: error_text(error, language).into(),
                origin: text(Key::FolderOriginUnreadable, language),
                enabled: [idle, idle, false],
            },
            Some(Ok(state)) => Self {
                path: state.folder.as_ref().map_or_else(
                    || text(Key::FolderNone, language).into(),
                    |folder| folder.display().to_string().into(),
                ),
                origin: origin(state, language),
                enabled: [
                    idle,
                    idle && state.chosen.is_some(),
                    idle && state.folder.is_some(),
                ],
            },
        }
    }

    /// Whether `action` can be pressed.
    pub fn is_enabled(&self, action: FolderAction) -> bool {
        FolderAction::ALL
            .iter()
            .position(|each| *each == action)
            .is_some_and(|index| self.enabled[index])
    }
}

/// Which rule named the folder of `state`, in one sentence of `language`.
fn origin(state: &RecordingsFolderState, language: Language) -> &'static str {
    let key = match (state.source, state.folder.is_some()) {
        (FolderSource::Override, _) => Key::FolderOriginOverride,
        (FolderSource::Chosen, _) => Key::FolderOriginChosen,
        (FolderSource::Default, true) => Key::FolderOriginDefault,
        (FolderSource::Default, false) => Key::FolderOriginNoVideos,
    };
    text(key, language)
}

/// Said under a page's title when its choices last until the app closes
/// only.
pub(super) fn memory_note(cx: &App, palette: &Palette) -> Option<Div> {
    (preferences_persistence(cx) == Persistence::Memory).then(|| {
        page_note(
            text(Key::RecordingNoteMemory, locale::language(cx)),
            palette,
        )
    })
}

impl SettingsView {
    /// The Recording page.
    pub(super) fn render_recording(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        if self.recording.needs_read() {
            self.read_recording_folder(cx);
        }
        let language = locale::language(cx);
        column()
            .child(category_header(
                SettingsCategory::Recording,
                language,
                palette,
            ))
            .wides(memory_note(cx, palette))
            .wides(
                Some(program_facts::recorded_picture(program_facts::current(cx)))
                    .filter(|fact| *fact == Key::RecordingFactDisplay)
                    .map(|fact| page_note(text(fact, language), palette)),
            )
            .child(self.folder_section(palette, cx))
            .child(self.names_section(palette, cx))
            .child(self.space_section(palette, cx))
            .child(self.output_section(palette, cx))
            .children(self.clips_section(palette, cx))
            .child(self.split_section(palette, cx))
            .child(self.selection_section(palette, cx))
            .children(
                self.sources
                    .read(cx)
                    .is_offered()
                    .then(|| settings_panel(palette).child(self.sources.clone())),
            )
            .into_any_element()
    }

    /// The folder, the rule that named it, the buttons and the message.
    fn folder_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let view = FolderView::new(self.recording.state.as_ref(), self.recording.busy, language);
        let mut buttons = div().flex().flex_wrap().gap(px(spacing::S));
        for action in FolderAction::ALL {
            buttons = buttons.child(self.folder_button(
                action,
                view.is_enabled(action),
                language,
                palette,
                cx,
            ));
        }
        let message = self.recording.message.as_ref().map(|message| {
            let said = message.text(language);
            match message {
                FolderMessage::Note(_) => note(said, palette).into_any_element(),
                FolderMessage::DialogFailed | FolderMessage::Failed(..) => {
                    error_note("recording-folder-problem", said, palette).into_any_element()
                }
            }
        });
        settings_panel(palette)
            .child(section_title(
                text(Key::FolderSection, language),
                None,
                palette,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text(Key::FolderLabel, language)),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(view.origin),
                    ),
            )
            .child(path_box(view.path, palette))
            .child(buttons)
            .children(message)
    }

    /// One of the page's buttons; a disabled one takes no focus.
    fn folder_button(
        &mut self,
        action: FolderAction,
        enabled: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let kind = if action == FolderAction::Choose {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        };
        let label = action.label(language);
        let element = button(action.id(), label, kind, !enabled, palette)
            .role(Role::Button)
            .aria_label(label)
            .aria_description(action.description(language));
        if !enabled {
            return element;
        }
        let focus = self.focus.get("recording-folder", action.index(), cx);
        self.focusable(element, &focus, radius::MD, palette)
            .on_click(cx.listener(move |view, _, _, cx| match action {
                FolderAction::Choose => view.choose_recording_folder(cx),
                FolderAction::Reset => view.reset_recording_folder(cx),
                FolderAction::Open => view.open_recording_folder(cx),
            }))
    }

    /// Read the folder on the background executor.
    pub(super) fn read_recording_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        let read = self.recording.begin_read();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { folders.state() })
                .await;
            this.update(cx, |view, cx| {
                if view.recording.apply_read(read, result) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Ask for a folder, then check and keep it.
    fn choose_recording_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        if !self.recording.begin(FolderAction::Choose) {
            return;
        }
        cx.notify();
        let picked = pick_path(
            OpenRequest::folder(text(Key::FolderPrompt, locale::language(cx))),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let folder = match picked.await {
                Picked::Chosen(folder) => folder,
                // Cancelled, or the dialog went away with the window.
                Picked::Cancelled => {
                    this.update(cx, |view, cx| {
                        view.recording.cancelled();
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                Picked::Failed => {
                    this.update(cx, |view, cx| {
                        view.recording.dialog_failed();
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let result = cx
                .background_executor()
                .spawn(async move { folders.choose(&folder) })
                .await;
            this.update(cx, |view, cx| {
                view.recording.finish(FolderAction::Choose, result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Go back to the default folder.
    fn reset_recording_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(folders) = folders(cx) else {
            return;
        };
        if !self.recording.begin(FolderAction::Reset) {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { folders.reset() })
                .await;
            this.update(cx, |view, cx| {
                view.recording.finish(FolderAction::Reset, result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Open the folder in the file manager, once the background executor
    /// has found it there.
    fn open_recording_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some((folder, source)) = self.recording.openable() else {
            return;
        };
        if !self.recording.begin(FolderAction::Open) {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let looked_up = folder.clone();
            let found = cx
                .background_executor()
                .spawn(async move { looked_up.is_dir() })
                .await;
            this.update(cx, |view, cx| {
                if found {
                    cx.open_with_system(&folder);
                }
                view.recording.finish_open(found, source);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The recordings folder port, if the services are wired.
fn folders(cx: &App) -> Option<Arc<dyn RecordingsFolderSettings>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.recordings_folder))
}

/// The folder's path in a quiet box, wrapped when it is long.
pub(super) fn path_box(path: SharedString, palette: &Palette) -> Div {
    div()
        .px(px(spacing::M))
        .py(px(spacing::S))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(palette.raised)
        .text_size(px(font_size::BODY))
        .child(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: Language = Language::English;
    const FR: Language = Language::French;

    fn state(
        source: FolderSource,
        folder: Option<&str>,
        chosen: Option<&str>,
    ) -> RecordingsFolderState {
        RecordingsFolderState {
            folder: folder.map(PathBuf::from),
            source,
            chosen: chosen.map(PathBuf::from),
        }
    }

    fn default_state() -> RecordingsFolderState {
        state(FolderSource::Default, Some("Videos/Open Record"), None)
    }

    fn chosen_state() -> RecordingsFolderState {
        state(
            FolderSource::Chosen,
            Some("D:/Recordings"),
            Some("D:/Recordings"),
        )
    }

    #[test]
    fn nothing_can_be_pressed_before_the_folder_is_read() {
        let view = FolderView::new(None, None, EN);
        assert_eq!(view.path, "Reading the folder setting…");
        assert_eq!(view.enabled, [false; 3]);
    }

    #[test]
    fn the_default_folder_can_be_changed_and_opened_but_not_reset() {
        let read = Ok(default_state());
        let view = FolderView::new(Some(&read), None, EN);
        assert_eq!(
            view.path,
            PathBuf::from("Videos/Open Record").display().to_string()
        );
        assert!(view.origin.contains("Open Record in your"));
        assert!(view.is_enabled(FolderAction::Choose));
        assert!(!view.is_enabled(FolderAction::Reset));
        assert!(view.is_enabled(FolderAction::Open));
    }

    #[test]
    fn a_chosen_folder_can_be_reset() {
        let read = Ok(chosen_state());
        let view = FolderView::new(Some(&read), None, EN);
        assert_eq!(view.origin, "Chosen by you.");
        assert_eq!(view.enabled, [true; 3]);
        // Nothing can be pressed while an action runs.
        let busy = FolderView::new(Some(&read), Some(FolderAction::Open), EN);
        assert_eq!(busy.enabled, [false; 3]);
    }

    #[test]
    fn a_debug_override_is_said_and_the_choice_can_still_be_reset() {
        let read = Ok(state(
            FolderSource::Override,
            Some("C:/Temp/scratch"),
            Some("D:/Recordings"),
        ));
        let view = FolderView::new(Some(&read), None, EN);
        assert!(view.origin.contains("OPENRECORD_RECORDINGS_DIR"));
        assert_eq!(view.enabled, [true; 3]);
        let without_choice = Ok(state(FolderSource::Override, Some("C:/Temp/scratch"), None));
        assert!(!FolderView::new(Some(&without_choice), None, EN).is_enabled(FolderAction::Reset));
    }

    #[test]
    fn no_folder_at_all_asks_for_one() {
        let read = Ok(state(FolderSource::Default, None, None));
        let view = FolderView::new(Some(&read), None, EN);
        assert_eq!(view.path, "No folder");
        assert!(view.origin.contains("Choose one"));
        assert!(view.is_enabled(FolderAction::Choose));
        assert!(!view.is_enabled(FolderAction::Open));
    }

    #[test]
    fn an_unreadable_setting_says_so_and_can_be_saved_again() {
        let read = Err(RecordingsFolderError::Problem(
            FolderProblem::SettingUnreadable,
        ));
        let view = FolderView::new(Some(&read), None, EN);
        assert_eq!(view.path, "Cannot read the folder setting.");
        assert_eq!(view.enabled, [true, true, false]);
    }

    #[test]
    fn a_refused_folder_is_explained_and_the_shown_folder_stays() {
        let mut page = RecordingPage::default();
        let read = page.begin_read();
        assert!(page.apply_read(read, Ok(default_state())));
        assert!(page.begin(FolderAction::Choose));
        assert!(!page.begin(FolderAction::Reset), "one action at a time");
        page.finish(
            FolderAction::Choose,
            Err(RecordingsFolderError::Problem(FolderProblem::ReadOnly)),
        );
        assert_eq!(
            page.message.as_ref().map(|message| message.text(EN)),
            Some("Could not use that folder. The folder is read-only.".into())
        );
        assert_eq!(page.state, Some(Ok(default_state())));
        // A successful choice replaces the folder and clears the message.
        assert!(page.begin(FolderAction::Choose));
        assert_eq!(page.message, None);
        page.finish(FolderAction::Choose, Ok(chosen_state()));
        assert_eq!(page.state, Some(Ok(chosen_state())));
        assert_eq!(page.busy, None);
    }

    #[test]
    fn a_save_that_fails_says_what_was_not_saved() {
        let error = RecordingsFolderError::NotSaved("the disk is full".into());
        assert_eq!(
            problem_text(FolderAction::Reset, &error, EN),
            "Could not save the default folder: the disk is full."
        );
        assert_eq!(
            problem_text(FolderAction::Choose, &error, EN),
            "Could not save that folder: the disk is full."
        );
        assert!(problem_text(
            FolderAction::Choose,
            &RecordingsFolderError::Unavailable,
            EN
        )
        .ends_with("not available in this build."));
    }

    #[test]
    fn a_read_issued_before_an_action_is_dropped() {
        let mut page = RecordingPage::default();
        assert!(page.needs_read());
        let stale = page.begin_read();
        assert!(!page.needs_read());
        page.begin(FolderAction::Choose);
        page.finish(FolderAction::Choose, Ok(chosen_state()));
        assert!(!page.apply_read(stale, Ok(default_state())));
        assert_eq!(page.state, Some(Ok(chosen_state())));
    }

    #[test]
    fn a_cancelled_or_failed_dialog_frees_the_page() {
        let mut page = RecordingPage::default();
        page.begin(FolderAction::Choose);
        page.cancelled();
        assert_eq!((page.busy, page.message.clone()), (None, None));
        page.begin(FolderAction::Choose);
        page.dialog_failed();
        assert_eq!(page.busy, None);
        assert_eq!(page.message, Some(FolderMessage::DialogFailed));
        assert_eq!(
            FolderMessage::DialogFailed.text(EN),
            "Could not choose a folder: the folder dialog did not open."
        );
    }

    #[test]
    fn opening_a_folder_that_is_not_there_is_said_calmly() {
        let mut page = RecordingPage::default();
        let read = page.begin_read();
        page.apply_read(read, Ok(default_state()));
        let (folder, source) = page.openable().unwrap();
        assert_eq!(folder, PathBuf::from("Videos/Open Record"));
        page.begin(FolderAction::Open);
        page.finish_open(false, source);
        assert_eq!(
            page.message,
            Some(FolderMessage::Note(Key::FolderDefaultNotMade))
        );
        page.begin(FolderAction::Open);
        page.finish_open(false, FolderSource::Chosen);
        assert_eq!(
            page.message,
            Some(FolderMessage::Note(Key::FolderChosenMissing))
        );
        page.begin(FolderAction::Open);
        page.finish_open(true, FolderSource::Chosen);
        assert_eq!(page.message, None);
    }

    #[test]
    fn the_page_says_true_short_sentences() {
        for language in Language::ALL {
            let lines = [
                Key::FolderDefaultNotMade,
                Key::FolderChosenMissing,
                Key::FolderDialogFailed,
                Key::RecordingFactDisplay,
                Key::RecordingNoteMemory,
            ]
            .map(|key| text(key, language));
            for line in lines {
                assert!(line.ends_with('.'), "{line}");
                assert!(line.starts_with(char::is_uppercase), "{line}");
            }
            for action in FolderAction::ALL {
                assert!(action.description(language).ends_with('.'));
            }
        }
        assert!(text(Key::RecordingNoteMemory, EN).contains("resets"));
    }

    #[test]
    fn a_folder_problem_reads_in_english_as_the_port_says_it() {
        for problem in [
            FolderProblem::NoFolder,
            FolderProblem::SettingUnreadable,
            FolderProblem::Unavailable,
            FolderProblem::NotAFolder,
            FolderProblem::Denied,
            FolderProblem::ReadOnly,
            FolderProblem::Full,
            FolderProblem::NotMade,
            FolderProblem::NotWritable,
        ] {
            let error = RecordingsFolderError::Problem(problem);
            assert_eq!(error_text(&error, EN), problem.to_string());
            assert_ne!(error_text(&error, FR), problem.to_string(), "{problem:?}");
        }
        let unavailable = RecordingsFolderError::Unavailable;
        assert_eq!(error_text(&unavailable, EN), unavailable.to_string());
        let full = RecordingsFolderError::NotSaved("The disk is full.".into());
        assert_eq!(error_text(&full, EN), "The disk is full.");
        assert_eq!(error_text(&full, FR), "Le disque est plein.");
    }

    #[test]
    fn the_page_speaks_french() {
        assert_eq!(
            FolderView::new(None, None, FR).path,
            "Lecture du réglage du dossier…"
        );
        let none = Ok(state(FolderSource::Default, None, None));
        let view = FolderView::new(Some(&none), None, FR);
        assert_eq!(view.path, "Aucun dossier");
        assert_eq!(
            view.origin,
            "Ce système n’indique aucun dossier Vidéos. Choisissez-en un."
        );
        let chosen = Ok(chosen_state());
        assert_eq!(
            FolderView::new(Some(&chosen), None, FR).origin,
            "Choisi par vous."
        );
        assert_eq!(FolderAction::Choose.label(FR), "Choisir…");
        assert_eq!(FolderAction::Reset.label(FR), "Par défaut");
        assert_eq!(FolderAction::Open.label(FR), "Ouvrir le dossier");
        assert_eq!(
            problem_text(
                FolderAction::Choose,
                &RecordingsFolderError::Problem(FolderProblem::Full),
                FR
            ),
            "Impossible d’utiliser ce dossier. Le disque est plein."
        );
        assert_eq!(
            problem_text(
                FolderAction::Reset,
                &RecordingsFolderError::NotSaved("disk error".into()),
                FR
            ),
            "Impossible d’enregistrer le dossier par défaut\u{a0}: disk error."
        );
        // The same message reads in the language of the moment.
        let message = FolderMessage::Note(Key::FolderDefaultNotMade);
        assert_eq!(
            message.text(EN),
            "This folder is made when you first record."
        );
        assert_eq!(
            message.text(FR),
            "Ce dossier sera créé à votre premier enregistrement."
        );
    }
}
