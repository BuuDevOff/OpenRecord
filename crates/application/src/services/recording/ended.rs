//! A recording on a pipeline of its own that ends on its own (TASK.md
//! 7.7): its file could no longer be written, or its capture or encoder
//! failed. [`Recording::ended`] says which before the stop, as a
//! recording on the program pipeline does (`RecordingClock::ended`), so
//! the recorder stops it at once with its file kept.
//!
//! The three pipeline threads end one after the other whatever ended
//! first (a muxer that fails closes the encoder's queue, an encoder that
//! fails closes the muxer's), so which threads have finished does not
//! say why. Their exits do: a thread seen finished is joined, which
//! returns at once, and its report is kept for the stop. A stage that
//! ended because the stage after it went away says nothing; the stage
//! after it says why once it has finished.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use openrecord_domain::recording::RecordingState;

use super::Recording;
use crate::services::canvas_loop::{CanvasLoopExit, CanvasLoopReport};
use crate::services::encode_loop::{EncodeLoopExit, EncodeLoopReport};
use crate::services::mux_loop::{MuxLoopExit, MuxLoopReport};
use crate::services::program_output::RecordingEnd;

/// A pipeline thread of a recording, joined as soon as it is seen
/// finished so its report can be read before the stop.
#[derive(Debug)]
pub(super) struct StageThread<T>(Mutex<Stage<T>>);

#[derive(Debug)]
enum Stage<T> {
    Running(JoinHandle<T>),
    Joined(thread::Result<T>),
}

impl<T> StageThread<T> {
    pub(super) fn new(handle: JoinHandle<T>) -> Self {
        Self(Mutex::new(Stage::Running(handle)))
    }

    fn stage(&self) -> MutexGuard<'_, Stage<T>> {
        // Every state of the stage is whole: a poisoned lock still holds one.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the thread has finished.
    pub(super) fn is_finished(&self) -> bool {
        match &*self.stage() {
            Stage::Running(handle) => handle.is_finished(),
            Stage::Joined(_) => true,
        }
    }

    /// `read` of the thread's report, once the thread has finished
    /// (`Err` when it panicked); `None` while it runs.
    fn finished<R>(&self, read: impl FnOnce(&thread::Result<T>) -> R) -> Option<R> {
        let mut stage = self.stage();
        if matches!(&*stage, Stage::Running(handle) if handle.is_finished()) {
            // The placeholder is replaced before the lock is let go.
            let done = std::mem::replace(&mut *stage, Stage::Joined(Err(Box::new(()))));
            if let Stage::Running(handle) = done {
                *stage = Stage::Joined(handle.join());
            }
        }
        match &*stage {
            Stage::Joined(report) => Some(read(report)),
            Stage::Running(_) => None,
        }
    }

    /// The thread's report, joining it if it was not yet.
    pub(super) fn join(self) -> thread::Result<T> {
        match self.0.into_inner().unwrap_or_else(PoisonError::into_inner) {
            Stage::Running(handle) => handle.join(),
            Stage::Joined(report) => report,
        }
    }
}

/// What a finished stage says about why the pipeline ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// It ended for a reason of its own, or the stage before it ended.
    Here(RecordingEnd),
    /// The stage after it went away; that stage says why.
    After,
}

fn mux_cause(report: &thread::Result<MuxLoopReport>) -> Cause {
    match report {
        Ok(report) => match report.exit {
            MuxLoopExit::Failed(_) => Cause::Here(RecordingEnd::Write),
            // The packets stopped coming: the encoder or the capture
            // ended before it.
            MuxLoopExit::Finished(_) | MuxLoopExit::Cancelled(_) => {
                Cause::Here(RecordingEnd::Pipeline)
            }
        },
        Err(_) => Cause::Here(RecordingEnd::Write),
    }
}

fn encode_cause(report: &thread::Result<EncodeLoopReport>) -> Cause {
    match report {
        Ok(report) if matches!(report.exit, EncodeLoopExit::OutputClosed) => Cause::After,
        _ => Cause::Here(RecordingEnd::Pipeline),
    }
}

fn canvas_cause(report: &thread::Result<CanvasLoopReport>) -> Cause {
    match report {
        Ok(report) if matches!(report.exit, CanvasLoopExit::OutputClosed) => Cause::After,
        _ => Cause::Here(RecordingEnd::Pipeline),
    }
}

impl Recording {
    /// Why the recording ended on its own, once it has: its file could
    /// no longer be written ([`RecordingEnd::Write`]), or its capture or
    /// encoder ended ([`RecordingEnd::Pipeline`]). `None` while it runs,
    /// and once [`Recording::stop`] has begun. Never waits: a thread seen
    /// finished is joined, which returns at once.
    #[must_use]
    pub fn ended(&self) -> Option<RecordingEnd> {
        if !matches!(
            self.session.state(),
            RecordingState::Recording | RecordingState::Paused
        ) {
            return None;
        }
        // From the last stage back: the first that ended for a reason of
        // its own says why, and one whose next stage went away waits for
        // that stage to finish.
        let stages = [
            self.mux.finished(mux_cause),
            self.encode.finished(encode_cause),
            self.canvas.finished(canvas_cause),
        ];
        for cause in stages {
            match cause {
                Some(Cause::Here(end)) => return Some(end),
                Some(Cause::After) => return None,
                None => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
