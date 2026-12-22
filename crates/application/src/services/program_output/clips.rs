//! What a clip needs to be encoded as the running pipeline encodes: the
//! emergency slate and the fillers of Instant Delay (`TASK.md` 17.6c,
//! 17.7b; ADR-0301).
//!
//! The pipeline keeps the settings its encoders opened with. The launcher
//! adds how a second video encoder opens beside it
//! ([`ProgramPipeline::with_clip_video`]): without it no clip is encoded.
//! Nothing opens until a clip is asked for.

use std::sync::Arc;

use super::{lock, ProgramAudio, ProgramOutputs, ProgramPipeline, ProgramPlan};
use crate::ports::encoding::{BackendId, VideoEncoderConfig};
use crate::services::delay_protection::clip::{ClipAudio, ClipEncoders, ClipVideoFactory};

/// The settings of a pipeline's encoders, and how a video encoder opens
/// beside them.
pub(super) struct PipelineClips {
    video: Option<ClipVideoFactory>,
    backend: BackendId,
    config: VideoEncoderConfig,
    /// The stream's first track.
    audio: Option<ClipAudio>,
}

impl PipelineClips {
    /// As `plan` and `audio` encode.
    pub(super) fn new(plan: &ProgramPlan, audio: Option<&ProgramAudio>) -> Self {
        let audio = audio.and_then(|program| {
            let track = *program.stream_tracks().first()?;
            let recording = &program.audio;
            let track = recording.plan.tracks.get(track)?;
            Some(ClipAudio {
                encoding: Arc::clone(recording.hub.encoding()),
                backend: recording.plan.backend_of(track).clone(),
                config: track.encoder,
            })
        });
        Self {
            video: None,
            backend: plan.encoder_backend.clone(),
            config: plan.encoder.clone(),
            audio,
        }
    }
}

impl ProgramPipeline {
    /// Encode clips for this pipeline's stream with the parts `video`
    /// makes: an encoder and a converter of the kind this pipeline uses.
    #[must_use]
    pub fn with_clip_video(mut self, video: ClipVideoFactory) -> Self {
        self.clips.video = Some(video);
        self
    }

    /// Encoders for a clip that plays on this pipeline's stream; `None`
    /// when its launcher gave no way to open a second video encoder.
    #[must_use]
    pub fn clip_encoders(&self) -> Option<ClipEncoders> {
        let clips = &self.clips;
        Some(ClipEncoders::new(
            Arc::clone(clips.video.as_ref()?),
            clips.backend.clone(),
            clips.config.clone(),
            clips.audio.clone(),
        ))
    }
}

impl ProgramOutputs {
    /// Encoders for a clip that plays on the running stream, at the rate
    /// the stream switched its encoder to; `None` while nothing streams or
    /// when no second encoder can open beside the pipeline's.
    #[must_use]
    pub fn clip_encoders(&self) -> Option<ClipEncoders> {
        let outputs = lock(&self.outputs);
        outputs.stream.as_ref()?;
        let encoders = outputs.pipeline.as_ref()?.clip_encoders()?;
        Some(encoders.at_rate(outputs.stream_rate))
    }
}
