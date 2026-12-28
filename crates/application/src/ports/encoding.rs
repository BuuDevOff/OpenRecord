//! Encoder port.
//!
//! Defines the trait boundary between the application layer and the
//! encoder adapter crates. See `docs/adr/0005-encoder-abstraction.md`
//! for the design rationale.
//!
//! The hot-path encoder traits ([`VideoEncoder`], [`AudioEncoder`]) are
//! **synchronous**; they run on dedicated encoder threads and must not
//! block on async I/O. The factory [`EncodingPort`] is async because
//! it enumerates backends and allocates sessions, which happens off the
//! real-time path.

use async_trait::async_trait;
/// The bytes of a packet and of a codec configuration record, named here
/// for encoders written outside this crate.
pub use bytes::Bytes;
use openrecord_media_core::{
    AudioFrame, ColorSpace, FrameRate, FrameStorage, PixelFormat, Timestamp, VideoFrame,
};
use thiserror::Error;

use crate::errors::ApplicationError;

// ---------------------------------------------------------------------------
// Codec identifiers
// ---------------------------------------------------------------------------

/// Video codec identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    /// H.264 / AVC.
    H264,
    /// H.265 / HEVC.
    Hevc,
    /// AV1.
    Av1,
    /// VP8.
    Vp8,
    /// VP9.
    Vp9,
}

/// Audio codec identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioCodec {
    /// AAC-LC.
    Aac,
    /// Opus.
    Opus,
    /// FLAC.
    Flac,
    /// Raw PCM.
    Pcm,
}

// ---------------------------------------------------------------------------
// Rate-control, GOP, latency
// ---------------------------------------------------------------------------

/// Rate-control mode kind, independent of its parameters.
///
/// Used by [`BackendDescriptor::rate_control_modes`] to advertise what a
/// backend supports before a caller builds a full [`RateControlMode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateControlModeKind {
    /// Constant bitrate.
    Cbr,
    /// Variable bitrate with an average and a cap.
    Vbr,
    /// Constant quality (CRF / ICQ / global-quality).
    Cq,
    /// Constant quantization parameter.
    Cqp,
}

/// Rate-control mode and its parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateControlMode {
    /// Constant bitrate, with a VBV buffer size in milliseconds.
    ConstantBitrate {
        /// Target bitrate in kilobits per second.
        bitrate_kbps: u32,
        /// VBV buffer size in milliseconds.
        buffer_ms: u32,
    },
    /// Variable bitrate with an average and a maximum.
    VariableBitrate {
        /// Average bitrate target in kilobits per second.
        average_kbps: u32,
        /// Peak bitrate cap in kilobits per second.
        max_kbps: u32,
    },
    /// Constant quality: lower is better, 0..=51 for H.264/HEVC CRF.
    ConstantQuality {
        /// Quality target (CRF for software, ICQ for hardware).
        quality: u8,
    },
    /// Constant quantization parameter.
    ConstantQuantization {
        /// Quantization parameter, 0..=51.
        qp: u8,
    },
}

impl RateControlMode {
    /// Return the kind of this rate-control configuration.
    #[must_use]
    pub const fn kind(self) -> RateControlModeKind {
        match self {
            Self::ConstantBitrate { .. } => RateControlModeKind::Cbr,
            Self::VariableBitrate { .. } => RateControlModeKind::Vbr,
            Self::ConstantQuality { .. } => RateControlModeKind::Cq,
            Self::ConstantQuantization { .. } => RateControlModeKind::Cqp,
        }
    }
}

/// Group-of-pictures configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GopConfig {
    /// Maximum number of frames between keyframes.
    pub keyframe_interval_frames: u32,
    /// Maximum number of consecutive B-frames; `0` disables them.
    pub max_b_frames: u8,
    /// Whether the encoder may insert extra keyframes at scene cuts.
    pub scene_cut_detection: bool,
}

impl GopConfig {
    /// A streaming-friendly GOP: 2-second interval at 60 FPS, no B-frames.
    #[must_use]
    pub const fn streaming_default(fps: u32) -> Self {
        Self {
            keyframe_interval_frames: fps * 2,
            max_b_frames: 0,
            scene_cut_detection: false,
        }
    }
}

/// Encoder latency mode. Separate from quality because latency is
/// primarily about lookahead window size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LatencyMode {
    /// No lookahead, no B-frames. Streaming default.
    ZeroLatency,
    /// Minimal lookahead. Low-latency streaming.
    LowLatency,
    /// Moderate lookahead. Balanced recording.
    Balanced,
    /// Generous lookahead. Recording only.
    HighQuality,
}

/// Coarse speed vs. quality preset. Each backend maps this to its own
/// scale (`x264` preset names, NVENC presets, QSV target-usage, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QualityPreset {
    /// Prioritize speed above all else.
    UltraFast,
    /// Faster than real time, lower quality.
    Fast,
    /// Default balance.
    Balanced,
    /// Slower than real time, higher quality.
    HighQuality,
    /// Slowest, best quality.
    Placebo,
}

// ---------------------------------------------------------------------------
// Encoder configs
// ---------------------------------------------------------------------------

/// Video encoder configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoEncoderConfig {
    /// Target codec.
    pub codec: VideoCodec,
    /// Expected input pixel format.
    pub input_pixel_format: PixelFormat,
    /// Encoded width in pixels.
    pub width: u32,
    /// Encoded height in pixels.
    pub height: u32,
    /// Target frame rate.
    pub frame_rate: FrameRate,
    /// Color space description.
    pub color_space: ColorSpace,
    /// Rate-control mode and parameters.
    pub rate_control: RateControlMode,
    /// Group-of-pictures configuration.
    pub gop: GopConfig,
    /// Quality preset.
    pub preset: QualityPreset,
    /// Latency mode.
    pub latency: LatencyMode,
}

/// Audio encoder configuration.
#[derive(Debug, Clone, Copy)]
pub struct AudioEncoderConfig {
    /// Target codec.
    pub codec: AudioCodec,
    /// Sample rate in Hertz.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: u8,
    /// Target bitrate in kilobits per second (ignored for PCM/FLAC).
    pub bitrate_kbps: u32,
}

// ---------------------------------------------------------------------------
// Backend descriptors
// ---------------------------------------------------------------------------

/// Opaque, stable identifier of a backend (e.g. `"software.x264"` or
/// `"hardware.nvenc"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BackendId(pub String);

impl BackendId {
    /// Construct a backend identifier from a string slice.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Return the identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for BackendId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What family of backend this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// CPU software encoder (x264, x265, libaom, …).
    Software,
    /// NVIDIA NVENC.
    HardwareNvidia,
    /// AMD AMF.
    HardwareAmd,
    /// Intel Quick Sync / oneVPL.
    HardwareIntel,
    /// Apple VideoToolbox.
    HardwareApple,
    /// Linux VA-API.
    HardwareVaApi,
    /// Any other backend not yet enumerated.
    HardwareOther,
}

/// Capability matrix for one backend.
#[derive(Debug, Clone)]
pub struct BackendDescriptor {
    /// Opaque identifier.
    pub id: BackendId,
    /// Human-readable name.
    pub display_name: String,
    /// Family.
    pub kind: BackendKind,
    /// Video codecs this backend can encode.
    pub supported_video_codecs: Vec<VideoCodec>,
    /// Audio codecs this backend can encode.
    pub supported_audio_codecs: Vec<AudioCodec>,
    /// Pixel formats this backend accepts as input.
    pub supported_pixel_formats: Vec<PixelFormat>,
    /// Rate-control modes the backend advertises.
    pub rate_control_modes: Vec<RateControlModeKind>,
    /// Maximum encoded width in pixels.
    pub max_width: u32,
    /// Maximum encoded height in pixels.
    pub max_height: u32,
    /// Maximum frame-rate numerator (paired with [`Self::max_fps_den`]).
    pub max_fps_num: u32,
    /// Maximum frame-rate denominator.
    pub max_fps_den: u32,
    /// Whether the backend supports B-frames.
    pub supports_b_frames: bool,
    /// Whether the backend can output HDR metadata.
    pub supports_hdr: bool,
}

impl BackendDescriptor {
    /// Return `true` when [`Self`] advertises support for `codec`.
    #[must_use]
    pub fn supports_video_codec(&self, codec: VideoCodec) -> bool {
        self.supported_video_codecs.contains(&codec)
    }

    /// Return `true` when [`Self`] advertises support for `kind`.
    #[must_use]
    pub fn supports_rate_control(&self, kind: RateControlModeKind) -> bool {
        self.rate_control_modes.contains(&kind)
    }

    /// Return `true` when [`Self`] can be opened for `config` purely on
    /// the declared capability matrix. Backends may still refuse at
    /// `open` time for reasons that cannot be expressed statically
    /// (GPU generation, driver version, licence state).
    #[must_use]
    pub fn accepts_video_config(&self, config: &VideoEncoderConfig) -> bool {
        self.supports_video_codec(config.codec)
            && self
                .supported_pixel_formats
                .contains(&config.input_pixel_format)
            && self.supports_rate_control(config.rate_control.kind())
            && config.width <= self.max_width
            && config.height <= self.max_height
            && (self.supports_b_frames || config.gop.max_b_frames == 0)
    }
}

// ---------------------------------------------------------------------------
// Encoded packet
// ---------------------------------------------------------------------------

/// How the payload of an [`EncodedPacket`] is laid out.
///
/// H.264 and HEVC encoders hand out NAL units either behind start codes
/// or behind 4-byte lengths, the form MP4 and FLV store; a consumer that
/// needs the other form converts (ADR-0051).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PacketFraming {
    /// One frame as the codec defines it, with no framing of its own:
    /// audio packets (one AAC frame, for example).
    Raw,
    /// H.264 or HEVC NAL units, each behind a start code (Annex B of
    /// ITU-T H.264 and H.265).
    AnnexB,
    /// H.264 or HEVC NAL units, each behind its length as a 4-byte
    /// big-endian number (ISO/IEC 14496-15 with `lengthSizeMinusOne` 3).
    LengthPrefixed4,
    /// AV1 OBUs in the low-overhead bitstream format, each with its size
    /// field (AV1 specification, section 5.2).
    Obu,
}

/// One encoded packet handed from an encoder to one or more consumers.
#[derive(Debug, Clone)]
pub struct EncodedPacket {
    /// Video codec that produced this packet, if video. `None` means
    /// audio; the audio codec is carried out-of-band in the
    /// [`AudioEncoderConfig`] of the producing session.
    pub video_codec: Option<VideoCodec>,
    /// How [`Self::data`] is laid out.
    pub framing: PacketFraming,
    /// Encoded payload, reference-counted for zero-copy fan-out.
    pub data: Bytes,
    /// Presentation timestamp.
    pub pts: Timestamp,
    /// Decoding timestamp. For codecs without B-frames `dts == pts`.
    pub dts: Timestamp,
    /// Whether this packet begins with a keyframe (IDR for H.264/HEVC).
    pub is_keyframe: bool,
}

impl EncodedPacket {
    /// The end mark of an audio stream (ADR-0310): the packet that
    /// follows, whose decoding time is `last`, is the stream's last one,
    /// and what it decodes past `end` is padding the encoder added.
    ///
    /// It carries no payload, and a decoding time one tick before the
    /// packet it announces, so a stream with a mark keeps its times in
    /// order. An encoder whose padding containers can leave out sends
    /// one; muxers read it with [`audio_end_at`](Self::audio_end_at) and
    /// never store it.
    #[must_use]
    pub fn audio_end(last: Timestamp, end: Timestamp) -> Self {
        Self {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::new(),
            pts: end,
            dts: Timestamp {
                ticks: last.ticks - 1,
                ..last
            },
            is_keyframe: true,
        }
    }

    /// Where the audio ends, when this is an [end mark](Self::audio_end).
    #[must_use]
    pub fn audio_end_at(&self) -> Option<Timestamp> {
        (self.video_codec.is_none() && self.data.is_empty()).then_some(self.pts)
    }

    /// Where the packet stands on its track: its presentation time, or
    /// for an [end mark](Self::audio_end) that of the packet it
    /// announces, which it must stay with. What shares a track out by
    /// time compares this, not the time a mark says the audio ends at.
    #[must_use]
    pub fn stands_at(&self) -> Timestamp {
        if self.audio_end_at().is_none() {
            return self.pts;
        }
        Timestamp {
            ticks: self.dts.ticks + 1,
            ..self.dts
        }
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors raised by encoder backends.
#[derive(Debug, Clone, Error)]
pub enum EncoderError {
    /// The config asks for a combination the backend declines.
    #[error("unsupported encoder config: {0}")]
    UnsupportedConfig(String),

    /// Backend-specific initialisation failed.
    #[error("encoder init failed: {0}")]
    InitializationFailed(String),

    /// The underlying device (GPU, codec engine) was lost. Orchestration
    /// may attempt a single transparent reopen before surfacing the
    /// error to the user.
    #[error("device lost")]
    DeviceLost,

    /// A frame passed to [`VideoEncoder::feed`] was invalid for the
    /// current session (wrong format, wrong dimensions, …).
    #[error("invalid frame: {0}")]
    InvalidFrame(String),

    /// The backend cannot accept the frame right now; back off.
    #[error("encoder busy")]
    EncoderBusy,

    /// Any other backend error, with the backend identifier for
    /// diagnostics.
    #[error("backend {backend} failed: {message}")]
    BackendError {
        /// Backend identifier.
        backend: BackendId,
        /// Error message from the backend.
        message: String,
    },
}

// ---------------------------------------------------------------------------
// Encoder sessions (hot path, sync)
// ---------------------------------------------------------------------------

/// A live video-encoder session, driven by the encoder thread.
///
/// `drain` and `flush` take a mutable `Vec<EncodedPacket>` provided by
/// the caller so the encoder thread can own a single reusable scratch
/// buffer and avoid per-frame heap churn in the steady state.
pub trait VideoEncoder: Send + std::fmt::Debug {
    /// Submit one frame for encoding.
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError>;

    /// Pull every packet the backend has produced so far into `out`.
    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// Signal end of stream, drain the remaining packets and allow the
    /// backend to finalise its internal state.
    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// Ask the backend to emit the next frame as a keyframe.
    fn request_keyframe(&mut self);

    /// Return the session's negotiated configuration, with the rate
    /// control in use after a [`switch_rate`](Self::switch_rate).
    fn config(&self) -> &VideoEncoderConfig;

    /// Switch to `mode` from the next frame on, which is a keyframe when
    /// `keyframe` is set; the codec, size, GOP and format stay, so the
    /// codec configuration record stays valid (ADR-0090).
    ///
    /// # Errors
    ///
    /// [`EncoderError::UnsupportedConfig`] when this encoder cannot change
    /// its rate while it runs, which is the default; another error when
    /// the switch failed, after which the encoder keeps its previous rate.
    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        let _ = (mode, keyframe);
        Err(EncoderError::UnsupportedConfig(
            "this encoder cannot change its rate while it runs".into(),
        ))
    }

    /// Codec configuration record that containers store next to the
    /// stream: the `av1C` payload for AV1, `avcC` for H.264, `hvcC` for
    /// HEVC. `None` when the codec needs none or the backend produces
    /// synthetic packets.
    fn codec_config(&self) -> Option<Bytes> {
        None
    }

    /// Where the frames given to [`feed`](Self::feed) must live: CPU
    /// memory, or textures of one GPU backend (ADR-0017). Frames from
    /// another storage are refused with [`EncoderError::InvalidFrame`].
    /// CPU by default.
    fn input_storage(&self) -> FrameStorage {
        FrameStorage::Cpu
    }
}

/// A live audio-encoder session, driven by the encoder thread.
///
/// Timing contract (ADR-0022): packets are stamped in the
/// `1/sample_rate` time base, and decoded sample `n` of the stream
/// (counted from the first sample of the first packet) stands for media
/// time `first_packet.pts + n`. An encoder that delays its input by
/// [`AudioEncoder::delay_samples`] priming samples therefore stamps its
/// first packet `delay_samples()` before the first input sample, so the
/// input keeps its own timestamps once decoded; an encoder without delay
/// stamps packets with the time of their first input sample.
pub trait AudioEncoder: Send + std::fmt::Debug {
    /// Submit one audio frame for encoding.
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError>;

    /// Pull every packet the backend has produced so far into `out`.
    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// Signal end of stream.
    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError>;

    /// Return the session's negotiated configuration.
    fn config(&self) -> &AudioEncoderConfig;

    /// Codec configuration record for containers: `AudioSpecificConfig`
    /// for AAC, the `OpusHead` payload for Opus. `None` when not needed.
    fn codec_config(&self) -> Option<Bytes> {
        None
    }

    /// Priming samples a decoder outputs before the first input sample
    /// (the encoder delay). Containers hide them with an edit list. `0`
    /// for encoders without delay.
    fn delay_samples(&self) -> u32 {
        0
    }
}

// ---------------------------------------------------------------------------
// Factory port (lifecycle, async)
// ---------------------------------------------------------------------------

/// Encoder factory port.
#[async_trait]
pub trait EncodingPort: Send + Sync {
    /// Return every backend currently available on this host.
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError>;

    /// Open a video-encoder session on the backend identified by `id`.
    ///
    /// Implementations must validate `config` against the backend's
    /// capability matrix and reject any combination the matrix cannot
    /// honour with [`EncoderError::UnsupportedConfig`].
    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError>;

    /// Open an audio-encoder session on the backend identified by `id`.
    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_descriptor() -> BackendDescriptor {
        BackendDescriptor {
            id: BackendId::new("software.x264"),
            display_name: "x264 (software)".into(),
            kind: BackendKind::Software,
            supported_video_codecs: vec![VideoCodec::H264],
            supported_audio_codecs: vec![],
            supported_pixel_formats: vec![PixelFormat::Nv12, PixelFormat::I420],
            rate_control_modes: vec![
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
            ],
            max_width: 4096,
            max_height: 2160,
            max_fps_num: 60,
            max_fps_den: 1,
            supports_b_frames: true,
            supports_hdr: false,
        }
    }

    fn sample_config() -> VideoEncoderConfig {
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

    #[test]
    fn descriptor_accepts_a_matching_h264_cbr_config() {
        let descriptor = sample_descriptor();
        let config = sample_config();
        assert!(descriptor.accepts_video_config(&config));
    }

    #[test]
    fn descriptor_rejects_av1_when_not_listed() {
        let descriptor = sample_descriptor();
        let mut config = sample_config();
        config.codec = VideoCodec::Av1;
        assert!(!descriptor.accepts_video_config(&config));
    }

    #[test]
    fn descriptor_rejects_pixel_format_outside_matrix() {
        let descriptor = sample_descriptor();
        let mut config = sample_config();
        config.input_pixel_format = PixelFormat::P010;
        assert!(!descriptor.accepts_video_config(&config));
    }

    #[test]
    fn descriptor_rejects_bframes_when_backend_has_none() {
        let mut descriptor = sample_descriptor();
        descriptor.supports_b_frames = false;
        let mut config = sample_config();
        config.gop.max_b_frames = 2;
        assert!(!descriptor.accepts_video_config(&config));
    }

    /// An audio encoder written before `delay_samples` existed: it
    /// implements only the required methods.
    #[derive(Debug)]
    struct LegacyAudioEncoder(AudioEncoderConfig);

    impl AudioEncoder for LegacyAudioEncoder {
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
            &self.0
        }
    }

    #[test]
    fn audio_encoders_without_delay_report_none() {
        let encoder = LegacyAudioEncoder(AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
        });
        assert_eq!(encoder.delay_samples(), 0);
        assert_eq!(encoder.codec_config(), None);
    }

    #[test]
    fn rate_control_kind_matches_variant() {
        assert_eq!(
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: 2_000,
            }
            .kind(),
            RateControlModeKind::Cbr
        );
        assert_eq!(
            RateControlMode::VariableBitrate {
                average_kbps: 6_000,
                max_kbps: 12_000,
            }
            .kind(),
            RateControlModeKind::Vbr
        );
        assert_eq!(
            RateControlMode::ConstantQuality { quality: 22 }.kind(),
            RateControlModeKind::Cq
        );
        assert_eq!(
            RateControlMode::ConstantQuantization { qp: 25 }.kind(),
            RateControlModeKind::Cqp
        );
    }
}
