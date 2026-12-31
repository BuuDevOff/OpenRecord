//! Several recordings on one encoder (ADR-0465).
//!
//! Recordings of sources that show the same picture, encoded the same way,
//! run on one pipeline: one canvas and one encoder, and a file, a muxer and a
//! choice of tracks for each. Each has a branch of its own on the fan-out. A
//! muxer that takes no packet holds the others for the stall limit at most
//! (ADR-0246), then it is cut off alone; one that fails goes alone at once.
//!
//! They start and stop one by one. The first starts the pipeline, the last to
//! stop stops it. None can pause: the encoder is not its own.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::RecvTimeoutError;
use tracing::{info, warn};

use super::record_branch::RecordBranch;
use super::{
    lock, BranchCounters, OutputError, ProgramOutputs, ProgramPipeline, ProgramRecordingReport,
    RecordedTracks, RecordingClock, RecordingSplit, RecordingTarget,
};

/// Names one of the recordings that share an encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BesideId(u64);

/// Which recording of the pipeline a branch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The one recording of the program, which can pause.
    Main,
    /// One of those that share the encoder.
    Beside,
}

/// The last identifier given, one count for every encoder.
static LAST: AtomicU64 = AtomicU64::new(0);

impl ProgramOutputs {
    /// Start one more recording into `target` beside those that run, with
    /// the recorded tracks `tracks` keeps, starting the pipeline when nothing
    /// runs. The file starts at the next keyframe.
    ///
    /// # Errors
    ///
    /// As [`Self::start_recording_of`]. What runs goes on.
    pub fn start_recording_beside(
        &self,
        target: RecordingTarget,
        split: Option<RecordingSplit>,
        tracks: &RecordedTracks,
    ) -> Result<(BesideId, RecordingClock), OutputError> {
        let mut outputs = lock(&self.outputs);
        self.join_clips(&mut outputs);
        match self.attach_recording(&mut outputs, target, split, tracks, Place::Beside) {
            Ok((recording, clock)) => {
                let id = BesideId(LAST.fetch_add(1, Ordering::Relaxed) + 1);
                outputs.beside.push((id, recording));
                info!(sharing = outputs.beside.len(), "a recording beside started");
                Ok((id, clock))
            }
            Err(error) => {
                if self.stop_idle_pipeline(&mut outputs).is_some() {
                    info!("the pipeline started for it stopped");
                }
                Err(error)
            }
        }
    }

    /// Stop the recording `id`; the others go on. The last one stops the
    /// pipeline, which drains into its file. The file is finished without
    /// holding the outputs.
    ///
    /// # Errors
    ///
    /// [`OutputError::NotRecording`], or a muxer thread that panicked.
    pub fn stop_recording_beside(
        &self,
        id: BesideId,
    ) -> Result<ProgramRecordingReport, OutputError> {
        let mut outputs = lock(&self.outputs);
        let at = outputs
            .beside
            .iter()
            .position(|(beside, _)| *beside == id)
            .ok_or(OutputError::NotRecording)?;
        let (_, mut recording) = outputs.beside.remove(at);
        recording.ended_under |= outputs
            .pipeline
            .as_ref()
            .is_some_and(|pipeline| !pipeline.is_running());
        let (dropped, pipeline) = if let Some(report) = self.stop_idle_pipeline(&mut outputs) {
            (report.capture.frames_dropped, Some(report))
        } else {
            if let Some(pipeline) = &outputs.pipeline {
                recording.audio_cut_short =
                    pipeline.end_beside(&recording.counters, self.recording_sound);
            }
            let dropped = outputs
                .pipeline
                .as_ref()
                .map_or(0, |pipeline| pipeline.capture_metrics().frames_dropped);
            (dropped, None)
        };
        // A slow disk holds neither the others nor a start.
        drop(outputs);
        Ok(recording.finish(dropped, pipeline)?)
    }

    /// How many recordings share the encoder.
    #[must_use]
    pub fn recordings_beside(&self) -> usize {
        lock(&self.outputs).beside.len()
    }
}

impl ProgramPipeline {
    /// [`end_recording`](Self::end_recording) for the recording of
    /// `counters`: how many of its tracks were cut short at `limit`.
    fn end_beside(&self, counters: &Arc<BranchCounters>, limit: Duration) -> usize {
        let is_it = |branch: &RecordBranch| Arc::ptr_eq(&branch.counters, counters);
        let ended = {
            let mut branches = lock(&self.branches);
            let Some(at) = branches.beside.iter().position(is_it) else {
                return 0;
            };
            let ended = branches.beside[at].end();
            if ended.is_none() {
                branches.beside.remove(at);
            }
            ended
        };
        // Nothing is sent: it disconnects when the branch goes.
        if !ended.is_some_and(|ended| ended.recv_timeout(limit) == Err(RecvTimeoutError::Timeout)) {
            return 0;
        }
        let mut branches = lock(&self.branches);
        let Some(at) = branches.beside.iter().position(is_it) else {
            return 0;
        };
        let short = branches.beside.remove(at).open_tracks();
        if short > 0 {
            warn!(
                tracks = short,
                "the sound did not come to the recording's last picture in time"
            );
        }
        short
    }
}
