//! Replay and Screenshot in the view (`TASK.md` 8.7): a press saves the
//! replay buffer (ADR-0121) or the program's latest frame (ADR-0122) on
//! the background executor, and the status line then says the file's
//! name with "Show in folder", or why nothing was saved.
//!
//! Each control works only when its service is in
//! [`crate::media::MediaServices`]; without one it stays disabled and
//! says why, as before. One save of each kind runs at a time; the control
//! is disabled meanwhile. What a save said stays on the status line until
//! the next save, Record or Go Live. Nothing here logs a path.

use std::path::{Path, PathBuf};

use gpui::{Context, SharedString};

use super::controls::{Capture, OutputControls, RecordFollowUp, SAVED_MISSING};
use super::ProductionView;
use crate::services::UiServices;

/// Replay and Screenshot as the view knows them.
#[derive(Debug, Default)]
pub(super) struct CaptureState {
    /// A replay save runs.
    replay_pending: bool,
    /// A screenshot save runs.
    screenshot_pending: bool,
    /// What the last save said.
    note: Option<SharedString>,
    /// "Show in folder" for the file the last save wrote.
    follow_up: Option<RecordFollowUp>,
}

impl CaptureState {
    fn pending_mut(&mut self, capture: Capture) -> &mut bool {
        match capture {
            Capture::Replay => &mut self.replay_pending,
            Capture::Screenshot => &mut self.screenshot_pending,
        }
    }

    /// Begin a save of `capture`. Returns `false` when one already runs.
    pub(super) fn begin(&mut self, capture: Capture) -> bool {
        let pending = self.pending_mut(capture);
        if *pending {
            return false;
        }
        *pending = true;
        true
    }

    /// The save of `capture` wrote `result`'s file, or failed for its
    /// reason.
    pub(super) fn finish(&mut self, capture: Capture, result: Result<PathBuf, String>) {
        *self.pending_mut(capture) = false;
        match result {
            Ok(path) => {
                self.note = Some(capture.saved(&path).into());
                self.follow_up = Some(RecordFollowUp::ShowSaved(path));
            }
            Err(reason) => {
                self.note = Some(capture.failed(&reason).into());
                self.follow_up = None;
            }
        }
    }

    /// "Show in folder" did not find `path`. Returns whether what is shown
    /// changed.
    pub(super) fn missing(&mut self, path: &Path) -> bool {
        if !matches!(&self.follow_up, Some(RecordFollowUp::ShowSaved(saved)) if saved == path) {
            return false;
        }
        self.follow_up = None;
        self.note = Some(SAVED_MISSING.into());
        true
    }

    /// Drop what the last save said: a Record or Go Live press takes the
    /// line back. Returns whether something was shown.
    pub(super) fn clear(&mut self) -> bool {
        self.follow_up = None;
        self.note.take().is_some()
    }

    /// The controls for `wired` (whether a service stands behind Replay,
    /// then Screenshot). Cheap: the texts are static or kept.
    pub(super) fn controls(&self, wired: [bool; 2]) -> OutputControls<'_> {
        OutputControls::new(
            wired,
            [self.replay_pending, self.screenshot_pending],
            self.note.clone(),
            self.follow_up.as_ref(),
        )
    }

    /// "Show in folder" for the last save, while its note is shown.
    pub(super) fn follow_up(&self) -> Option<&RecordFollowUp> {
        self.note.as_ref().and(self.follow_up.as_ref())
    }
}

/// Whether Replay, then Screenshot, has a service behind it.
pub(super) fn wired(services: Option<&UiServices>) -> [bool; 2] {
    services.map_or([false, false], |services| {
        [
            services.media.replay.is_some(),
            services.media.screenshot.is_some(),
        ]
    })
}

impl ProductionView {
    /// Save a replay or a screenshot on the background executor. Does
    /// nothing without its service or while its last save runs.
    pub(super) fn run_capture(&mut self, capture: Capture, cx: &mut Context<'_, Self>) {
        let media = &cx.global::<UiServices>().media;
        let save: Box<dyn FnOnce() -> Result<PathBuf, String> + Send> = match capture {
            Capture::Replay => {
                let Some(saver) = media.replay.clone() else {
                    return;
                };
                Box::new(move || saver.save())
            }
            Capture::Screenshot => {
                let Some(taker) = media.screenshot.clone() else {
                    return;
                };
                Box::new(move || {
                    taker
                        .take()
                        .map(|shot| shot.path)
                        .map_err(|error| error.to_string())
                })
            }
        };
        if !self.capture.begin(capture) {
            return;
        }
        self.request_redraw(cx);
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { save() }).await;
            this.update(cx, |view, cx| {
                view.capture.finish(capture, result);
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Show the saved file in its folder, once the background executor has
    /// found it there; a file gone is said on the status line.
    pub(super) fn show_saved(path: PathBuf, cx: &mut Context<'_, Self>) {
        cx.spawn(async move |this, cx| {
            let looked_up = path.clone();
            let exists = cx
                .background_executor()
                .spawn(async move { looked_up.is_file() })
                .await;
            this.update(cx, |view, cx| {
                if exists {
                    let opener = cx.global::<UiServices>().media.opener.clone();
                    opener.show_file(&path, cx);
                } else if view.capture.missing(&path) {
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
    use super::*;
    use crate::views::production::controls::{
        IDLE_OUTPUTS, IDLE_STATUS, REPLAY_READY, REPLAY_SAVING, REPLAY_UNWIRED, SCREENSHOT_READY,
        SCREENSHOT_UNWIRED,
    };

    fn clip(name: &str) -> PathBuf {
        Path::new("Videos").join("Open Record").join(name)
    }

    #[test]
    fn a_control_without_a_service_keeps_its_reason() {
        let state = CaptureState::default();
        let controls = state.controls([false, false]);
        assert_eq!(controls.replay.reason.as_deref(), Some(REPLAY_UNWIRED));
        assert_eq!(
            controls.screenshot.reason.as_deref(),
            Some(SCREENSHOT_UNWIRED)
        );
        assert_eq!(controls.idle, IDLE_STATUS);
        let controls = state.controls([true, true]);
        assert_eq!(controls.replay.reason, None);
        assert_eq!(controls.hint(Capture::Replay), REPLAY_READY);
        assert_eq!(controls.hint(Capture::Screenshot), SCREENSHOT_READY);
        assert_eq!(controls.idle, IDLE_OUTPUTS);
    }

    #[test]
    fn one_save_of_each_kind_at_a_time() {
        let mut state = CaptureState::default();
        assert!(state.begin(Capture::Replay));
        assert!(!state.begin(Capture::Replay));
        assert!(state.begin(Capture::Screenshot));
        let controls = state.controls([true, true]);
        assert_eq!(controls.replay.reason.as_deref(), Some(REPLAY_SAVING));
        state.finish(Capture::Replay, Ok(clip("Replay 1.mkv")));
        assert!(state.begin(Capture::Replay));
    }

    #[test]
    fn a_save_says_the_file_name_and_offers_its_folder() {
        let mut state = CaptureState::default();
        state.begin(Capture::Screenshot);
        let path = clip("Screenshot 2026-12-22 14-03-05.png");
        state.finish(Capture::Screenshot, Ok(path.clone()));
        let controls = state.controls([false, true]);
        let note = controls.note.expect("a note");
        assert_eq!(
            note.as_ref(),
            "Screenshot saved as Screenshot 2026-12-22 14-03-05.png."
        );
        assert!(!note.contains("Videos"), "{note}");
        assert_eq!(controls.follow_up, Some(&RecordFollowUp::ShowSaved(path)));
    }

    #[test]
    fn a_failed_save_says_why_without_a_follow_up() {
        let mut state = CaptureState::default();
        state.begin(Capture::Replay);
        state.finish(
            Capture::Replay,
            Err("The replay buffer holds nothing to save yet.".to_owned()),
        );
        let controls = state.controls([true, false]);
        assert_eq!(
            controls.note.as_deref(),
            Some("Could not save the replay: The replay buffer holds nothing to save yet.")
        );
        assert_eq!(controls.follow_up, None);
    }

    #[test]
    fn a_file_gone_is_said_and_clear_gives_the_line_back() {
        let mut state = CaptureState::default();
        let path = clip("Replay.mkv");
        state.begin(Capture::Replay);
        state.finish(Capture::Replay, Ok(path.clone()));
        assert!(!state.missing(&clip("Other.mkv")));
        assert!(state.missing(&path));
        let controls = state.controls([true, false]);
        assert_eq!(controls.note.as_deref(), Some(SAVED_MISSING));
        assert_eq!(controls.follow_up, None);
        assert!(state.clear());
        assert!(!state.clear());
        assert_eq!(state.controls([true, false]).note, None);
    }
}
