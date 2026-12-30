//! A display or window whose graphics device was lost (ADR-0106): a GPU
//! reset or a driver update ends every capture on that device, but the
//! display and the window are still there. The capture opens again by
//! itself after a pause, on a device of its own when it makes one, with
//! the retries the renderer of the preview gets.
//!
//! A source that was closed or that the system refuses is never opened
//! again here: those wait for Reconnect or a new choice.

use std::time::Duration;

use openrecord_domain::source::SourceKind;
use openrecord_media_core::Timestamp;

use super::{
    CaptureKind, Input, InputPorts, Opening, State, DISPLAY, REGION_OUTSIDE, WINDOW, WINDOW_REFUSED,
};

/// Pause before the first try; it doubles after each failed one.
pub(super) const FIRST_PAUSE: Duration = Duration::from_millis(500);

/// Longest pause between two tries.
const LONGEST_PAUSE: Duration = Duration::from_secs(8);

/// Tries before the source waits for Reconnect.
pub(super) const MAX_TRIES: u32 = 6;

/// What a source says until its capture runs again.
pub(super) const DEVICE_LOST: &str =
    "The graphics device was reset; the capture is being opened again.";

/// Where a capture is in opening again after its device was lost.
#[derive(Debug, Default)]
pub(super) struct Recovery {
    /// Tries since the last picture.
    tries: u32,
    /// The clock time, in nanoseconds, of the next one.
    due_ns: Option<i128>,
}

fn nanos(at: Timestamp) -> i128 {
    i128::from(at.as_nanos().unwrap_or(0))
}

impl Recovery {
    /// Plan the next try after `now`; `false` when there were enough.
    fn plan(&mut self, now: Timestamp) -> bool {
        if self.tries >= MAX_TRIES {
            return false;
        }
        let pause = FIRST_PAUSE
            .saturating_mul(1 << self.tries.min(16))
            .min(LONGEST_PAUSE);
        self.tries += 1;
        self.due_ns = Some(nanos(now) + i128::try_from(pause.as_nanos()).unwrap_or(0));
        true
    }
}

impl Input {
    /// What is captured, for a display or a window.
    pub(super) fn captures(&self) -> Option<&'static CaptureKind> {
        match self.kind {
            SourceKind::Display { .. } => Some(&DISPLAY),
            SourceKind::Window { .. } => Some(&WINDOW),
            _ => None,
        }
    }

    /// The capture's device was lost at `now`: say so, and open the source
    /// again later unless it was tried enough.
    pub(super) fn lose_device(&mut self, now: Timestamp) {
        self.close();
        let reason = if self.recovery.plan(now) {
            DEVICE_LOST
        } else {
            self.captures().map_or(DEVICE_LOST, |what| what.failed)
        };
        self.state = State::Problem(reason.into());
    }

    /// The capture could not be opened for `reason` at `now`. While it
    /// recovers from a lost device it is tried again, also when its
    /// display or window is not listed: a driver that restarts takes the
    /// displays away for a moment. A refusal of the system, or a region
    /// that does not fit, ends the recovery.
    pub(super) fn open_failed(&mut self, reason: String, now: Timestamp) {
        self.frame = None;
        let recovering = self.recovery.tries > 0;
        let what = self.captures();
        let last_word = [REGION_OUTSIDE, WINDOW_REFUSED].contains(&reason.as_str())
            || what.is_some_and(|w| reason == w.refused);
        let again = recovering && !last_word && self.recovery.plan(now);
        let missing = what.is_some_and(|w| reason == w.missing);
        self.state = State::Problem(if again && !missing {
            DEVICE_LOST.into()
        } else {
            reason
        });
    }

    /// A picture came: the next loss gets all its tries.
    pub(super) fn recovered(&mut self) {
        self.recovery = Recovery::default();
    }

    /// Whether the capture is to be opened again later.
    pub(super) fn recovers(&self) -> bool {
        self.recovery.due_ns.is_some()
    }

    /// Whether the capture is to be opened again at `now`; once per try.
    pub(super) fn recovery_due(&mut self, now: Timestamp) -> bool {
        let due = self.recovery.due_ns.is_some_and(|due| nanos(now) >= due);
        if due {
            self.recovery.due_ns = None;
        }
        due
    }

    /// Open the capture again with `ports` and `opening`, keeping count of
    /// the tries.
    pub(super) fn recover(&mut self, ports: &InputPorts, opening: &Opening<'_>) {
        self.state = Self::open(&self.kind, ports, opening).state;
    }
}
