//! Clips without a recording or a stream (ADR-0364, `TASK.md` 18.2): while
//! it is on, [`ProgramOutputs`] keep their pipeline running for the replay
//! buffer alone.
//!
//! Clips holds the pipeline as a recording or a stream does, but gives way
//! to them: a start that finds Clips alone on the pipeline stops it and
//! opens a new one, so that the settings of that moment apply. When the
//! last of them stops, the pipeline goes on for Clips.

use tracing::info;

use super::{lock, OutputError, Outputs, ProgramOutputs, ProgramPipeline, ProgramRate};

/// Why Clips cannot be turned on without an encoder that switches its rate.
pub const CLIPS_NEED_H264: &str =
    "Clips without a recording need an H.264 encoder on the graphics card.";

impl Outputs {
    /// Whether Clips is the only thing the pipeline would run for.
    fn clips_alone(&self) -> bool {
        self.clipping && self.recording.is_none() && self.stream.is_none()
    }
}

impl ProgramOutputs {
    /// Keep the pipeline running for the replay buffer, starting it when
    /// nothing runs. Blocks while it opens: call it off the UI thread.
    ///
    /// # Errors
    ///
    /// Why it did not start; Clips is then off.
    pub fn start_clipping(&self) -> Result<(), OutputError> {
        self.launcher.setup().map_err(OutputError::Unavailable)?;
        if self.launcher.rate_control(ProgramRate::Recording).is_none() {
            return Err(OutputError::Unavailable(CLIPS_NEED_H264.to_owned()));
        }
        let mut outputs = lock(&self.outputs);
        if outputs.clipping {
            return Ok(());
        }
        outputs.clipping = true;
        if outputs.clips_alone() {
            if let Err(error) = self.pipeline(&mut outputs, ProgramRate::Recording) {
                outputs.clipping = false;
                return Err(error);
            }
        }
        info!("clips on");
        Ok(())
    }

    /// Let the pipeline stop with the last recording or stream again; it
    /// stops now when none runs. What the replay buffer holds stays.
    /// Blocks while it drains.
    pub fn stop_clipping(&self) {
        let mut outputs = lock(&self.outputs);
        if std::mem::take(&mut outputs.clipping) {
            let _ = self.stop_idle_pipeline(&mut outputs);
            info!("clips off");
        }
    }

    /// While Clips alone holds the pipeline, open it again when it ended on
    /// its own, or when `renew` says that its settings changed. Does
    /// nothing otherwise: a recording or a stream whose pipeline ended
    /// says so itself. Returns whether Clips alone held the pipeline, so
    /// that the settings of now apply to it.
    ///
    /// # Errors
    ///
    /// Why it did not open; Clips stays on, to be tried again.
    pub fn keep_clipping(&self, renew: bool) -> Result<bool, OutputError> {
        let mut outputs = lock(&self.outputs);
        if !outputs.clips_alone() {
            return Ok(false);
        }
        if renew {
            self.give_way(&mut outputs);
        }
        self.pipeline(&mut outputs, ProgramRate::Recording)
            .map(|_| true)
    }

    /// Before a recording or a stream starts: stop the pipeline when Clips
    /// alone holds it, so that the start opens one with its own settings.
    pub(super) fn give_way(&self, outputs: &mut Outputs) {
        if !outputs.clips_alone() {
            return;
        }
        outputs.rate = None;
        if let Some(pipeline) = outputs.pipeline.take() {
            let report = self.stopped.stop(pipeline);
            info!(
                healthy = report.healthy(),
                "the pipeline of the clips stopped"
            );
        }
    }
}

impl ProgramPipeline {
    /// End a pause left by a recording that stopped while paused, for the
    /// clips to go on.
    pub(super) fn resume_for_clips(&self) {
        if self.pause.resume(self.clock().now()).is_ok() {
            info!("the clips go on after a recording stopped while paused");
        }
    }
}
