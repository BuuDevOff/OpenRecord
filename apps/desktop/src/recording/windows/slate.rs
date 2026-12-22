//! The emergency slate of the program's stream (TASK.md 17.6c, ADR-0300):
//! one group of frames of a still picture and silence, made by encoders of
//! its own with the settings the running pipeline's have, so that the
//! sequence headers of the connection describe it.
//!
//! The picture reaches the encoder as the canvas does: through the GPU
//! compositor for an encoder that reads textures, converted in memory for the
//! others. Whether NVENC gives
//! a second session the same headers is not checked here: the delayed lane
//! compares them and plays no slate that differs.

use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{AudioCodec, AudioEncoderConfig, VideoEncoderConfig};
use openrecord_application::services::delay_protection::slate::{EmergencySlate, SlateError};
use openrecord_application::services::program_output::{ProgramRate, ProgramSound};
use openrecord_audio_codecs::MfAacEncoder;
use openrecord_compositor::{CpuConverter, D3d11Compositor};
use openrecord_gpu::d3d11::D3d11Device;

use super::super::plan::VideoPath;

/// The sound of a slate whose stream has none: its frames are not sent.
const SILENCE: AudioEncoderConfig = AudioEncoderConfig {
    codec: AudioCodec::Aac,
    sample_rate: 48_000,
    channels: 2,
    bitrate_kbps: 160,
};

/// What a pipeline's slate is encoded with.
#[derive(Debug, Clone)]
pub(super) struct SlatePlan {
    video: VideoEncoderConfig,
    audio: AudioEncoderConfig,
}

impl SlatePlan {
    /// The slate of a pipeline whose video encoder was opened with `video`
    /// and whose stream carries the tracks of `sound`.
    pub(super) fn new(video: VideoEncoderConfig, sound: &ProgramSound) -> Self {
        let audio = sound
            .stream
            .first()
            .map_or(SILENCE, |track| AudioEncoderConfig {
                codec: track.codec,
                sample_rate: track.sample_rate,
                channels: track.channels,
                bitrate_kbps: track.bitrate_kbps,
            });
        Self { video, audio }
    }

    /// Encode it with the encoder of `path`, on the program's `device`. Blocks
    /// while a group of frames is encoded.
    pub(super) fn make(
        &self,
        path: VideoPath,
        device: Option<&Arc<D3d11Device>>,
    ) -> Result<EmergencySlate, SlateError> {
        let canvas = CanvasFormat {
            width: self.video.width,
            height: self.video.height,
            pixel_format: self.video.input_pixel_format,
            color_space: self.video.color_space,
        };
        let mut converter: Box<dyn FrameConverter> = match (path, device) {
            (path, Some(device)) if path.reads_textures() => {
                Box::new(D3d11Compositor::new(Arc::clone(device), canvas)?)
            }
            _ => Box::new(CpuConverter::new(canvas)?),
        };
        let (backend, _) = path.encoder(ProgramRate::Recording);
        let encoding = path.encoding(device);
        let mut video = block_on(encoding.open_video_encoder(&backend, self.video.clone()))?;
        let mut audio = MfAacEncoder::open(self.audio)?;
        EmergencySlate::prepare_through(video.as_mut(), converter.as_mut(), &mut audio)
    }
}

#[cfg(test)]
#[path = "slate_tests.rs"]
mod tests;
