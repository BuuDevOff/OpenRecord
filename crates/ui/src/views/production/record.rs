//! The Record control's state in the view, and its start and stop
//! (ADR-0027).
//!
//! The status is read with each resource sample, so only while the tab is
//! shown in a window that is not minimised (see [`super::sampling`]); the
//! first read probes the hardware, on the background executor like every
//! recorder call. Start and stop block (opening the encoder, draining the
//! pipeline) and run there too; the control is disabled until they return.

use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::recorder::RecorderStatus;

use super::controls::RecordAction;
use super::ProductionView;
use crate::services::UiServices;

/// The recorder as the view knows it.
#[derive(Debug, Default)]
pub(super) struct RecordState {
    /// Last status read from the recorder; `None` until the first answer.
    pub status: Option<RecorderStatus>,
    /// A start or stop in flight.
    pub pending: Option<RecordAction>,
    /// Bumped when a start or stop is issued and when it completes. A
    /// status read remembers this count, so a read made before or during a
    /// start or stop never replaces the status read after it.
    pub actions: u64,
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
        true
    }

    /// The start or stop in flight returned; `status` was read after it.
    /// A failure is part of the status (the recorder keeps the sentence).
    pub fn finish(&mut self, status: RecorderStatus) {
        self.actions += 1;
        self.pending = None;
        self.status = Some(status);
    }

    /// Apply `status`, read when the count was `actions`. Returns whether
    /// what is shown changed.
    pub fn apply_refresh(&mut self, actions: u64, status: RecorderStatus) -> bool {
        if actions != self.actions || self.status.as_ref() == Some(&status) {
            return false;
        }
        self.status = Some(status);
        true
    }
}

impl ProductionView {
    /// Start or stop recording on the background executor.
    pub(super) fn run_record(&mut self, action: RecordAction, cx: &mut Context<'_, Self>) {
        if !self.record.begin(action) {
            return;
        }
        self.request_redraw(cx);
        let recorder = Arc::clone(&cx.global::<UiServices>().recorder);
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move {
                    // A failed start or stop leaves its sentence in the
                    // status read just after.
                    let _failed = match action {
                        RecordAction::Start => recorder.start().err(),
                        RecordAction::Stop => recorder.stop().err(),
                    };
                    recorder.status()
                })
                .await;
            this.update(cx, |view, cx| {
                view.record.finish(status);
                view.request_redraw(cx);
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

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
        record.finish(recording(0));
        assert_eq!(record.pending, None);
        assert!(record.begin(RecordAction::Stop));
    }

    #[test]
    fn a_read_made_before_or_during_a_start_is_dropped() {
        let mut record = RecordState::default();
        let before = record.actions;
        record.begin(RecordAction::Start);
        let during = record.actions;
        record.finish(recording(0));
        assert!(!record.apply_refresh(before, ready()));
        assert!(!record.apply_refresh(during, ready()));
        assert_eq!(record.status, Some(recording(0)));
    }

    #[test]
    fn reads_after_a_start_follow_the_time_recorded() {
        let mut record = RecordState::default();
        record.begin(RecordAction::Start);
        record.finish(recording(0));
        let after = record.actions;
        assert!(record.apply_refresh(after, recording(1)));
        assert!(record.apply_refresh(after, recording(2)));
        assert_eq!(record.status, Some(recording(2)));
    }
}
