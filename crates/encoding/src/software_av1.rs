//! Software AV1 encoder backed by rav1e (ADR-0009).
//!
//! The cross-platform fallback: pure Rust, royalty-free, runs on every CI
//! runner. It is far from real time at high resolutions; hardware
//! backends are the production path.

use std::num::NonZeroU8;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind, EncodedPacket,
    EncoderError, EncodingPort, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    RateControlModeKind, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::output::{EncoderControls, PRESETS};
use openrecord_application::services::encoder_settings::{check_video_settings, EncoderLimits};
use openrecord_application::ApplicationError;
use openrecord_media_core::{
    ColorPrimaries, ColorRange, FrameRate, MatrixCoefficients, PixelFormat, Timestamp,
    TransferFunction, VideoFrame,
};

use rav1e::prelude::{
    ChromaSampling, ColorDescription, Config, Context, EncoderConfig, EncoderStatus, Frame,
    FrameParameters, FrameType, FrameTypeOverride, Opaque, PixelRange, Rational,
    SceneDetectionSpeed, SpeedSettings,
};

/// Identifier of this backend.
pub const RAV1E_BACKEND_ID: &str = "software.rav1e";

/// rav1e quantizers run from 0 to 255; the port's quality scale follows
/// H.264 (0 to 51, checked before), so each step is 5 rav1e steps.
fn to_rav1e_quantizer(value: u8) -> usize {
    usize::from(value) * 5
}

/// The rav1e quantizer that leaves its rate control uncapped. In bitrate
/// mode rav1e reads any `quantizer` below 255 as the highest it may use,
/// and its default is 100, so a low bitrate on busy pictures overshot.
const UNCAPPED_QUANTIZER: usize = 255;

/// The lowest rav1e quantizer of a bitrate mode, whatever is left of its
/// bitrate; [`to_rav1e_quantizer`] of quality 8.
///
/// Without one, rav1e 0.8.1 aims every next frame of a picture that cannot
/// spend its bitrate (a still or black scene) at a finer quantizer than
/// the last, below the finest there is, until its 64-bit logarithm
/// overflows: a debug build panics after 1 to 11 seconds, a release build
/// goes on from a wrapped value, and was measured to write the seconds
/// after the next scene change at a hundredth of their bitrate, their
/// picture unreadable. The floor holds the aim where it is. It
/// is also what the frames after a cut are first encoded at, before the
/// rate control has seen them, so it is no finer than the eye needs
/// (ADR-0349).
const FINEST_QUANTIZER: u8 = 40;

/// The longest RDO lookahead under [`LatencyMode::LowLatency`]: the
/// lookahead of rav1e's fastest presets (speed 8 and up), so slower
/// presets do not add latency a low-latency output did not ask for.
const LOW_LATENCY_LOOKAHEAD: usize = 10;

/// The shortest and longest rate-control reservoirs rav1e takes, in
/// frames (`InvalidReservoirFrameDelay` outside them).
const RESERVOIR_FRAMES: std::ops::RangeInclusive<u64> = 12..=131_072;

/// The reservoir of a constant bitrate: its buffer in frames at `rate`,
/// rounded, inside [`RESERVOIR_FRAMES`]. A buffer shorter than 12 frames
/// is held over 12.
fn reservoir_frames(buffer_ms: u32, rate: FrameRate) -> i32 {
    let frames = (u64::from(buffer_ms) * u64::from(rate.num) + u64::from(rate.den) * 500)
        / (u64::from(rate.den) * 1_000).max(1);
    let frames = frames.clamp(*RESERVOIR_FRAMES.start(), *RESERVOIR_FRAMES.end());
    i32::try_from(frames).unwrap_or(i32::MAX)
}

/// The longest keyframe interval rav1e takes (`i32::MAX / 3`).
const MAX_KEYFRAME_INTERVAL: u32 = 715_827_882;

fn speed_preset(preset: QualityPreset) -> u8 {
    match preset {
        QualityPreset::UltraFast => 10,
        QualityPreset::Fast => 9,
        QualityPreset::Balanced => 7,
        QualityPreset::HighQuality => 4,
        QualityPreset::Placebo => 0,
    }
}

fn color_description(config: &VideoEncoderConfig) -> ColorDescription {
    use rav1e::color::{
        ColorPrimaries as P, MatrixCoefficients as M, TransferCharacteristics as T,
    };
    let space = config.color_space;
    ColorDescription {
        color_primaries: match space.primaries {
            ColorPrimaries::Bt709 => P::BT709,
            ColorPrimaries::Bt601Ntsc => P::BT601,
            ColorPrimaries::Bt601Pal => P::BT470BG,
            ColorPrimaries::Bt2020 => P::BT2020,
            ColorPrimaries::DisplayP3 => P::SMPTE432,
        },
        transfer_characteristics: match space.transfer {
            TransferFunction::Bt709 => T::BT709,
            TransferFunction::Srgb => T::SRGB,
            TransferFunction::SmpteSt2084 => T::SMPTE2084,
            TransferFunction::HlgBt2100 => T::HLG,
            TransferFunction::Linear => T::Linear,
        },
        matrix_coefficients: match space.matrix {
            MatrixCoefficients::Bt709 => M::BT709,
            MatrixCoefficients::Bt601 => M::BT601,
            MatrixCoefficients::Bt2020Ncl => M::BT2020NCL,
            MatrixCoefficients::Identity => M::Identity,
        },
    }
}

/// Check everything the rav1e backend cannot honour, naming each refused
/// setting (ADR-0097).
fn validate(config: &VideoEncoderConfig) -> Result<(), EncoderError> {
    check_video_settings(&Rav1eBackend::descriptor(), &Rav1eBackend::limits(), config)
}

fn rav1e_config(config: &VideoEncoderConfig) -> EncoderConfig {
    let interval = u64::from(config.gop.keyframe_interval_frames.max(1));
    let mut speed = SpeedSettings::from_preset(speed_preset(config.preset));
    if !config.gop.scene_cut_detection {
        speed.scene_detection_mode = SceneDetectionSpeed::None;
    }
    // rav1e holds `rdo_lookahead_frames` + a few frames before it emits a
    // packet (13 at the fastest preset); one frame is its minimum.
    match config.latency {
        LatencyMode::ZeroLatency => speed.rdo_lookahead_frames = 1,
        LatencyMode::LowLatency => {
            speed.rdo_lookahead_frames = speed.rdo_lookahead_frames.min(LOW_LATENCY_LOOKAHEAD);
        }
        LatencyMode::Balanced | LatencyMode::HighQuality => {}
    }
    let mut encoder = EncoderConfig {
        width: config.width as usize,
        height: config.height as usize,
        time_base: Rational::new(
            u64::from(config.frame_rate.den),
            u64::from(config.frame_rate.num),
        ),
        bit_depth: 8,
        chroma_sampling: ChromaSampling::Cs420,
        pixel_range: match config.color_space.range {
            ColorRange::Limited => PixelRange::Limited,
            ColorRange::Full => PixelRange::Full,
        },
        color_description: Some(color_description(config)),
        // No frame reordering: packets come out in presentation order, so
        // decode and presentation timestamps are equal.
        low_latency: true,
        max_key_frame_interval: interval,
        min_key_frame_interval: if config.gop.scene_cut_detection {
            interval.min(12)
        } else {
            interval
        },
        speed_settings: speed,
        ..EncoderConfig::default()
    };
    match config.rate_control {
        // rav1e's one-pass rate control follows the average over its
        // reservoir (1.5 GOPs, 12 to 240 frames); it holds no peak, which
        // `Rav1eBackend::limits` states.
        RateControlMode::VariableBitrate { average_kbps, .. } => {
            encoder.bitrate = i32::try_from(u64::from(average_kbps) * 1_000).unwrap_or(i32::MAX);
            encoder.quantizer = UNCAPPED_QUANTIZER;
            encoder.min_quantizer = FINEST_QUANTIZER;
        }
        // rav1e has one quality mode, a flat base quantizer with fixed
        // offsets per frame type; constant quality and constant QP both
        // map to it, so the same value gives the same stream.
        RateControlMode::ConstantQuality { quality: value }
        | RateControlMode::ConstantQuantization { qp: value } => {
            encoder.quantizer = to_rav1e_quantizer(value);
        }
        // rav1e's bitrate mode with its reservoir as long as the buffer:
        // the rate is held over every window of that length, as a VBV of
        // that size would, but with no filler, so a picture that costs
        // less than its share spends less (ADR-0245).
        RateControlMode::ConstantBitrate {
            bitrate_kbps,
            buffer_ms,
        } => {
            encoder.bitrate = i32::try_from(u64::from(bitrate_kbps) * 1_000).unwrap_or(i32::MAX);
            encoder.quantizer = UNCAPPED_QUANTIZER;
            encoder.min_quantizer = FINEST_QUANTIZER;
            encoder.reservoir_frame_delay = Some(reservoir_frames(buffer_ms, config.frame_rate));
        }
    }
    encoder
}

/// The smallest part of a picture worth a tile of its own, in pixels:
/// under 160 x 160, a tile's own headers and lost predictions cost more than
/// its thread saves.
const TILE_PIXELS: u32 = 160 * 160;

/// How many tiles `threads` encode a picture in: rav1e shares a frame
/// between threads by tile.
fn tiles(threads: NonZeroU8, width: u32, height: u32) -> usize {
    let most = (width.saturating_mul(height) / TILE_PIXELS).max(1);
    u32::from(threads.get()).min(most) as usize
}

/// An AV1 encoding session.
pub struct Rav1eVideoEncoder {
    config: VideoEncoderConfig,
    context: Context<u8>,
    sequence_header: Bytes,
    keyframe_requested: bool,
}

impl std::fmt::Debug for Rav1eVideoEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rav1eVideoEncoder")
            .field("width", &self.config.width)
            .field("height", &self.config.height)
            .field("frame_rate", &self.config.frame_rate)
            .finish_non_exhaustive()
    }
}

impl Rav1eVideoEncoder {
    /// Open a session for `config`, or explain why rav1e cannot honour it.
    pub fn new(config: VideoEncoderConfig) -> Result<Self, EncoderError> {
        Self::with_threads(config, None)
    }

    /// As [`new`](Self::new), on a pool of `threads` of its own, the
    /// picture cut into as many tiles as they can encode at once
    /// (ADR-0345); as `new` with `None`.
    ///
    /// # Errors
    ///
    /// Why rav1e cannot honour `config`.
    pub fn with_threads(
        config: VideoEncoderConfig,
        threads: Option<NonZeroU8>,
    ) -> Result<Self, EncoderError> {
        validate(&config)?;
        let mut encoder = rav1e_config(&config);
        let threads = if let Some(threads) = threads {
            encoder.tiles = tiles(threads, config.width, config.height);
            usize::from(threads.get())
        } else {
            // One thread keeps per-frame latency minimal; 0 lets rav1e pick.
            usize::from(config.latency == LatencyMode::ZeroLatency)
        };
        let context = Config::new()
            .with_encoder_config(encoder)
            .with_threads(threads)
            .new_context::<u8>()
            .map_err(|error| EncoderError::UnsupportedConfig(error.to_string()))?;
        let sequence_header = Bytes::from(context.container_sequence_header());
        Ok(Self {
            config,
            context,
            sequence_header,
            keyframe_requested: false,
        })
    }

    /// Copy a CPU frame into a rav1e frame. Planes are expected one after
    /// the other: Y with `stride`, then for I420 U and V with `stride / 2`,
    /// or for NV12 one interleaved UV plane with `stride`.
    fn to_rav1e_frame(&self, frame: &VideoFrame) -> Result<Frame<u8>, EncoderError> {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            return Err(EncoderError::InvalidFrame("rav1e needs CPU frames".into()));
        };
        if (*width, *height) != (self.config.width, self.config.height) {
            return Err(EncoderError::InvalidFrame(format!(
                "frame {width}x{height} does not match session {}x{}",
                self.config.width, self.config.height
            )));
        }
        if *format != self.config.input_pixel_format {
            return Err(EncoderError::InvalidFrame(format!(
                "frame pixel format {format:?} does not match session {:?}",
                self.config.input_pixel_format
            )));
        }
        let (stride, height) = (*stride as usize, *height as usize);
        let luma_len = stride * height;
        let chroma_rows = height / 2;
        let expected = match format {
            PixelFormat::I420 => luma_len + 2 * (stride / 2) * chroma_rows,
            _ => luma_len + stride * chroma_rows,
        };
        if stride < *width as usize || data.len() < expected {
            return Err(EncoderError::InvalidFrame(format!(
                "{format:?} frame needs {expected} bytes with stride {stride}, got {}",
                data.len()
            )));
        }

        let mut target = self.context.new_frame();
        target.planes[0].copy_from_raw_u8(&data[..luma_len], stride, 1);
        let chroma = &data[luma_len..expected];
        if *format == PixelFormat::I420 {
            let (u, v) = chroma.split_at((stride / 2) * chroma_rows);
            target.planes[1].copy_from_raw_u8(u, stride / 2, 1);
            target.planes[2].copy_from_raw_u8(v, stride / 2, 1);
        } else {
            let chroma_width = *width as usize / 2;
            let mut u = Vec::with_capacity(chroma_width * chroma_rows);
            let mut v = Vec::with_capacity(chroma_width * chroma_rows);
            for row in chroma.chunks_exact(stride) {
                for pair in row[..chroma_width * 2].as_chunks::<2>().0 {
                    u.push(pair[0]);
                    v.push(pair[1]);
                }
            }
            target.planes[1].copy_from_raw_u8(&u, chroma_width, 1);
            target.planes[2].copy_from_raw_u8(&v, chroma_width, 1);
        }
        Ok(target)
    }

    /// Move every finished packet into `out`; stop at `stop_at`.
    fn collect(
        &mut self,
        out: &mut Vec<EncodedPacket>,
        stop_at: EncoderStatus,
    ) -> Result<(), EncoderError> {
        loop {
            match self.context.receive_packet() {
                Ok(packet) => {
                    let pts = packet
                        .opaque
                        .and_then(|opaque| opaque.downcast::<Timestamp>().ok())
                        .map_or_else(
                            || {
                                self.config
                                    .frame_rate
                                    .pts(i64::try_from(packet.input_frameno).unwrap_or(i64::MAX))
                            },
                            |boxed| *boxed,
                        );
                    out.push(EncodedPacket {
                        video_codec: Some(VideoCodec::Av1),
                        framing: PacketFraming::Obu,
                        data: Bytes::from(packet.data),
                        pts,
                        dts: pts,
                        is_keyframe: packet.frame_type == FrameType::KEY,
                    });
                }
                Err(EncoderStatus::Encoded) => {}
                Err(status) if status == stop_at => return Ok(()),
                Err(EncoderStatus::NeedMoreData | EncoderStatus::LimitReached) => return Ok(()),
                Err(status) => {
                    return Err(EncoderError::BackendError {
                        backend: BackendId::new(RAV1E_BACKEND_ID),
                        message: format!("{status:?}"),
                    })
                }
            }
        }
    }
}

impl VideoEncoder for Rav1eVideoEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let target = self.to_rav1e_frame(frame)?;
        let params = FrameParameters {
            frame_type_override: if self.keyframe_requested {
                FrameTypeOverride::Key
            } else {
                FrameTypeOverride::No
            },
            opaque: Some(Opaque::new(frame.pts())),
            ..FrameParameters::default()
        };
        match self.context.send_frame((target, params)) {
            Ok(()) => {
                self.keyframe_requested = false;
                Ok(())
            }
            Err(EncoderStatus::EnoughData) => Err(EncoderError::EncoderBusy),
            Err(status) => Err(EncoderError::BackendError {
                backend: BackendId::new(RAV1E_BACKEND_ID),
                message: format!("{status:?}"),
            }),
        }
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.collect(out, EncoderStatus::NeedMoreData)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.context.flush();
        self.collect(out, EncoderStatus::LimitReached)
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    /// The fixed 4-byte `av1C` header. rav1e leaves `configOBUs` empty, so
    /// a muxer appends the sequence header OBU taken from the first
    /// keyframe.
    fn codec_config(&self) -> Option<Bytes> {
        Some(self.sequence_header.clone())
    }
}

/// [`Rav1eBackend`] whose sessions run on the threads the user chose
/// (ADR-0345).
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadedRav1e {
    /// The threads of each session; `None` for as many as rav1e chooses.
    pub threads: Option<NonZeroU8>,
}

#[async_trait::async_trait]
impl EncodingPort for ThreadedRav1e {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Rav1eBackend.describe_backends().await
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        known(backend)?;
        Ok(Box::new(Rav1eVideoEncoder::with_threads(
            config,
            self.threads,
        )?))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Rav1eBackend.open_audio_encoder(backend, config).await
    }
}

/// Whether `backend` is this one.
fn known(backend: &BackendId) -> Result<(), EncoderError> {
    if backend.as_str() == RAV1E_BACKEND_ID {
        return Ok(());
    }
    Err(EncoderError::UnsupportedConfig(format!(
        "unknown backend {backend}"
    )))
}

/// [`EncodingPort`] exposing the rav1e software AV1 backend.
#[derive(Debug, Default)]
pub struct Rav1eBackend;

impl Rav1eBackend {
    /// Capability matrix of the backend.
    #[must_use]
    pub fn descriptor() -> BackendDescriptor {
        BackendDescriptor {
            id: BackendId::new(RAV1E_BACKEND_ID),
            display_name: "AV1 (software, rav1e)".into(),
            kind: BackendKind::Software,
            supported_video_codecs: vec![VideoCodec::Av1],
            supported_audio_codecs: vec![],
            supported_pixel_formats: vec![PixelFormat::I420, PixelFormat::Nv12],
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
            supports_b_frames: false,
            supports_hdr: false,
        }
    }

    /// What the Output page offers on this backend (ADR-0245): its
    /// descriptor and limits, no B-frames, and each preset's rav1e speed.
    #[must_use]
    pub fn controls() -> EncoderControls {
        EncoderControls {
            descriptor: Self::descriptor(),
            limits: Self::limits(),
            max_b_frames: 0,
            presets: PRESETS.map(|preset| (preset, format!("speed {}", speed_preset(preset)))),
        }
    }

    /// Bounds of the backend beyond [`Self::descriptor`]: rav1e encodes
    /// pictures of 16x16 and up, keyframe intervals up to `i32::MAX / 3`
    /// and bitrates that fit an `i32` in bit/s, and it holds the average
    /// of a variable bitrate but not its peak.
    #[must_use]
    pub const fn limits() -> EncoderLimits {
        EncoderLimits {
            min_width: 16,
            min_height: 16,
            max_keyframe_interval: MAX_KEYFRAME_INTERVAL,
            max_bitrate_kbps: i32::MAX as u32 / 1_000,
            holds_peak_bitrate: false,
        }
    }
}

#[async_trait::async_trait]
impl EncodingPort for Rav1eBackend {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(vec![Self::descriptor()])
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        known(backend)?;
        // `new` names every setting rav1e refuses.
        Ok(Box::new(Rav1eVideoEncoder::new(config)?))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig(
            "rav1e encodes video only".into(),
        ))
    }
}

#[cfg(test)]
mod rate_tests;
#[cfg(test)]
mod thread_tests;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::encoding::GopConfig;
    use openrecord_media_core::{ColorSpace, FrameRate};

    use super::*;

    const WIDTH: u32 = 128;
    const HEIGHT: u32 = 72;

    fn config(format: PixelFormat, keyframe_interval: u32) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: format,
            width: WIDTH,
            height: HEIGHT,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 30 },
            gop: GopConfig {
                keyframe_interval_frames: keyframe_interval,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        }
    }

    /// A moving gradient, so consecutive frames differ.
    fn frame(format: PixelFormat, index: i64) -> VideoFrame {
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        let shift = usize::try_from(index).unwrap_or(0) * 3;
        let mut data = Vec::with_capacity(w * h * 3 / 2);
        for y in 0..h {
            for x in 0..w {
                data.push(u8::try_from((x + y + shift) % 220 + 16).unwrap_or(16));
            }
        }
        data.resize(w * h * 3 / 2, 128);
        VideoFrame::Cpu {
            format,
            width: WIDTH,
            height: HEIGHT,
            stride: WIDTH,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: FrameRate::FPS_30.pts(index),
        }
    }

    fn encode(
        encoder: &mut Rav1eVideoEncoder,
        format: PixelFormat,
        frames: std::ops::Range<i64>,
        force_keyframe_at: Option<i64>,
    ) -> Vec<EncodedPacket> {
        let mut packets = Vec::new();
        for index in frames {
            if Some(index) == force_keyframe_at {
                encoder.request_keyframe();
            }
            let input = frame(format, index);
            loop {
                match encoder.feed(&input) {
                    Ok(()) => break,
                    Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                    Err(error) => panic!("feed failed: {error}"),
                }
            }
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        packets
    }

    #[test]
    fn encodes_every_frame_in_order_with_the_gop_keyframes() {
        let mut encoder = Rav1eVideoEncoder::new(config(PixelFormat::I420, 12)).unwrap();
        let packets = encode(&mut encoder, PixelFormat::I420, 0..24, None);
        assert_eq!(packets.len(), 24);
        for (index, packet) in (0_i64..).zip(&packets) {
            assert_eq!(packet.pts, FrameRate::FPS_30.pts(index));
            assert_eq!(packet.dts, packet.pts);
            assert_eq!(packet.video_codec, Some(VideoCodec::Av1));
            assert!(!packet.data.is_empty());
            assert_eq!(packet.is_keyframe, index % 12 == 0, "frame {index}");
        }
    }

    /// How many frames rav1e holds before the packet of a frame comes out,
    /// feeding one frame at a time and draining after each. This bounds
    /// what a crash can lose beyond the open fragment (ADR-0012).
    fn delays(latency: LatencyMode) -> Vec<i64> {
        let mut encoder = Rav1eVideoEncoder::new(VideoEncoderConfig {
            latency,
            ..config(PixelFormat::I420, 60)
        })
        .unwrap();
        let mut packets = Vec::new();
        let mut delays = Vec::new();
        for index in 0..30 {
            encoder.feed(&frame(PixelFormat::I420, index)).unwrap();
            let before = packets.len();
            encoder.drain(&mut packets).unwrap();
            for packet in &packets[before..] {
                let packet_index = packet.pts.ticks / i64::from(FrameRate::FPS_30.den);
                delays.push(index - packet_index);
            }
        }
        delays
    }

    #[test]
    fn reports_the_encoder_delay_in_frames() {
        let low = delays(LatencyMode::LowLatency);
        let zero = delays(LatencyMode::ZeroLatency);
        println!("delay in frames, low latency: {low:?}; zero latency: {zero:?}");
        assert!(low.iter().all(|&delay| delay == 13), "{low:?}");
        let worst = zero.iter().copied().max().expect("no packet before flush");
        assert!(worst <= 4, "zero latency delay {worst}: {zero:?}");
    }

    #[test]
    fn a_requested_keyframe_is_honoured() {
        let mut encoder = Rav1eVideoEncoder::new(config(PixelFormat::I420, 120)).unwrap();
        let packets = encode(&mut encoder, PixelFormat::I420, 0..10, Some(5));
        let keyframes: Vec<i64> = packets
            .iter()
            .filter(|packet| packet.is_keyframe)
            .map(|packet| packet.pts.ticks)
            .collect();
        assert_eq!(keyframes, vec![0, 5]);
    }

    #[test]
    fn nv12_input_is_accepted() {
        let mut encoder = Rav1eVideoEncoder::new(config(PixelFormat::Nv12, 30)).unwrap();
        let packets = encode(&mut encoder, PixelFormat::Nv12, 0..4, None);
        assert_eq!(packets.len(), 4);
        assert!(packets[0].is_keyframe);
    }

    #[test]
    fn exposes_an_av1c_record_for_containers() {
        let encoder = Rav1eVideoEncoder::new(config(PixelFormat::I420, 30)).unwrap();
        let record = encoder.codec_config().unwrap();
        // The fixed 4-byte av1C header: marker bit and version 1, then
        // profile 0 (Main) and the level. rav1e leaves configOBUs empty;
        // the muxer appends the sequence header OBU from the first
        // keyframe.
        assert_eq!(record.len(), 4);
        assert_eq!(record[0], 0x81);
        assert_eq!(record[1] >> 5, 0, "Main profile");
    }

    /// The record made for NVENC's streams (ADR-0360), read out of a real
    /// sequence header: rav1e's own record says the same.
    #[test]
    fn the_record_read_from_a_sequence_header_is_the_encoders_own() {
        let mut encoder = Rav1eVideoEncoder::new(config(PixelFormat::I420, 30)).unwrap();
        let record = encoder.codec_config().unwrap();
        let packets = encode(&mut encoder, PixelFormat::I420, 0..2, None);
        let read =
            openrecord_media_core::bitstream::av1_decoder_configuration(&packets[0].data).unwrap();
        assert_eq!(read, record);
    }

    #[test]
    fn unsupported_configs_are_rejected_with_a_reason() {
        let mut b_frames = config(PixelFormat::I420, 30);
        b_frames.gop.max_b_frames = 2;
        let mut odd = config(PixelFormat::I420, 30);
        odd.width = 127;
        let mut h264 = config(PixelFormat::I420, 30);
        h264.codec = VideoCodec::H264;
        let mut bgra = config(PixelFormat::I420, 30);
        bgra.input_pixel_format = PixelFormat::Bgra8;
        for bad in [b_frames, odd, h264, bgra] {
            assert!(matches!(
                Rav1eVideoEncoder::new(bad),
                Err(EncoderError::UnsupportedConfig(_))
            ));
        }
    }

    #[test]
    fn frames_that_do_not_match_the_session_are_rejected() {
        let mut encoder = Rav1eVideoEncoder::new(config(PixelFormat::I420, 30)).unwrap();
        assert!(matches!(
            encoder.feed(&frame(PixelFormat::Nv12, 0)),
            Err(EncoderError::InvalidFrame(_))
        ));
    }
}
