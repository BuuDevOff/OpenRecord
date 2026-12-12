//! Open Record — encoder adapters.
//!
//! This crate is the implementation side of the port declared in
//! [`openrecord_application::ports::encoding`]. It will host:
//!
//! - **Software encoders:** x264, x265, libaom-av1, rav1e, libopus,
//!   FDK-AAC where licensing permits.
//! - **Hardware encoders:** NVENC, AMF, Intel Quick Sync / oneVPL,
//!   VA-API (Linux), VideoToolbox (macOS).
//! - A capability registry that enumerates whichever backends compiled
//!   on the current target.
//!
//! Only the [`NullBackendRegistry`] fixture is implemented today. It
//! never produces real packets and exists solely so integration tests
//! and the composition root can exercise the port before a real backend
//! lands (ADR-0007). See `docs/adr/0005-encoder-abstraction.md`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind,
    EncodedPacket, EncoderError, EncodingPort, RateControlModeKind, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{AudioFrame, PixelFormat, VideoFrame};
use tracing::info;

/// Shared counters used by the Null fixture to prove that the trait
/// methods flow through the port.
#[derive(Debug, Default)]
pub struct NullEncoderMetrics {
    /// Number of frames fed since open.
    pub frames_fed: AtomicU64,
    /// Number of keyframe requests received.
    pub keyframe_requests: AtomicU64,
}

/// Fixture video encoder. Accepts any matching frame, emits no packets.
#[derive(Debug)]
pub struct NullVideoEncoder {
    config: VideoEncoderConfig,
    metrics: Arc<NullEncoderMetrics>,
}

impl NullVideoEncoder {
    /// Build a Null encoder bound to `config`.
    #[must_use]
    pub fn new(config: VideoEncoderConfig) -> Self {
        Self {
            config,
            metrics: Arc::new(NullEncoderMetrics::default()),
        }
    }

    /// Shared handle to the fixture's observable metrics.
    #[must_use]
    pub fn metrics(&self) -> Arc<NullEncoderMetrics> {
        self.metrics.clone()
    }
}

impl VideoEncoder for NullVideoEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let (w, h) = frame.size();
        if w != self.config.width || h != self.config.height {
            return Err(EncoderError::InvalidFrame(format!(
                "frame {w}x{h} does not match session {}x{}",
                self.config.width, self.config.height
            )));
        }
        if frame.format() != self.config.input_pixel_format {
            return Err(EncoderError::InvalidFrame(format!(
                "frame pixel format {:?} does not match session {:?}",
                frame.format(),
                self.config.input_pixel_format
            )));
        }
        self.metrics.frames_fed.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn drain(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        Ok(())
    }

    fn flush(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        Ok(())
    }

    fn request_keyframe(&mut self) {
        self.metrics
            .keyframe_requests
            .fetch_add(1, Ordering::Relaxed);
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }
}

/// Fixture audio encoder. Accepts any frame, emits no packets.
#[derive(Debug)]
pub struct NullAudioEncoder {
    config: AudioEncoderConfig,
}

impl NullAudioEncoder {
    /// Build a Null audio encoder bound to `config`.
    #[must_use]
    pub const fn new(config: AudioEncoderConfig) -> Self {
        Self { config }
    }
}

impl AudioEncoder for NullAudioEncoder {
    fn feed(&mut self, _frame: &AudioFrame) -> Result<(), EncoderError> {
        Ok(())
    }

    fn drain(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        Ok(())
    }

    fn flush(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }
}

/// [`EncodingPort`] implementation that only exposes the Null fixture
/// backend. It lets the composition root wire the encoder path end to
/// end before any real backend compiles.
#[derive(Debug, Default)]
pub struct NullBackendRegistry;

impl NullBackendRegistry {
    /// Identifier of the fixture backend.
    pub const ID: &'static str = "fixture.null";

    /// Return the single fixture [`BackendDescriptor`].
    #[must_use]
    pub fn descriptor() -> BackendDescriptor {
        BackendDescriptor {
            id: BackendId::new(Self::ID),
            display_name: "Null fixture encoder".into(),
            kind: BackendKind::Software,
            supported_video_codecs: vec![
                VideoCodec::H264,
                VideoCodec::Hevc,
                VideoCodec::Av1,
                VideoCodec::Vp8,
                VideoCodec::Vp9,
            ],
            supported_audio_codecs: vec![
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Flac,
                AudioCodec::Pcm,
            ],
            supported_pixel_formats: vec![
                PixelFormat::Nv12,
                PixelFormat::P010,
                PixelFormat::Bgra8,
                PixelFormat::Rgba8,
                PixelFormat::I420,
                PixelFormat::I422,
                PixelFormat::I444,
            ],
            rate_control_modes: vec![
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
                RateControlModeKind::Cqp,
            ],
            max_width: 7680,
            max_height: 4320,
            max_fps_num: 240,
            max_fps_den: 1,
            supports_b_frames: true,
            supports_hdr: true,
        }
    }
}

#[async_trait]
impl EncodingPort for NullBackendRegistry {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(vec![Self::descriptor()])
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        if backend.as_str() != Self::ID {
            return Err(EncoderError::UnsupportedConfig(format!(
                "unknown backend {}",
                backend.as_str()
            )));
        }
        let descriptor = Self::descriptor();
        if !descriptor.accepts_video_config(&config) {
            return Err(EncoderError::UnsupportedConfig(
                "fixture backend rejected the config".into(),
            ));
        }
        info!(
            codec = ?config.codec,
            width = config.width,
            height = config.height,
            preset = ?config.preset,
            "opening null video encoder (fixture)"
        );
        Ok(Box::new(NullVideoEncoder::new(config)))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        if backend.as_str() != Self::ID {
            return Err(EncoderError::UnsupportedConfig(format!(
                "unknown backend {}",
                backend.as_str()
            )));
        }
        Ok(Box::new(NullAudioEncoder::new(config)))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::{
        AudioCodec, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    };
    use openrecord_media_core::{
        AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
        VideoFrame,
    };

    use super::*;

    fn make_config() -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: 2_000,
            },
            gop: GopConfig::streaming_default(60),
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        }
    }

    fn make_frame(width: u32, height: u32, format: PixelFormat) -> VideoFrame {
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride: width,
            data: Arc::from(vec![0u8; ((width * height * 3) / 2) as usize].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        }
    }

    fn make_audio_frame() -> AudioFrame {
        AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::Stereo,
            sample_rate: 48_000,
            samples_per_channel: 1024,
            data: Arc::from(vec![0u8; 1024 * 2 * 4].into_boxed_slice()),
            pts: Timestamp::new(0, 48_000),
        }
    }

    #[test]
    fn null_video_encoder_counts_fed_frames_and_keyframe_requests() {
        let mut enc = NullVideoEncoder::new(make_config());
        let metrics = enc.metrics();
        enc.feed(&make_frame(1920, 1080, PixelFormat::Nv12))
            .unwrap();
        enc.feed(&make_frame(1920, 1080, PixelFormat::Nv12))
            .unwrap();
        enc.request_keyframe();
        assert_eq!(metrics.frames_fed.load(Ordering::Relaxed), 2);
        assert_eq!(metrics.keyframe_requests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn null_video_encoder_rejects_size_mismatch() {
        let mut enc = NullVideoEncoder::new(make_config());
        let err = enc
            .feed(&make_frame(1280, 720, PixelFormat::Nv12))
            .unwrap_err();
        assert!(matches!(err, EncoderError::InvalidFrame(_)));
    }

    #[test]
    fn null_video_encoder_rejects_pixel_format_mismatch() {
        let mut enc = NullVideoEncoder::new(make_config());
        let err = enc
            .feed(&make_frame(1920, 1080, PixelFormat::P010))
            .unwrap_err();
        assert!(matches!(err, EncoderError::InvalidFrame(_)));
    }

    #[test]
    fn null_audio_encoder_accepts_any_matching_frame() {
        let config = AudioEncoderConfig {
            codec: AudioCodec::Opus,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 128,
        };
        let mut enc = NullAudioEncoder::new(config);
        enc.feed(&make_audio_frame()).unwrap();
        let mut out = Vec::new();
        enc.flush(&mut out).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn fixture_registry_round_trip_through_the_port() {
        futures::executor::block_on(async {
            let registry = NullBackendRegistry;
            let descriptors = registry.describe_backends().await.unwrap();
            assert_eq!(descriptors.len(), 1);
            assert_eq!(descriptors[0].id.as_str(), NullBackendRegistry::ID);
            assert!(descriptors[0].accepts_video_config(&make_config()));

            let bogus = BackendId::new("hardware.pigeon");
            let err = registry
                .open_video_encoder(&bogus, make_config())
                .await
                .unwrap_err();
            assert!(matches!(err, EncoderError::UnsupportedConfig(_)));
        });
    }
}
