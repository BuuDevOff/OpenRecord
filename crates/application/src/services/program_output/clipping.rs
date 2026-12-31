//! Clips without a recording or a stream (ADR-0364, `TASK.md` 18.2): while
//! it is on, [`ProgramOutputs`] keep their pipeline running for the replay
//! buffer alone.
//!
//! Clips holds the pipeline as a recording or a stream does. A start that
//! finds Clips alone on it joins it when a pipeline opened now would be the
//! same, so that the replay buffer keeps what it holds; when a setting
//! changed since, it stops that pipeline and opens a new one. When the last
//! recording or stream stops, the pipeline goes on for Clips.

use std::time::Duration;

use tracing::info;

use super::{lock, OutputError, Outputs, ProgramOutputs, ProgramPipeline, ProgramRate};

/// Why Clips cannot be turned on without an encoder that switches its rate.
pub const CLIPS_NEED_H264: &str =
    "Clips without a recording need an H.264 encoder on the graphics card.";

/// How long a start waits for the scene to be back in place of the game;
/// past it, it opens a pipeline of its own.
const SCENE_WAIT: Duration = Duration::from_secs(1);

impl Outputs {
    /// Whether Clips is the only thing the pipeline would run for.
    pub(super) fn clips_alone(&self) -> bool {
        self.clipping && self.recording.is_none() && self.beside.is_empty() && self.stream.is_none()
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
            self.show_clips(&outputs);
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
            self.show_clips(&outputs);
            let _ = self.stop_idle_pipeline(&mut outputs);
            info!("clips off");
        }
    }

    /// While Clips alone holds the pipeline, open it again when it ended on
    /// its own, when its audio tracks changed, or when `renew` says that
    /// the settings of the picture did and the launcher finds they do. Does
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
        let renew = renew && self.launcher.picture_changed() != Some(false);
        if renew || self.launcher.sound_changed() == Some(true) {
            self.stop_clips_pipeline(&mut outputs);
        }
        self.pipeline(&mut outputs, ProgramRate::Recording)?;
        self.show_clips(&outputs);
        Ok(true)
    }

    /// Whether the clips show the full-screen game in front instead of the
    /// scene. Applied by the next [`Self::keep_clipping`], and only while
    /// Clips alone holds the pipeline: a recording and a stream always get
    /// the scene.
    pub fn set_clip_game(&self, game: bool) {
        lock(&self.outputs).clip_game = game;
    }

    /// Ask the running pipeline for the game or for the scene.
    fn show_clips(&self, outputs: &Outputs) {
        if let Some(game) = self.launcher.game_picture() {
            game.want(outputs.clip_game && outputs.clips_alone());
        }
    }

    /// Before a recording or a stream starts: when Clips alone holds the
    /// pipeline, leave it for the start to join if one opened now would be
    /// the same, and stop it otherwise, so that the start opens one with
    /// the settings of now.
    pub(super) fn join_clips(&self, outputs: &mut Outputs) {
        if !outputs.clips_alone() {
            return;
        }
        let same = self.launcher.picture_changed() == Some(false)
            && self.launcher.sound_changed() == Some(false);
        // The scene is back before anything of the start: what the packet
        // store holds from now on is the stream's too.
        let scene = || {
            self.launcher
                .game_picture()
                .is_none_or(|game| game.back_to_scene(SCENE_WAIT))
        };
        if !same || !scene() {
            self.stop_clips_pipeline(outputs);
        }
    }

    /// Stop the pipeline Clips alone holds; the next output opens one.
    fn stop_clips_pipeline(&self, outputs: &mut Outputs) {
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
