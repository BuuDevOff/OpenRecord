//! The Recording page of the Settings tab: the folder recordings go to
//! (ADR-0027). It shows the folder the next recording goes to and which
//! rule named it, and offers Choose…, Use default and Open folder. The
//! File names section below it is `recording_names`.
//!
//! The folder comes from the recordings folder port as plain values.
//! Every port call and every look at the disk runs on the background
//! executor, and the system folder dialog picks the folder. The page shows
//! the path, on the user's own screen; nothing here logs it.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, FontWeight, PathPromptOptions, Role,
    SharedString, Stateful,
};
use openrecord_application::ports::recordings_folder::{
    FolderSource, RecordingsFolderError, RecordingsFolderSettings, RecordingsFolderState,
};

use super::appearance::preferences_persistence;
use super::page::{column, error_note, fact_list, note, page_header};
use super::{SettingsCategory, SettingsView};
use crate::components::{button, glass_panel, section_header, ButtonKind};
use crate::services::{Persistence, UiServices};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// What the page says about the recordings in this build. Keep it true.
const IN_THIS_BUILD: [&str; 4] = [
    "On Windows, Record captures the primary display; with NVENC, the active scene once it holds a source.",
    "Recordings are MP4 files named by the pattern under File names, by default after the date and time they start.",
    "File names do not take the canvas or the scene yet, so {canvas} and {scene} stay empty.",
    "If the chosen folder cannot be reached, recording does not start; nothing is written elsewhere.",
];
/// What the page will hold.
const LATER: [&str; 1] = ["Containers and splitting."];

/// What the folder row says while the folder is read.
const READING: &str = "Reading the folder setting…";
/// What the folder row says when nothing names a folder.
const NO_FOLDER: &str = "No folder";
/// When the folder dialog could not be shown.
const DIALOG_FAILED: &str = "Could not choose a folder: the folder dialog did not open.";
/// When the default folder is opened before anything was recorded.
const DEFAULT_NOT_MADE: &str = "This folder is made when you first record.";
/// When a chosen folder is not there.
const CHOSEN_MISSING: &str = "This folder cannot be found. If it is on another drive, plug it in.";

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

    fn label(self) -> &'static str {
        match self {
            Self::Choose => "Choose…",
            Self::Reset => "Use default",
            Self::Open => "Open folder",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Choose => "Choose the folder recordings go to.",
            Self::Reset => "Record into Open Record in your Videos folder again.",
            Self::Open => "Open the recordings folder.",
        }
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

/// A line under the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FolderMessage {
    /// Something failed: announced, in the error colour.
    Problem(String),
    /// Something to know, said calmly.
    Note(&'static str),
}

/// The page's state.
#[derive(Debug, Default)]
pub(super) struct RecordingPage {
    /// The folder as last read, or why it could not be read; `None` until
    /// the first answer.
    state: Option<Result<RecordingsFolderState, String>>,
    /// The action in flight.
    busy: Option<FolderAction>,
    /// The line under the folder.
    message: Option<FolderMessage>,
    /// A read is in flight.
    reading: bool,
    /// Bumped by every read and every action: a read answers only if
    /// nothing was issued after it.
    issued: u64,
}

impl RecordingPage {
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
        let state = Some(result.map_err(|error| error.to_string()));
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

    /// The folder dialog could not be shown. Its error is not repeated: it
    /// may hold a path, and says nothing the user can act on.
    fn dialog_failed(&mut self) {
        self.busy = None;
        self.message = Some(FolderMessage::Problem(DIALOG_FAILED.to_owned()));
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
                self.message = Some(FolderMessage::Problem(problem_text(action, &error)));
            }
        }
    }

    /// Open folder looked for the folder named by `source`: it is there
    /// when `found`, and was opened.
    fn finish_open(&mut self, found: bool, source: FolderSource) {
        self.busy = None;
        let missing = match source {
            FolderSource::Default => DEFAULT_NOT_MADE,
            FolderSource::Chosen | FolderSource::Override => CHOSEN_MISSING,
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

/// What the page says when `action` failed with `error`.
fn problem_text(action: FolderAction, error: &RecordingsFolderError) -> String {
    match error {
        RecordingsFolderError::Problem(problem) => {
            format!("Could not use that folder. {problem}")
        }
        RecordingsFolderError::NotSaved(reason) => {
            let what = match action {
                FolderAction::Reset => "the default folder",
                FolderAction::Choose | FolderAction::Open => "that folder",
            };
            format!("Could not save {what}: {reason}.")
        }
        RecordingsFolderError::Unavailable => error.to_string(),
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
    /// is in flight.
    pub fn new(
        state: Option<&Result<RecordingsFolderState, String>>,
        busy: Option<FolderAction>,
    ) -> Self {
        let idle = busy.is_none();
        match state {
            None => Self {
                path: READING.into(),
                origin: "",
                enabled: [false; 3],
            },
            Some(Err(reason)) => Self {
                path: reason.clone().into(),
                origin: "Choose a folder, or use the default, to save the setting again.",
                enabled: [idle, idle, false],
            },
            Some(Ok(state)) => Self {
                path: state.folder.as_ref().map_or_else(
                    || NO_FOLDER.into(),
                    |folder| folder.display().to_string().into(),
                ),
                origin: origin(state),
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

/// Which rule named the folder of `state`, in one sentence.
fn origin(state: &RecordingsFolderState) -> &'static str {
    match (state.source, state.folder.is_some()) {
        (FolderSource::Override, _) => {
            "Set for this session by OPENRECORD_RECORDINGS_DIR (debug build); your choice \
             applies once it is unset."
        }
        (FolderSource::Chosen, _) => "Chosen by you.",
        (FolderSource::Default, true) => "The default: Open Record in your Videos folder.",
        (FolderSource::Default, false) => "This system names no Videos folder. Choose one.",
    }
}

/// What happens to a choice, said under the page title.
pub(super) fn saving_note(persistence: Persistence) -> &'static str {
    match persistence {
        Persistence::Saved => "Where recordings go. Your choice is saved.",
        Persistence::Memory => "Where recordings go. Your choice resets when Open Record closes.",
    }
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
        let category = SettingsCategory::Recording;
        column()
            .child(page_header(
                category.label(),
                saving_note(preferences_persistence(cx)),
                palette,
            ))
            .child(self.folder_section(palette, cx))
            .child(self.names_section(palette, cx))
            .child(self.space_section(palette, cx))
            .child(fact_list("In this build", &IN_THIS_BUILD, palette))
            .child(fact_list("Coming later", &LATER, palette))
            .into_any_element()
    }

    /// The folder, the rule that named it, the buttons and the message.
    fn folder_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let view = FolderView::new(self.recording.state.as_ref(), self.recording.busy);
        let mut buttons = div().flex().flex_wrap().gap(px(spacing::S));
        for action in FolderAction::ALL {
            buttons =
                buttons.child(self.folder_button(action, view.is_enabled(action), palette, cx));
        }
        let message = self.recording.message.clone().map(|message| match message {
            FolderMessage::Problem(text) => {
                error_note("recording-folder-problem", text, palette).into_any_element()
            }
            FolderMessage::Note(text) => note(text, palette).into_any_element(),
        });
        glass_panel(palette)
            .child(section_header("Folder", None, palette))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Recordings folder"),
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
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let kind = if action == FolderAction::Choose {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        };
        let element = button(action.id(), action.label(), kind, !enabled, palette)
            .role(Role::Button)
            .aria_label(action.label())
            .aria_description(action.description());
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
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let folder = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                // Cancelled, or the dialog went away with the window.
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(_)) => {
                    this.update(cx, |view, cx| {
                        view.recording.dialog_failed();
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let Some(folder) = folder else {
                this.update(cx, |view, cx| {
                    view.recording.cancelled();
                    cx.notify();
                })
                .ok();
                return;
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
fn path_box(path: SharedString, palette: &Palette) -> Div {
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
    use openrecord_application::ports::recordings_folder::FolderProblem;

    use super::*;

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
        let view = FolderView::new(None, None);
        assert_eq!(view.path, READING);
        assert_eq!(view.enabled, [false; 3]);
    }

    #[test]
    fn the_default_folder_can_be_changed_and_opened_but_not_reset() {
        let read = Ok(default_state());
        let view = FolderView::new(Some(&read), None);
        assert_eq!(
            view.path,
            PathBuf::from("Videos/Open Record").display().to_string()
        );
        assert!(view.origin.contains("Videos folder"));
        assert!(view.is_enabled(FolderAction::Choose));
        assert!(!view.is_enabled(FolderAction::Reset));
        assert!(view.is_enabled(FolderAction::Open));
    }

    #[test]
    fn a_chosen_folder_can_be_reset() {
        let read = Ok(chosen_state());
        let view = FolderView::new(Some(&read), None);
        assert_eq!(view.origin, "Chosen by you.");
        assert_eq!(view.enabled, [true; 3]);
        // Nothing can be pressed while an action runs.
        let busy = FolderView::new(Some(&read), Some(FolderAction::Open));
        assert_eq!(busy.enabled, [false; 3]);
    }

    #[test]
    fn a_debug_override_is_said_and_the_choice_can_still_be_reset() {
        let read = Ok(state(
            FolderSource::Override,
            Some("C:/Temp/scratch"),
            Some("D:/Recordings"),
        ));
        let view = FolderView::new(Some(&read), None);
        assert!(view.origin.contains("OPENRECORD_RECORDINGS_DIR"));
        assert_eq!(view.enabled, [true; 3]);
        let without_choice = Ok(state(FolderSource::Override, Some("C:/Temp/scratch"), None));
        assert!(!FolderView::new(Some(&without_choice), None).is_enabled(FolderAction::Reset));
    }

    #[test]
    fn no_folder_at_all_asks_for_one() {
        let read = Ok(state(FolderSource::Default, None, None));
        let view = FolderView::new(Some(&read), None);
        assert_eq!(view.path, NO_FOLDER);
        assert!(view.origin.contains("Choose one"));
        assert!(view.is_enabled(FolderAction::Choose));
        assert!(!view.is_enabled(FolderAction::Open));
    }

    #[test]
    fn an_unreadable_setting_says_so_and_can_be_saved_again() {
        let read = Err(FolderProblem::SettingUnreadable.to_string());
        let view = FolderView::new(Some(&read), None);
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
            page.message,
            Some(FolderMessage::Problem(
                "Could not use that folder. The folder is read-only.".into()
            ))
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
            problem_text(FolderAction::Reset, &error),
            "Could not save the default folder: the disk is full."
        );
        assert_eq!(
            problem_text(FolderAction::Choose, &error),
            "Could not save that folder: the disk is full."
        );
        assert!(
            problem_text(FolderAction::Choose, &RecordingsFolderError::Unavailable)
                .ends_with("not available in this build.")
        );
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
        assert_eq!(
            page.message,
            Some(FolderMessage::Problem(DIALOG_FAILED.into()))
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
        assert_eq!(page.message, Some(FolderMessage::Note(DEFAULT_NOT_MADE)));
        page.begin(FolderAction::Open);
        page.finish_open(false, FolderSource::Chosen);
        assert_eq!(page.message, Some(FolderMessage::Note(CHOSEN_MISSING)));
        page.begin(FolderAction::Open);
        page.finish_open(true, FolderSource::Chosen);
        assert_eq!(page.message, None);
    }

    #[test]
    fn the_page_says_true_short_sentences() {
        for line in IN_THIS_BUILD.iter().chain(&LATER).chain(&[
            DEFAULT_NOT_MADE,
            CHOSEN_MISSING,
            DIALOG_FAILED,
            saving_note(Persistence::Saved),
            saving_note(Persistence::Memory),
        ]) {
            assert!(line.ends_with('.'), "{line}");
            assert!(line.starts_with(char::is_uppercase), "{line}");
        }
        for action in FolderAction::ALL {
            assert!(action.description().ends_with('.'));
        }
        assert!(saving_note(Persistence::Memory).contains("resets"));
    }
}
