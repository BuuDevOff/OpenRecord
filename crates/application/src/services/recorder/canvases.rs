//! One start, several canvases (TASK.md 8.1f, ADR-0191): a recording of
//! the PC and the Mobile canvas is two files, each launched on its own,
//! driven as one.
//!
//! The first canvas is the recording the status shows: its file, its
//! time and its pause. Pause, resume and stop reach every file; a file
//! that ends on its own ends them all, as one recording would.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use openrecord_domain::scene::SceneCollection;
use tracing::{error, warn};

use crate::ports::recorder::{LaunchedRecording, RecordedFile, SceneOnAir, ENCODER_NOT_STARTED};
use crate::services::scene::SceneService;

/// Name of the thread that stops a canvas's file beside the first's.
const STOP_THREAD: &str = "openrecord-canvas-stop";

/// The files of one start, the first canvas's first.
pub(super) struct Several {
    /// Each file and its recording.
    pub(super) runs: Vec<(PathBuf, Box<dyn LaunchedRecording>)>,
    /// Why a canvas chosen is not recorded, in one sentence, when one
    /// could not start.
    pub(super) left_out: Option<String>,
}

/// What is said of a canvas beside the first whose encoder did not open: the
/// card may not give one encoder more, and the note has room for what to do.
const ONE_ENCODER_MORE: &str =
    "The encoder could not start: close other apps that record or stream, or turn off a canvas \
     you do not need, then try again.";

/// Why the canvas `name` is left out of a recording, for `reason`, which
/// may say so of that canvas already.
pub(super) fn left_out(name: &str, reason: &str) -> String {
    let start = format!("The {name} canvas is not recorded: ");
    let reason = if reason == ENCODER_NOT_STARTED {
        ONE_ENCODER_MORE
    } else {
        reason
    };
    if reason.starts_with(&start) {
        reason.to_owned()
    } else {
        start + reason
    }
}

impl Several {
    /// Pause or resume each file; on a failure, the files already
    /// changed are changed back, so that every file keeps one timeline.
    fn set_paused(&mut self, paused: bool) -> Result<(), String> {
        for at in 0..self.runs.len() {
            let run = &mut self.runs[at].1;
            if run.is_paused() == paused {
                continue;
            }
            let done = if paused { run.pause() } else { run.resume() };
            if let Err(reason) = done {
                for (_, earlier) in &mut self.runs[..at] {
                    let undone = if paused {
                        earlier.resume()
                    } else {
                        earlier.pause()
                    };
                    if undone.is_err() {
                        warn!(paused, "a canvas's file could not be changed back");
                    }
                }
                return Err(reason);
            }
        }
        Ok(())
    }
}

impl LaunchedRecording for Several {
    fn recorded(&self) -> Duration {
        self.runs[0].1.recorded()
    }

    /// That a canvas has no file matters more than what another's says.
    fn note(&self) -> Option<String> {
        self.left_out
            .clone()
            .or_else(|| self.runs.iter().find_map(|(_, run)| run.note()))
    }

    fn is_paused(&self) -> bool {
        self.runs[0].1.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.set_paused(true)
    }

    fn resume(&mut self) -> Result<(), String> {
        self.set_paused(false)
    }

    fn ended(&self) -> Option<String> {
        self.runs.iter().find_map(|(_, run)| run.ended())
    }

    /// Stop every file at once, so that none goes on recording while
    /// another drains and closes: each beside the first's on a thread of
    /// its own. The first canvas's file is the one reported, or the next
    /// that holds something when it holds nothing, with
    /// the bytes and dropped frames of all of them; it is complete when
    /// every file is. A file that did not stop cleanly is kept and
    /// counted incomplete; only the first's failure fails the stop.
    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let mut runs = self.runs.into_iter();
        let (_, first) = runs
            .next()
            .expect("a recording of several canvases has one");
        let others: Vec<_> = runs.map(|(_, run)| Mutex::new(Some(run))).collect();
        let (first, others) = thread::scope(|scope| {
            let stopping: Vec<_> = others
                .iter()
                .map(|run| {
                    thread::Builder::new()
                        .name(STOP_THREAD.to_owned())
                        .spawn_scoped(scope, || stop_held(run))
                })
                .collect();
            let first = first.stop();
            let others: Vec<_> = stopping
                .into_iter()
                .zip(&others)
                .map(|(stopping, run)| match stopping {
                    Ok(thread) => thread
                        .join()
                        .unwrap_or_else(|_| Err("its stop panicked".to_owned())),
                    // No thread: stopped here, after the first.
                    Err(_) => stop_held(run),
                })
                .collect();
            (first, others)
        });
        let mut bytes = 0;
        let mut dropped = 0;
        let mut complete = true;
        let mut written = None;
        for stopped in others {
            match stopped {
                Ok(file) => {
                    bytes += file.bytes;
                    dropped += file.dropped;
                    complete &= file.complete;
                    if file.bytes > 0 && written.is_none() {
                        written = Some((file.path, file.recorded, file.frames));
                    }
                }
                Err(reason) => {
                    error!(%reason, "a canvas's file did not stop cleanly");
                    complete = false;
                }
            }
        }
        let mut file = first?;
        if file.bytes == 0 && file.frames == 0 {
            // The first canvas stopped before its first picture.
            if let Some(written) = written {
                (file.path, file.recorded, file.frames) = written;
            }
        }
        file.bytes += bytes;
        file.dropped += dropped;
        file.complete &= complete;
        Ok(file)
    }
}

/// Stop the recording `run` holds, once.
fn stop_held(run: &Mutex<Option<Box<dyn LaunchedRecording>>>) -> Result<RecordedFile, String> {
    let run = run.lock().unwrap_or_else(PoisonError::into_inner).take();
    run.map_or_else(
        || Err("it was stopped already".to_owned()),
        LaunchedRecording::stop,
    )
}

/// The name of the scene shown in Production, which is on air outside
/// studio mode.
impl SceneOnAir for SceneService {
    fn scene_on_air(&self) -> Option<String> {
        let active = self.active()?;
        scene_name(&self.snapshot(), active)
    }
}

/// The name of scene `id` of `collection`.
fn scene_name(collection: &SceneCollection, id: openrecord_domain::ids::SceneId) -> Option<String> {
    collection.scene(id).map(|scene| scene.name.clone())
}

#[cfg(test)]
#[path = "canvases_tests.rs"]
mod tests;
