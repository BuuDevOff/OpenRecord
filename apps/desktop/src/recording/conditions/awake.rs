//! The system kept out of idle sleep while a recording or a stream runs
//! (ADR-0065).
//!
//! The routing conditions' watch reads whether a recording runs and
//! whether the program is live; [`AwakeConditions`] turns each change into
//! a hold of the one [`StayAwake`] of the app, so a recording the space
//! watch stops releases its hold too. Nothing is asked of the system
//! before the first start: the watch reads nothing until then.

use std::sync::Arc;

use openrecord_application::ports::keep_awake::{AwakeReason, KeepAwake};
use openrecord_application::services::stay_awake::StayAwake;

/// What the system was last told to keep awake for.
pub struct AwakeConditions {
    stay: StayAwake,
    /// Whether each of [`AwakeReason::Recording`] and
    /// [`AwakeReason::Streaming`] was last set active.
    told: [bool; 2],
}

impl AwakeConditions {
    /// Nothing held, the system reached through `keep_awake`.
    #[must_use]
    pub fn new(keep_awake: Arc<dyn KeepAwake>) -> Self {
        Self {
            stay: StayAwake::new(keep_awake),
            told: [false; 2],
        }
    }

    /// A recording runs (`recording`), the program is live (`live`): take
    /// or drop the hold of each reason that changed since the last step.
    /// Dropping this value drops every hold it took.
    pub fn step(&mut self, recording: bool, live: bool) {
        let reasons = [
            (AwakeReason::Recording, recording),
            (AwakeReason::Streaming, live),
        ];
        for (told, (reason, now)) in self.told.iter_mut().zip(reasons) {
            if *told != now {
                self.stay.set(reason, now);
                *told = now;
            }
        }
    }
}
