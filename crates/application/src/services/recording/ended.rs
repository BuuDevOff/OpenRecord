//! A recording on a pipeline of its own that ends on its own (TASK.md
//! 7.7): its file could no longer be written, or its capture or encoder
//! failed. [`Recording::ended`] says which before the stop, as a
//! recording on the program pipeline does (`RecordingClock::ended`), so
//! the recorder stops it at once with its file kept.
//!
//! The three pipeline threads end one after the other whatever ended
//! first (a muxer that fails closes the encoder's queue, an encoder that
//! fails closes the muxer's), so which threads have finished does not
//! say why. The mux thread's own exit does: once it has finished it is
//! joined, which returns at once, and its report is kept for the stop.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use openrecord_domain::recording::RecordingState;

use super::Recording;
use crate::services::mux_loop::{MuxLoopExit, MuxLoopReport};
use crate::services::program_output::RecordingEnd;

/// The mux thread of a recording, joined as soon as it is seen finished.
#[derive(Debug)]
pub(super) struct MuxThread(Mutex<MuxSlot>);

#[derive(Debug)]
enum MuxSlot {
    Running(JoinHandle<MuxLoopReport>),
    Joined(thread::Result<MuxLoopReport>),
}

impl MuxThread {
    pub(super) fn new(handle: JoinHandle<MuxLoopReport>) -> Self {
        Self(Mutex::new(MuxSlot::Running(handle)))
    }

    fn slot(&self) -> MutexGuard<'_, MuxSlot> {
        // Every state of the slot is whole: a poisoned lock still holds one.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the thread has finished.
    pub(super) fn is_finished(&self) -> bool {
        match &*self.slot() {
            MuxSlot::Running(handle) => handle.is_finished(),
            MuxSlot::Joined(_) => true,
        }
    }

    /// Why the mux loop ended, once it has; `None` while it runs.
    fn end(&self) -> Option<RecordingEnd> {
        let mut slot = self.slot();
        if matches!(&*slot, MuxSlot::Running(handle) if handle.is_finished()) {
            // The placeholder is replaced before the lock is let go.
            let finished = std::mem::replace(&mut *slot, MuxSlot::Joined(Err(Box::new(()))));
            if let MuxSlot::Running(handle) = finished {
                *slot = MuxSlot::Joined(handle.join());
            }
        }
        match &*slot {
            MuxSlot::Joined(Ok(report)) => Some(match report.exit {
                // The packets stopped coming: the encoder or the capture
                // ended under it.
                MuxLoopExit::Finished(_) | MuxLoopExit::Cancelled(_) => RecordingEnd::Pipeline,
                MuxLoopExit::Failed(_) => RecordingEnd::Write,
            }),
            MuxSlot::Joined(Err(_)) => Some(RecordingEnd::Write),
            MuxSlot::Running(_) => None,
        }
    }

    /// The thread's report, joining it if it was not yet.
    pub(super) fn join(self) -> thread::Result<MuxLoopReport> {
        match self.0.into_inner().unwrap_or_else(PoisonError::into_inner) {
            MuxSlot::Running(handle) => handle.join(),
            MuxSlot::Joined(report) => report,
        }
    }
}

impl Recording {
    /// Why the recording ended on its own, once it has: its file could
    /// no longer be written ([`RecordingEnd::Write`]), or its capture or
    /// encoder ended ([`RecordingEnd::Pipeline`]). `None` while it runs,
    /// and once [`Recording::stop`] has begun. Never waits: a mux thread
    /// seen finished is joined, which returns at once.
    #[must_use]
    pub fn ended(&self) -> Option<RecordingEnd> {
        if !matches!(
            self.session.state(),
            RecordingState::Recording | RecordingState::Paused
        ) {
            return None;
        }
        if let Some(end) = self.mux.end() {
            return Some(end);
        }
        (self.canvas.is_finished() || self.encode.is_finished()).then_some(RecordingEnd::Pipeline)
    }
}

#[cfg(test)]
mod tests;
