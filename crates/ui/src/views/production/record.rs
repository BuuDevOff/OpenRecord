//! The Record control's state in the view, its start and stop (ADR-0027),
//! and what the status area offers after a recording: "Show in folder",
//! or a link to the Recording settings when a start failed on the folder.
//!
//! The status is read with each resource sample, so only while the tab is
//! shown in a window that is not minimised (see [`super::sampling`]); the
//! first read probes the hardware, on the background executor like every
//! recorder call. Start and stop block (opening the encoder, draining the
//! pipeline) and run there too; the control is disabled until they return.
//!
//! The control the transport bar draws, and what the status area offers
//! after it, are worked out when the status, the action in flight or what
//! "Show in folder" found changes, not on every frame: the Production
//! view renders with every preview frame, and the label, the timer and
//! the follow-up are built from the status.
//!
//! "Show in folder" looks for the file on the background executor first:
//! a file that was moved or deleted is said on the status line, and the
//! system is only asked to show a file that is there.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Context, SharedString};
use openrecord_application::ports::recorder::{RecorderError, RecorderStatus};

use super::controls::{RecordAction, RecordControl, RecordFollowUp, RECORDING_MISSING};
use super::{ProductionEvent, ProductionView};
use crate::locale::{text, Language, Reason};
use crate::services::UiServices;

/// The recorder as the view knows it.
#[derive(Debug)]
pub(super) struct RecordState {
    /// Last status read from the recorder; `None` until the first answer.
    pub status: Option<RecorderStatus>,
    /// A start or stop in flight.
    pub pending: Option<RecordAction>,
    /// Bumped when a start or stop is issued and when it completes. A
    /// status read remembers this count, so a read made before or during a
    /// start or stop never replaces the status read after it.
    pub actions: u64,
    /// The last start failed on the recordings folder; cleared by the
    /// next start or stop.
    pub folder_problem: bool,
    /// Why the last pause or resume failed; cleared by the next action.
    pub toggle_problem: Option<Reason>,
    /// The recording "Show in folder" last found gone.
    pub missing: Option<PathBuf>,
    /// The control for `status` and `pending`, kept up to date with them.
    pub shown: RecordControl,
    /// What the status area offers, kept up to date with the state above.
    shown_follow_up: Option<RecordFollowUp>,
    /// What the status line says in place of the recorder's sentence,
    /// kept up to date with the state above.
    shown_note: Option<SharedString>,
    /// The language the control and the note are said in.
    language: Language,
    /// Whether there is a scene to record (ADR-0411).
    scene: bool,
}

impl Default for RecordState {
    fn default() -> Self {
        Self {
            status: None,
            pending: None,
            actions: 0,
            folder_problem: false,
            toggle_problem: None,
            missing: None,
            shown: RecordControl::from_status(None, None),
            shown_follow_up: None,
            shown_note: None,
            language: Language::English,
            scene: true,
        }
    }
}

impl RecordState {
    /// Begin `action`. Returns `false` when a start or stop is already in
    /// flight.
    pub fn begin(&mut self, action: RecordAction) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.actions += 1;
        self.pending = Some(action);
        self.folder_problem = false;
        self.toggle_problem = None;
        self.missing = None;
        self.reshow();
        true
    }

    /// The start or stop in flight returned `error`, if it failed;
    /// `status` was read after it. The failure's sentence is part of the
    /// status (the recorder keeps it); the view keeps only whether it was
    /// about the folder.
    pub fn finish(&mut self, status: RecorderStatus, error: Option<&RecorderError>) {
        self.actions += 1;
        let action = self.pending.take();
        self.status = Some(status);
        self.folder_problem = matches!(error, Some(RecorderError::Folder(_)));
        // The recorder keeps the sentence of a failed start or stop, not
        // of a failed pause or resume: the view keeps that one.
        self.toggle_problem = match (action, error) {
            (Some(RecordAction::Pause | RecordAction::Resume), Some(error)) => {
                Some(Reason::of(error))
            }
            _ => None,
        };
        self.reshow();
    }

    /// Whether there is a `scene` to record. Returns whether that changed.
    pub fn set_scene(&mut self, scene: bool) -> bool {
        let changed = self.scene != scene;
        if changed {
            self.scene = scene;
            self.reshow();
        }
        changed
    }

    /// What the status area offers after the recorder's sentence.
    pub fn follow_up(&self) -> Option<&RecordFollowUp> {
        self.shown_follow_up.as_ref()
    }

    /// What the status line says in place of the recorder's sentence: that
    /// the last recording was moved or deleted, while it is the last one.
    pub fn note(&self) -> Option<&SharedString> {
        self.shown_note.as_ref()
    }

    /// "Show in folder" looked for `path`: it is there when `exists`.
    /// Returns whether what is shown changed.
    pub fn looked_for(&mut self, path: PathBuf, exists: bool) -> bool {
        let missing = (!exists).then_some(path);
        if self.missing == missing {
            return false;
        }
        self.missing = missing;
        self.reshow();
        true
    }

    /// Apply `status`, read when the count was `actions`. Returns whether
    /// what is shown changed.
    pub fn apply_refresh(&mut self, actions: u64, status: RecorderStatus) -> bool {
        if actions != self.actions || self.status.as_ref() == Some(&status) {
            return false;
        }
        self.status = Some(status);
        self.reshow();
        true
    }

    /// Say the control and the note in `language` from now on. Returns
    /// whether it changed.
    pub fn set_language(&mut self, language: Language) -> bool {
        if language == self.language {
            return false;
        }
        self.language = language;
        self.reshow();
        true
    }

    /// Work the control, the follow-up and the note out again from the
    /// state above.
    fn reshow(&mut self) {
        let language = self.language;
        let shown = RecordControl::from_status_in(self.status.as_ref(), self.pending, language);
        self.shown = if self.scene {
            shown
        } else {
            shown.without_a_scene()
        };
        self.shown_follow_up =
            RecordFollowUp::from_status(self.status.as_ref(), self.pending, self.folder_problem);
        self.shown_note = self
            .missing
            .as_ref()
            .and_then(|missing| match &self.status {
                Some(RecorderStatus::Ready {
                    last: Some(last), ..
                }) if &last.path == missing => {
                    Some(SharedString::new_static(text(RECORDING_MISSING, language)))
                }
                _ => None,
            })
            .or_else(|| {
                self.toggle_problem
                    .as_ref()
                    .map(|problem| problem.said_in(language).into())
                    .filter(|_| matches!(self.status, Some(RecorderStatus::Recording { .. })))
            });
    }

    /// What the Record shortcut does now: start, stop, or nothing while
    /// the control is disabled.
    pub fn shortcut_action(&self) -> Option<RecordAction> {
        self.shown.action
    }
}

impl ProductionView {
    /// Start or stop recording on the background executor.
    pub(super) fn run_record(&mut self, action: RecordAction, cx: &mut Context<'_, Self>) {
        if !self.record.begin(action) {
            return;
        }
        // The recorder's sentence takes the status line back.
        self.capture.clear();
        self.request_redraw(cx);
        let recorder = Arc::clone(&cx.global::<UiServices>().recorder);
        cx.spawn(async move |this, cx| {
            let (status, error) = cx
                .background_executor()
                .spawn(async move {
                    // A failed start or stop leaves its sentence in the
                    // status read just after.
                    let error = match action {
                        RecordAction::Start => recorder.start().err(),
                        RecordAction::Stop => recorder.stop().err(),
                        RecordAction::Pause => recorder.pause().err(),
                        RecordAction::Resume => recorder.resume().err(),
                    };
                    (recorder.status(), error)
                })
                .await;
            this.update(cx, |view, cx| {
                view.record.finish(status, error.as_ref());
                if matches!(action, RecordAction::Start | RecordAction::Stop) {
                    view.recordings_changed(cx);
                }
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Do what the status area offers.
    pub(super) fn run_follow_up(follow_up: RecordFollowUp, cx: &mut Context<'_, Self>) {
        match follow_up {
            RecordFollowUp::ShowInFolder(path) => Self::show_in_folder(path, cx),
            RecordFollowUp::ShowSaved(path) => Self::show_saved(path, cx),
            RecordFollowUp::OpenSettings => cx.emit(ProductionEvent::OpenRecordingSettings),
        }
    }

    /// Open `path`'s folder with the file selected, once the background
    /// executor has found it there.
    fn show_in_folder(path: PathBuf, cx: &mut Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let looked_up = path.clone();
            let exists = cx
                .background_executor()
                .spawn(async move { looked_up.is_file() })
                .await;
            this.update(cx, |view, cx| {
                if exists {
                    cx.reveal_path(&path);
                }
                if view.record.looked_for(path, exists) {
                    view.request_redraw(cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openrecord_application::ports::recorder::RecordedFile;

    use super::*;

    fn ready() -> RecorderStatus {
        RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: None,
            problem: None,
        }
    }

    fn recording(seconds: u64) -> RecorderStatus {
        RecorderStatus::Recording {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::from_secs(seconds),
            note: None,
            paused: false,
        }
    }

    #[test]
    fn a_read_applies_a_new_status_once() {
        let mut record = RecordState::default();
        assert!(record.apply_refresh(0, ready()));
        assert!(!record.apply_refresh(0, ready()));
        assert_eq!(record.status, Some(ready()));
    }

    #[test]
    fn one_start_or_stop_at_a_time() {
        let mut record = RecordState::default();
        assert!(record.begin(RecordAction::Start));
        assert!(!record.begin(RecordAction::Start));
        assert!(!record.begin(RecordAction::Stop));
        record.finish(recording(0), None);
        assert_eq!(record.pending, None);
        assert!(record.begin(RecordAction::Stop));
    }

    #[test]
    fn a_read_made_before_or_during_a_start_is_dropped() {
        let mut record = RecordState::default();
        let before = record.actions;
        record.begin(RecordAction::Start);
        let during = record.actions;
        record.finish(recording(0), None);
        assert!(!record.apply_refresh(before, ready()));
        assert!(!record.apply_refresh(during, ready()));
        assert_eq!(record.status, Some(recording(0)));
    }

    #[test]
    fn reads_after_a_start_follow_the_time_recorded() {
        let mut record = RecordState::default();
        record.begin(RecordAction::Start);
        record.finish(recording(0), None);
        let after = record.actions;
        assert!(record.apply_refresh(after, recording(1)));
        assert!(record.apply_refresh(after, recording(2)));
        assert_eq!(record.status, Some(recording(2)));
    }

    #[test]
    fn a_failed_pause_is_said_until_the_next_action() {
        let mut state = RecordState::default();
        state.finish(recording(3), None);
        assert!(state.begin(RecordAction::Pause));
        state.finish(
            recording(3),
            Some(&RecorderError::Failed(
                "The recording has not started yet.".into(),
            )),
        );
        assert_eq!(
            state.note().map(SharedString::as_ref),
            Some("The recording has not started yet.")
        );
        // A failed start or stop leaves its sentence to the recorder.
        assert!(state.begin(RecordAction::Stop));
        assert_eq!(state.note(), None);
        state.finish(ready(), Some(&RecorderError::Failed("Stuck.".into())));
        assert_eq!(state.note(), None);
    }

    #[test]
    fn the_shown_control_follows_the_status_and_the_action_in_flight() {
        let mut record = RecordState::default();
        assert_eq!(record.shown, RecordControl::from_status(None, None));
        assert_eq!(
            record.shortcut_action(),
            None,
            "nothing to do before a status"
        );
        record.apply_refresh(0, ready());
        assert_eq!(record.shortcut_action(), Some(RecordAction::Start));
        record.begin(RecordAction::Start);
        assert_eq!(record.shortcut_action(), None, "busy while starting");
        record.finish(recording(0), None);
        assert_eq!(record.shortcut_action(), Some(RecordAction::Stop));
        let after = record.actions;
        record.apply_refresh(after, recording(61));
        assert_eq!(record.shown.elapsed.as_deref(), Some("1:01"));
        assert_eq!(
            record.shown,
            RecordControl::from_status(record.status.as_ref(), record.pending)
        );
    }

    fn saved(name: &str, problem: Option<&str>) -> RecorderStatus {
        RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: Some(RecordedFile {
                path: PathBuf::from(name),
                recorded: Duration::from_secs(3),
                bytes: 1,
                frames: 90,
                dropped: 0,
                complete: true,
            }),
            problem: problem.map(str::to_owned),
        }
    }

    #[test]
    fn a_stopped_recording_can_be_shown_in_its_folder_until_the_next_start() {
        let mut record = RecordState::default();
        record.begin(RecordAction::Start);
        record.finish(recording(0), None);
        assert_eq!(record.follow_up(), None);
        record.begin(RecordAction::Stop);
        record.finish(saved("Clip.mp4", None), None);
        assert_eq!(
            record.follow_up(),
            Some(&RecordFollowUp::ShowInFolder(PathBuf::from("Clip.mp4")))
        );
        // Reads while idle keep it.
        let after = record.actions;
        record.apply_refresh(after, saved("Clip.mp4", None));
        assert!(record.follow_up().is_some());
        // The next start takes it away.
        record.begin(RecordAction::Start);
        assert_eq!(record.follow_up(), None);
    }

    #[test]
    fn a_change_of_language_says_the_control_and_the_note_again() {
        let mut record = RecordState::default();
        record.finish(saved("Clip.mp4", None), None);
        record.looked_for(PathBuf::from("Clip.mp4"), false);
        assert_eq!(record.shown.label.as_ref(), "Record");
        assert!(!record.set_language(Language::English), "already English");
        assert!(record.set_language(Language::French));
        assert_eq!(record.shown.label.as_ref(), "Enregistrer");
        assert_eq!(
            record.note().map(SharedString::as_ref),
            Some("Le dernier enregistrement a été déplacé ou supprimé.")
        );
        // What a press does does not change with the words.
        assert_eq!(record.shortcut_action(), Some(RecordAction::Start));
    }

    #[test]
    fn a_start_that_failed_on_the_folder_offers_the_settings_until_the_next_one() {
        let mut record = RecordState::default();
        record.begin(RecordAction::Start);
        let problem = "Could not start recording: The folder is not available.";
        let error = RecorderError::Folder("The folder is not available.".into());
        record.finish(saved("Clip.mp4", Some(problem)), Some(&error));
        assert_eq!(record.follow_up(), Some(&RecordFollowUp::OpenSettings));
        // Another kind of failure keeps the last file at hand.
        record.begin(RecordAction::Start);
        let error = RecorderError::Failed("The encoder could not open.".into());
        record.finish(saved("Clip.mp4", Some("Could not start…")), Some(&error));
        assert_eq!(
            record.follow_up(),
            Some(&RecordFollowUp::ShowInFolder(PathBuf::from("Clip.mp4")))
        );
    }

    #[test]
    fn a_recording_found_gone_is_said_until_another_is_saved() {
        let mut record = RecordState::default();
        record.begin(RecordAction::Stop);
        record.finish(saved("Clip.mp4", None), None);
        assert_eq!(record.note(), None);
        assert!(record.looked_for(PathBuf::from("Clip.mp4"), false));
        assert_eq!(
            record.note().map(SharedString::as_ref),
            Some(text(RECORDING_MISSING, Language::English))
        );
        assert!(!record.looked_for(PathBuf::from("Clip.mp4"), false));
        // Put back, and found.
        assert!(record.looked_for(PathBuf::from("Clip.mp4"), true));
        assert_eq!(record.note(), None);
        // Gone again, then another recording is saved.
        record.looked_for(PathBuf::from("Clip.mp4"), false);
        let after = record.actions;
        record.apply_refresh(after, saved("Next.mp4", None));
        assert_eq!(record.note(), None);
        // A new start clears it too.
        record.looked_for(PathBuf::from("Next.mp4"), false);
        record.begin(RecordAction::Start);
        assert_eq!(record.missing, None);
    }
}
