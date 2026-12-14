//! Progress of a repair or a validation (ADR-0073).
//!
//! A [`Meter`] turns the offsets each pass reaches into bytes of work done
//! of a total fixed up front, keeps them from going down (a salvaging walk
//! may read ahead, then search again from an earlier offset), reports at
//! most once per step of the total, always reports the end, and tells the
//! pass to stop once the cancellation token fires.

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::recovery::{
    ProgressReport, RecoveryError, RecoveryPhase, RecoveryProgress,
};

/// Reports progress through one repair or one validation.
pub(crate) struct Meter<'a> {
    phase: RecoveryPhase,
    total: u64,
    /// Work done before the current pass.
    base: u64,
    /// Work done, at most `total`.
    done: u64,
    /// The `done` of the last report.
    reported: Option<u64>,
    /// Work between two reports.
    step: u64,
    report: ProgressReport<'a>,
    cancel: &'a CancellationToken,
}

impl<'a> Meter<'a> {
    /// A meter over `total` bytes of work, reporting every `1 / steps` of
    /// it. Reports that nothing is done yet.
    pub(crate) fn new(
        phase: RecoveryPhase,
        total: u64,
        steps: u32,
        report: ProgressReport<'a>,
        cancel: &'a CancellationToken,
    ) -> Self {
        let mut meter = Self {
            phase,
            total,
            base: 0,
            done: 0,
            reported: None,
            step: (total / u64::from(steps.max(1))).max(1),
            report,
            cancel,
        };
        meter.send();
        meter
    }

    /// Start the next pass: its offsets count from the work done so far.
    pub(crate) fn pass(&mut self) {
        self.base = self.done;
    }

    /// The current pass reached `offset` of its bytes. `false` once the
    /// work is cancelled.
    pub(crate) fn at(&mut self, offset: u64) -> bool {
        self.set(self.base.saturating_add(offset));
        !self.cancel.is_cancelled()
    }

    /// `at`, as a walk's progress callback.
    pub(crate) fn walk_progress(&mut self) -> impl FnMut(u64) -> bool + use<'_, 'a> {
        move |offset| self.at(offset)
    }

    /// Stop with [`RecoveryError::Cancelled`] once the work is cancelled.
    pub(crate) fn check(&self) -> Result<(), RecoveryError> {
        if self.cancel.is_cancelled() {
            Err(RecoveryError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// The work is complete: report the end.
    pub(crate) fn finish(&mut self) {
        self.set(self.total);
    }

    fn set(&mut self, done: u64) {
        let done = done.min(self.total);
        if done <= self.done && self.reported.is_some() {
            return;
        }
        self.done = self.done.max(done);
        let due = self
            .reported
            .is_none_or(|reported| self.done >= reported.saturating_add(self.step));
        if due || self.done == self.total {
            self.send();
        }
    }

    fn send(&mut self) {
        if self.reported == Some(self.done) {
            return;
        }
        self.reported = Some(self.done);
        (self.report)(RecoveryProgress {
            phase: self.phase,
            done: self.done,
            total: self.total,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use openrecord_application::cancellation::cancellation_pair;

    use super::*;

    #[test]
    fn reports_are_throttled_monotonic_and_end_at_the_total() {
        let seen = RefCell::new(Vec::new());
        let report = |progress: RecoveryProgress| seen.borrow_mut().push(progress.done);
        let (_canceller, cancel) = cancellation_pair();
        let mut meter = Meter::new(RecoveryPhase::Repair, 1_000, 10, &report, &cancel);
        meter.pass();
        for offset in [5, 50, 99, 100, 150, 30, 250, 600] {
            assert!(meter.at(offset));
        }
        meter.pass();
        for offset in [1, 399] {
            assert!(meter.at(offset));
        }
        meter.finish();
        meter.finish();
        assert_eq!(*seen.borrow(), [0, 100, 250, 600, 999, 1_000]);
    }

    #[test]
    fn a_cancel_from_inside_the_report_stops_the_pass() {
        let (canceller, cancel) = cancellation_pair();
        let canceller = RefCell::new(Some(canceller));
        let report = |progress: RecoveryProgress| {
            if progress.done >= 500 {
                if let Some(canceller) = canceller.borrow_mut().take() {
                    canceller.cancel();
                }
            }
        };
        let mut meter = Meter::new(RecoveryPhase::Validation, 1_000, 100, &report, &cancel);
        meter.pass();
        assert!(meter.at(499));
        // Not reported yet: within a step of the last report.
        assert!(meter.at(505));
        assert!(!meter.at(509));
        assert_eq!(meter.check(), Err(RecoveryError::Cancelled));
    }
}
