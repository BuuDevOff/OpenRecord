//! The emergency slate of the program's stream (TASK.md 17.6c, ADR-0300):
//! one group of frames of a still picture and silence, made by encoders of
//! its own with the settings the running pipeline's have, so that the
//! sequence headers of the connection describe it.
//!
//! The picture reaches the encoder as a clip's does ([`super::clips`]).
//! Whether NVENC gives a second session the same headers is not checked
//! here: the delayed lane compares them and plays no slate that differs.

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoderConfig, EncodingPort, VideoEncoderConfig,
};
use openrecord_application::services::delay_protection::slate::{EmergencySlate, SlateError};
use openrecord_application::services::program_output::{ProgramRate, ProgramSound};
use openrecord_audio_codecs::AudioCodecRegistry;

use super::super::plan::VideoPath;
use super::clips::{canvas_of, converter};
use super::prepared::KeptDevice;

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
    /// The encoder the pipeline opened and the device it runs on, which the
    /// next starts may no longer use (ADR-0330).
    path: VideoPath,
    device: Option<KeptDevice>,
    video: VideoEncoderConfig,
    audio: AudioEncoderConfig,
}

impl SlatePlan {
    /// The slate of a pipeline whose video encoder, that of `path` on
    /// `device`, was opened with `video` and whose stream carries the
    /// tracks of `sound`.
    pub(super) fn new(
        path: VideoPath,
        device: Option<KeptDevice>,
        video: VideoEncoderConfig,
        sound: &ProgramSound,
    ) -> Self {
        let audio = sound
            .stream
            .first()
            .map_or(SILENCE, |track| AudioEncoderConfig {
                codec: track.codec,
                sample_rate: track.sample_rate,
                channels: track.channels,
                bitrate_kbps: track.bitrate_kbps,
            });
        Self {
            path,
            device,
            video,
            audio,
        }
    }

    /// Encode it. Blocks while a group of frames is encoded.
    pub(super) fn make(&self) -> Result<EmergencySlate, SlateError> {
        let device = self.device.as_ref().and_then(KeptDevice::get);
        let device = device.as_ref();
        let mut converter = converter(self.path, device, canvas_of(&self.video))?;
        let (backend, _) = self.path.encoder(ProgramRate::Recording);
        let encoding = self.path.encoding(device);
        let mut video = block_on(encoding.open_video_encoder(&backend, self.video.clone()))?;
        let registry = AudioCodecRegistry::new();
        // Without an AAC encoder nothing is delayed: every channel that
        // could be has its sound refused (ADR-0424).
        let aac = AudioCodecRegistry::aac_backend().ok_or(SlateError::NotAac(self.audio.codec))?;
        let mut audio = block_on(registry.open_audio_encoder(&aac, self.audio))?;
        EmergencySlate::prepare_through(video.as_mut(), converter.as_mut(), audio.as_mut())
    }
}

// Their sound is encoded by Media Foundation.
#[cfg(all(test, windows))]
#[path = "slate_tests.rs"]
mod tests;
