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
//! Implemented today: the software AV1 encoder ([`Rav1eBackend`],
//! ADR-0009), Media Foundation's H.264 and HEVC encoder MFTs on Windows
//! ([`media_foundation`], ADR-0237; only its Windows modules use
//! `unsafe`), the graphics card's H.264 and HEVC encoders on Linux
//! ([`vaapi`], ADR-0388; only its Linux modules use `unsafe`), Apple's
//! H.264 and HEVC encoders on macOS ([`video_toolbox`], ADR-0386; only its
//! macOS modules use `unsafe`), and the [`NullBackendRegistry`] fixture.
//! The fixture's
//! encoders run no codec: each fed frame yields one synthetic packet
//! whose payload is the frame's timestamp, with keyframes at the
//! configured GOP interval. That is enough for integration tests and the
//! composition root to exercise the whole port. See
//! `docs/adr/0005-encoder-abstraction.md`.

#![deny(unsafe_code)]
#![deny(missing_docs)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind,
    EncodedPacket, EncoderError, EncodingPort, PacketFraming, RateControlModeKind, VideoCodec,
    VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{AudioFrame, PixelFormat, Timestamp, VideoFrame};
use tracing::info;

pub mod media_foundation;
mod software_av1;
pub mod vaapi;
pub mod video_toolbox;

#[cfg(windows)]
pub use media_foundation::MediaFoundationBackend;
pub use media_foundation::{MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID};
pub use software_av1::{Rav1eBackend, Rav1eVideoEncoder, ThreadedRav1e, RAV1E_BACKEND_ID};
#[cfg(target_os = "linux")]
pub use vaapi::VaapiBackend;
pub use vaapi::VAAPI_BACKEND_ID;
#[cfg(target_os = "macos")]
pub use video_toolbox::VideoToolboxBackend;
pub use video_toolbox::{VT_HARDWARE_BACKEND_ID, VT_SOFTWARE_BACKEND_ID};

/// Payload of a synthetic packet: the frame timestamp's ticks, little
/// endian, so tests can check that packets map back to their frames.
fn synthetic_payload(pts: Timestamp) -> Bytes {
    Bytes::copy_from_slice(&pts.ticks.to_le_bytes())
}

/// The framing a real encoder of `codec` hands out: start codes for H.264
/// and HEVC, OBUs for AV1, nothing of its own for VP8 and VP9.
fn framing_of(codec: VideoCodec) -> PacketFraming {
    match codec {
        VideoCodec::H264 | VideoCodec::Hevc => PacketFraming::AnnexB,
        VideoCodec::Av1 => PacketFraming::Obu,
        VideoCodec::Vp8 | VideoCodec::Vp9 => PacketFraming::Raw,
    }
}

/// Shared counters used by the Null fixture to prove that the trait
/// methods flow through the port.
#[derive(Debug, Default)]
pub struct NullEncoderMetrics {
    /// Number of frames fed since open.
    pub frames_fed: AtomicU64,
    /// Number of keyframe requests received.
    pub keyframe_requests: AtomicU64,
}

/// Fixture video encoder. Validates each frame against the session and
/// emits one synthetic packet per frame; no codec runs.
#[derive(Debug)]
pub struct NullVideoEncoder {
    config: VideoEncoderConfig,
    metrics: Arc<NullEncoderMetrics>,
    pending: Vec<EncodedPacket>,
    /// Frames emitted since the last keyframe; `None` before the first.
    frames_since_keyframe: Option<u32>,
    keyframe_requested: bool,
}

impl NullVideoEncoder {
    /// Build a Null encoder bound to `config`.
    #[must_use]
    pub fn new(config: VideoEncoderConfig) -> Self {
        Self {
            config,
            metrics: Arc::new(NullEncoderMetrics::default()),
            pending: Vec::new(),
            frames_since_keyframe: None,
            keyframe_requested: false,
        }
    }

    /// Decide whether the next frame is a keyframe: the first frame, a
    /// requested one, or one that completes the GOP interval.
    fn next_is_keyframe(&mut self) -> bool {
        let interval = self.config.gop.keyframe_interval_frames.max(1);
        let keyframe = self.keyframe_requested
            || self
                .frames_since_keyframe
                .is_none_or(|count| count + 1 >= interval);
        self.frames_since_keyframe = Some(if keyframe {
            0
        } else {
            self.frames_since_keyframe.unwrap_or(0) + 1
        });
        self.keyframe_requested = false;
        keyframe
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
        let is_keyframe = self.next_is_keyframe();
        let pts = frame.pts();
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: framing_of(self.config.codec),
            data: synthetic_payload(pts),
            pts,
            dts: pts,
            is_keyframe,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.drain(out)
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
        self.metrics
            .keyframe_requests
            .fetch_add(1, Ordering::Relaxed);
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }
}

/// Fixture audio encoder. Emits one synthetic packet per frame; every
/// audio packet is a sync sample.
#[derive(Debug)]
pub struct NullAudioEncoder {
    config: AudioEncoderConfig,
    pending: Vec<EncodedPacket>,
}

impl NullAudioEncoder {
    /// Build a Null audio encoder bound to `config`.
    #[must_use]
    pub const fn new(config: AudioEncoderConfig) -> Self {
        Self {
            config,
            pending: Vec::new(),
        }
    }
}

impl AudioEncoder for NullAudioEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if frame.sample_rate != self.config.sample_rate {
            return Err(EncoderError::InvalidFrame(format!(
                "frame sample rate {} does not match session {}",
                frame.sample_rate, self.config.sample_rate
            )));
        }
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: synthetic_payload(frame.pts),
            pts: frame.pts,
            dts: frame.pts,
            is_keyframe: true,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.drain(out)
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
        make_frame_at(width, height, format, 0)
    }

    fn make_frame_at(width: u32, height: u32, format: PixelFormat, index: i64) -> VideoFrame {
        VideoFrame::Cpu {
            format,
            width,
            height,
            stride: width,
            data: Arc::from(vec![0u8; ((width * height * 3) / 2) as usize].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: FrameRate::FPS_60.pts(index),
        }
    }

    fn keyframe_pattern(
        encoder: &mut NullVideoEncoder,
        indices: std::ops::Range<i64>,
    ) -> Vec<bool> {
        let mut out = Vec::new();
        for index in indices {
            encoder
                .feed(&make_frame_at(1920, 1080, PixelFormat::Nv12, index))
                .unwrap();
        }
        encoder.drain(&mut out).unwrap();
        out.iter().map(|packet| packet.is_keyframe).collect()
    }

    #[test]
    fn null_video_encoder_emits_one_packet_per_frame_with_the_frame_timestamp() {
        let mut enc = NullVideoEncoder::new(make_config());
        enc.feed(&make_frame_at(1920, 1080, PixelFormat::Nv12, 5))
            .unwrap();
        let mut out = Vec::new();
        enc.drain(&mut out).unwrap();
        assert_eq!(out.len(), 1);
        let packet = &out[0];
        assert_eq!(packet.pts, FrameRate::FPS_60.pts(5));
        assert_eq!(packet.dts, packet.pts);
        assert_eq!(packet.video_codec, Some(VideoCodec::H264));
        assert_eq!(packet.data.as_ref(), &5_i64.to_le_bytes());
        // Draining again yields nothing: packets are handed out once.
        enc.drain(&mut out).unwrap();
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn null_video_encoder_places_keyframes_on_the_gop_interval_and_on_request() {
        let mut config = make_config();
        config.gop.keyframe_interval_frames = 3;
        let mut enc = NullVideoEncoder::new(config);
        assert_eq!(
            keyframe_pattern(&mut enc, 0..7),
            vec![true, false, false, true, false, false, true]
        );
        enc.request_keyframe();
        assert_eq!(
            keyframe_pattern(&mut enc, 7..11),
            vec![true, false, false, true]
        );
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
    fn null_audio_encoder_emits_sync_packets_and_checks_the_sample_rate() {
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
        assert_eq!(out.len(), 1);
        assert!(out[0].is_keyframe);
        assert_eq!(out[0].video_codec, None);
        assert_eq!(out[0].pts, Timestamp::new(0, 48_000));

        let mut wrong_rate = make_audio_frame();
        wrong_rate.sample_rate = 44_100;
        assert!(matches!(
            enc.feed(&wrong_rate),
            Err(EncoderError::InvalidFrame(_))
        ));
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
