//! The NVENC video encoder: `VideoEncoder` over a [`Session`] (ADR-0018).
//!
//! Synchronous mode. `feed` gives the frame to the driver as an input and
//! submits it under the device's guard; `drain` waits for each encoded
//! picture in submission order, outside the guard, and copies its packet
//! into an arena. With B-frames, `nvEncEncodePicture` queues pictures until
//! a reference arrives; their inputs stay taken until then. An input is a
//! mapped texture on Windows and a buffer the frame is copied into on Linux
//! (ADR-0401); only the module `input` knows which.
//!
//! The hot path allocates nothing once warm (ADR-0050): the session reuses
//! its call parameters, the timeline its lists, and packets are slices of
//! reused arenas, so the encoder copies a payload once, out of the locked
//! bitstream, without allocating. That copy turns NVENC's Annex B start
//! codes into 4-byte NAL unit lengths, the form MP4 and FLV store, so the
//! muxer and RTMP take packets as they are (ADR-0051); AV1's OBUs carry
//! their sizes and are copied as they come (ADR-0360). The inputs of
//! pictures read by `drain` are released in the next guard section (`feed`
//! or `flush`), so each frame takes the guard once and `drain` never waits
//! for it.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use bytes::{Bytes, BytesMut};
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, PacketFraming, RateControlMode, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_media_core::{FrameStorage, Timestamp, VideoFrame};

use crate::bitstream;
use crate::config::{self, Caps, Codec, RateControl, Settings, Tuning, Vui};
use crate::device::{self, Attached, Device, Guard};
use crate::error::{map_failure, Failure, Phase};
use crate::guid::Guid;
use crate::library;
use crate::session::{Bitstream, Picture, Session, Submitted};
use crate::sys::{self, Plain};
use crate::timing::Timeline;
use crate::NVENC_BACKEND_ID;

#[cfg(target_os = "linux")]
#[path = "encoder/cuda.rs"]
mod input;
#[cfg(windows)]
#[path = "encoder/direct3d.rs"]
mod input;

use input::{Held, Inputs};

/// Bitstream buffers beyond `1 + B-frames`, so `feed` can run ahead of
/// `drain` by a picture. The driver commits each one whole and writes all
/// of it: 3.05 MiB of memory at 1920×1080 on a GeForce RTX 3090 Ti, in RAM
/// for as long as the encoder is open. The encode loop reads after every
/// picture it submits, so one spare is the most it uses; a second one was
/// memory for nothing.
const EXTRA_BITSTREAMS: usize = 1;

/// Bitstream buffers of an encoder making `b_frames` B-frames: the
/// pictures that can be in flight at once.
fn bitstream_buffers(b_frames: u8) -> usize {
    1 + usize::from(b_frames) + EXTRA_BITSTREAMS
}

/// Memory of the packet arenas an encoder keeps at most.
const MAX_ARENA_BYTES: usize = 64 << 20;

/// Size of each packet arena for pictures of `width` by `height`: tens of
/// packets at the bitrates of ADR-0018 (a 2160p60 frame at 40 Mb/s is about
/// 85 KB, a 1080p60 one at 12 Mb/s about 25 KB). Every byte of an arena is
/// written before it is used again, so a size for the largest pictures costs
/// the others memory for nothing (ADR-0430).
const fn arena_bytes(width: u32, height: u32) -> usize {
    // 1088 lines: some encoders are given whole blocks of 16.
    match width as u64 * height as u64 {
        0..=0x1F_E000 => 1 << 20,
        0x1F_E001..=0x38_4000 => 2 << 20,
        _ => 4 << 20,
    }
}

/// Buffers the packets are written into. A packet is a frozen slice of
/// one (`split().freeze()`), which allocates nothing once the buffer is
/// shared; a buffer whose packets have all been dropped is reused from
/// its start. The next buffer with room is used when the current one is
/// full; a new one is allocated only when every buffer still has packets
/// alive and no room left, or for a packet larger than a buffer. Once they
/// take [`MAX_ARENA_BYTES`] a new buffer replaces one, whose memory is freed
/// with its last packet. The muxer keeps the packets of a whole fragment
/// until it writes it (ADR-0051): two seconds at 40 Mb/s pin three buffers of
/// 4 MiB, at 12 Mb/s four of 1 MiB.
struct Arenas {
    buffers: Vec<BytesMut>,
    current: usize,
    /// Bytes of a buffer.
    size: usize,
}

impl Arenas {
    /// Two buffers of `size` bytes.
    fn new(size: usize) -> Self {
        let mut buffers = Vec::with_capacity(MAX_ARENA_BYTES / size);
        buffers.push(BytesMut::with_capacity(size));
        buffers.push(BytesMut::with_capacity(size));
        Self {
            buffers,
            current: 0,
            size,
        }
    }

    /// A buffer with room for `len` more bytes.
    fn room(&mut self, len: usize) -> &mut BytesMut {
        let count = self.buffers.len();
        let found = (0..count)
            .map(|step| (self.current + step) % count)
            .find(|&index| self.buffers[index].try_reclaim(len));
        self.current = if let Some(index) = found {
            index
        } else {
            let fresh = BytesMut::with_capacity(self.size.max(len));
            if count < MAX_ARENA_BYTES / self.size {
                self.buffers.push(fresh);
                count
            } else {
                let index = (self.current + 1) % count;
                self.buffers[index] = fresh;
                index
            }
        };
        &mut self.buffers[self.current]
    }

    /// The Annex B access unit `payload` as a packet of NAL units behind
    /// 4-byte lengths, converted while it is copied (ADR-0051).
    fn length_prefixed(&mut self, payload: &[u8]) -> Result<Bytes, bitstream::BitstreamError> {
        let arena = self.room(bitstream::length_prefixed_bound(payload.len()));
        bitstream::annex_b_to_length_prefixed(payload, arena)?;
        Ok(arena.split().freeze())
    }

    /// `payload` as a packet, copied as it is.
    fn copied(&mut self, payload: &[u8]) -> Bytes {
        let arena = self.room(payload.len());
        arena.extend_from_slice(payload);
        arena.split().freeze()
    }

    /// The packet of `codec` that `payload` holds.
    fn packet(&mut self, codec: Codec, payload: &[u8]) -> Result<Bytes, bitstream::BitstreamError> {
        match codec {
            Codec::H264 | Codec::Hevc => self.length_prefixed(payload),
            Codec::Av1 => Ok(self.copied(payload)),
        }
    }
}

/// How the packets of `codec` are framed.
const fn framing(codec: Codec) -> PacketFraming {
    match codec {
        Codec::H264 | Codec::Hevc => PacketFraming::LengthPrefixed4,
        Codec::Av1 => PacketFraming::Obu,
    }
}

/// The GUID of `codec`.
pub(crate) fn codec_guid(codec: Codec) -> Guid {
    match codec {
        Codec::H264 => sys::guid::CODEC_H264,
        Codec::Hevc => sys::guid::CODEC_HEVC,
        Codec::Av1 => sys::guid::CODEC_AV1,
    }
}

/// The profile this backend encodes for `codec`: H.264 High, HEVC Main, AV1
/// Main.
pub(crate) fn profile_guid(codec: Codec) -> Guid {
    match codec {
        Codec::H264 => sys::guid::H264_PROFILE_HIGH,
        Codec::Hevc => sys::guid::HEVC_PROFILE_MAIN,
        Codec::Av1 => sys::guid::AV1_PROFILE_MAIN,
    }
}

/// The `NV_ENC_TUNING_INFO` of `tuning`.
pub(crate) fn tuning_value(tuning: Tuning) -> u32 {
    match tuning {
        Tuning::HighQuality => sys::tuning::HIGH_QUALITY,
        Tuning::LowLatency => sys::tuning::LOW_LATENCY,
        Tuning::UltraLowLatency => sys::tuning::ULTRA_LOW_LATENCY,
    }
}

/// The GUID of preset `number`, P1 to P7.
pub(crate) fn preset_guid(number: u8) -> Guid {
    let index = usize::from(number.clamp(1, 7) - 1);
    sys::guid::PRESETS[index]
}

/// What the driver reports for `codec`.
pub(crate) fn read_caps(session: &mut Session, codec: Guid) -> Result<Caps, Failure> {
    let mut cap = |which| {
        session
            .cap(codec, which)
            .map(|value| u32::try_from(value).unwrap_or(0))
    };
    Ok(Caps {
        min_width: cap(sys::caps::WIDTH_MIN)?,
        min_height: cap(sys::caps::HEIGHT_MIN)?,
        max_width: cap(sys::caps::WIDTH_MAX)?,
        max_height: cap(sys::caps::HEIGHT_MAX)?,
        max_b_frames: cap(sys::caps::NUM_MAX_BFRAMES)?,
        ten_bit: cap(sys::caps::SUPPORT_10BIT_ENCODE)? != 0,
        temporal_aq: cap(sys::caps::SUPPORT_TEMPORAL_AQ)? != 0,
        lookahead: cap(sys::caps::SUPPORT_LOOKAHEAD)? != 0,
    })
}

fn apply_vui(vui: &mut sys::VuiParameters, wanted: Vui) {
    vui.video_signal_type_present_flag = 1;
    vui.video_format = sys::VUI_VIDEO_FORMAT_UNSPECIFIED;
    vui.video_full_range_flag = u32::from(wanted.full_range);
    vui.colour_description_present_flag = 1;
    vui.colour_primaries = u32::from(wanted.primaries);
    vui.transfer_characteristics = u32::from(wanted.transfer);
    vui.colour_matrix = u32::from(wanted.matrix);
}

/// Override the preset's configuration with `settings` (the table of
/// ADR-0018); everything else keeps the preset's value.
pub(crate) fn apply(settings: &Settings, config: &mut sys::EncodeConfig) {
    config.profile_guid = profile_guid(settings.codec);
    config.gop_length = settings.gop_length;
    config.frame_interval_p = i32::from(settings.b_frames) + 1;
    let rc = &mut config.rc_params;
    match settings.rate_control {
        RateControl::Cbr { bitrate, vbv_bits } => {
            rc.rate_control_mode = sys::rc_mode::CBR;
            rc.average_bit_rate = bitrate;
            rc.max_bit_rate = bitrate;
            rc.vbv_buffer_size = vbv_bits;
            rc.vbv_initial_delay = vbv_bits;
        }
        RateControl::Vbr { average, max } => {
            rc.rate_control_mode = sys::rc_mode::VBR;
            rc.average_bit_rate = average;
            rc.max_bit_rate = max;
        }
        RateControl::ConstantQuality { target } => {
            rc.rate_control_mode = sys::rc_mode::VBR;
            rc.average_bit_rate = 0;
            rc.max_bit_rate = 0;
            rc.target_quality = target;
            rc.target_quality_lsb = 0;
        }
        RateControl::ConstantQp { qp } => {
            let qp = u32::from(qp);
            rc.rate_control_mode = sys::rc_mode::CONSTQP;
            rc.const_qp = sys::Qp {
                inter_p: qp,
                inter_b: qp,
                intra: qp,
            };
        }
    }
    // Adaptive quantization replaces the preset's, at the strength the
    // driver picks (no `aqStrength`).
    rc.flags &=
        !(sys::rc_flag::ENABLE_AQ | sys::rc_flag::ENABLE_TEMPORAL_AQ | sys::rc_flag::AQ_STRENGTH);
    if settings.aq.spatial {
        rc.flags |= sys::rc_flag::ENABLE_AQ;
    }
    if settings.aq.temporal {
        rc.flags |= sys::rc_flag::ENABLE_TEMPORAL_AQ;
    }
    // The presets' lookahead (H.264 P6 and P7 with high-quality tuning:
    // 16 and 28 pictures on driver API 13.0) holds more pictures than the
    // encoder has bitstream buffers and copy textures for, and nothing
    // comes out. It stays off until the pipeline can hold them.
    rc.flags &= !sys::rc_flag::ENABLE_LOOKAHEAD;
    rc.lookahead_depth = 0;
    match settings.codec {
        Codec::H264 => {
            // SAFETY: the preset configuration of an H.264 session fills the
            // `h264` member; every member is plain data, so writing through
            // it is sound whichever member the driver filled.
            let h264 = unsafe { &mut config.codec_config.h264 };
            h264.idr_period = settings.gop_length;
            h264.use_bframes_as_ref = sys::BFRAME_REF_MODE_DISABLED;
            apply_vui(&mut h264.vui, settings.vui);
        }
        Codec::Hevc => {
            // SAFETY: as above, for the `hevc` member of an HEVC session.
            let hevc = unsafe { &mut config.codec_config.hevc };
            hevc.idr_period = settings.gop_length;
            hevc.use_bframes_as_ref = sys::BFRAME_REF_MODE_DISABLED;
            apply_vui(&mut hevc.vui, settings.vui);
        }
        Codec::Av1 => {
            // SAFETY: as above, for the `av1` member of an AV1 session.
            let av1 = unsafe { &mut config.codec_config.av1 };
            av1.idr_period = settings.gop_length;
            av1.use_bframes_as_ref = sys::BFRAME_REF_MODE_DISABLED;
            // OBUs with their sizes, the sequence header with every key
            // frame: what the muxers and the streams read.
            av1.flags &= !(sys::av1_flag::OUTPUT_ANNEX_B
                | sys::av1_flag::DISABLE_SEQ_HDR
                | sys::av1_flag::CHROMA_FORMAT);
            av1.flags |= sys::av1_flag::REPEAT_SEQ_HDR | sys::av1_flag::CHROMA_420;
            av1.color_primaries = u32::from(settings.vui.primaries);
            av1.transfer_characteristics = u32::from(settings.vui.transfer);
            av1.matrix_coefficients = u32::from(settings.vui.matrix);
            av1.color_range = u32::from(settings.vui.full_range);
            // The `av1C` record says the same.
            av1.chroma_sample_position = 0;
            // The presets seen leave them at 0, which is no depth.
            let depths = &mut av1.reserved1[sys::AV1_BIT_DEPTHS..][..2];
            if *depths == [0, 0] {
                depths.fill(sys::BIT_DEPTH_8);
            }
        }
    }
}

/// API 13.0's `outputBitDepth` and `inputBitDepth` of the codec
/// configuration of `codec` in `config`.
pub(crate) fn bit_depths(codec: Codec, config: &sys::EncodeConfig) -> [u32; 2] {
    // SAFETY: every member is plain data, so any bytes read are valid.
    let (h264, hevc, av1) = unsafe {
        let codec = &config.codec_config;
        (&codec.h264, &codec.hevc, &codec.av1)
    };
    let (words, at) = match codec {
        Codec::H264 => (&h264.reserved1[..], sys::H264_BIT_DEPTHS),
        Codec::Hevc => (&hevc.reserved1[..], sys::HEVC_BIT_DEPTHS),
        Codec::Av1 => (&av1.reserved1[..], sys::AV1_BIT_DEPTHS),
    };
    [words[at], words[at + 1]]
}

/// `(idrPeriod, VUI videoFormat)` of the codec configuration of `codec`
/// in `config`; the video format is unspecified in AV1, which has none.
pub(crate) fn codec_fields(codec: Codec, config: &sys::EncodeConfig) -> (u32, u32) {
    match codec {
        Codec::H264 => {
            // SAFETY: the driver fills the member of the codec it was asked
            // for; every member is plain data, so any bytes read are valid.
            let h264 = unsafe { config.codec_config.h264 };
            (h264.idr_period, h264.vui.video_format)
        }
        Codec::Hevc => {
            // SAFETY: as above.
            let hevc = unsafe { config.codec_config.hevc };
            (hevc.idr_period, hevc.vui.video_format)
        }
        Codec::Av1 => {
            // SAFETY: as above.
            let av1 = unsafe { config.codec_config.av1 };
            (av1.idr_period, sys::VUI_VIDEO_FORMAT_UNSPECIFIED)
        }
    }
}

/// The initialization parameters for `settings` (the configuration
/// pointer is set by the session).
pub(crate) fn initialize_params(settings: &Settings) -> sys::InitializeParams {
    let mut params = sys::InitializeParams::zeroed();
    params.version = sys::version::INITIALIZE_PARAMS;
    params.encode_guid = codec_guid(settings.codec);
    params.preset_guid = preset_guid(settings.preset);
    params.encode_width = settings.width;
    params.encode_height = settings.height;
    params.dar_width = settings.width;
    params.dar_height = settings.height;
    params.frame_rate_num = settings.frame_rate.num;
    params.frame_rate_den = settings.frame_rate.den;
    params.enable_encode_async = 0;
    params.enable_ptd = 1;
    params.max_encode_width = settings.width;
    params.max_encode_height = settings.height;
    params.tuning_info = tuning_value(settings.tuning);
    params
}

/// A submitted picture whose packet has not been read.
struct Pending {
    output: Bitstream,
    input: Held,
}

/// An NVENC H.264, HEVC or AV1 encoder of NV12 pictures: textures of one
/// Direct3D 11 device on Windows, frames in CPU memory on Linux.
pub struct NvencEncoder {
    session: Session,
    config: VideoEncoderConfig,
    settings: Settings,
    /// What the driver reports for the codec, to check a rate switch.
    caps: Caps,
    codec_config: Bytes,
    timeline: Timeline,
    free: Vec<Bitstream>,
    pending: VecDeque<Pending>,
    /// Leading entries of `pending` whose packets are ready.
    ready: usize,
    /// Pictures whose packets were read and whose inputs are still taken,
    /// until the next guard section.
    done: Vec<Pending>,
    inputs: Inputs,
    arenas: Arenas,
    keyframe_requested: bool,
    frame_idx: u32,
}

impl fmt::Debug for NvencEncoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NvencEncoder")
            .field("codec", &self.settings.codec)
            .field("size", &(self.settings.width, self.settings.height))
            .field("session", &self.session)
            .field("pending", &self.pending.len())
            .field("ready", &self.ready)
            .field("inputs", &self.inputs)
            .finish_non_exhaustive()
    }
}

impl Drop for NvencEncoder {
    /// The session closes with it: with the line of its opening, the log
    /// tells how many run.
    fn drop(&mut self) {
        tracing::info!(
            codec = ?self.settings.codec,
            width = self.settings.width,
            height = self.settings.height,
            "NVENC encoder closed"
        );
    }
}

impl NvencEncoder {
    /// Open an encoder for `config` on `device`.
    ///
    /// `guard_fill` is the byte written after each structure handed to the
    /// driver (0 in production; a pattern in tests, see
    /// [`NvencBackend::with_guard_fill`](crate::NvencBackend::with_guard_fill)).
    pub fn open(
        device: &Arc<Device>,
        config: VideoEncoderConfig,
        guard_fill: u8,
    ) -> Result<Self, EncoderError> {
        Self::open_adjusted(device, config, guard_fill, |_| {})
    }

    /// [`open`](Self::open), with `adjust` applied to the settings
    /// `config` maps to: for tests that compare one NVENC tool on and off
    /// on the same pictures.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    #[doc(hidden)]
    pub fn open_adjusted(
        device: &Arc<Device>,
        config: VideoEncoderConfig,
        guard_fill: u8,
        adjust: impl FnOnce(&mut Settings),
    ) -> Result<Self, EncoderError> {
        let mut settings = config::settings(&config)?;
        adjust(&mut settings);
        let library = library::library()?;
        let attached = Attached::new(device)?;
        let _entered = attached.enter();
        let open_error = |failure: Failure| map_failure(&failure, Phase::Open, attached.is_lost());
        let mut session =
            Session::open(library, attached.clone(), guard_fill).map_err(open_error)?;
        let codec = codec_guid(settings.codec);
        if !session.codecs().map_err(open_error)?.contains(&codec) {
            return Err(EncoderError::UnsupportedConfig(format!(
                "this GPU ({}) does not encode {:?}",
                device::description(device),
                settings.codec
            )));
        }
        let caps = read_caps(&mut session, codec).map_err(open_error)?;
        config::check_caps(&settings, &caps)?;
        let settings = config::fit_caps(settings, &caps);
        let mut encode_config = session
            .preset_config(
                codec,
                preset_guid(settings.preset),
                tuning_value(settings.tuning),
            )
            .map_err(open_error)?;
        apply(&settings, &mut encode_config);
        session
            .initialize(&initialize_params(&settings), &encode_config)
            .map_err(open_error)?;
        let parameter_sets = session.sequence_params().map_err(open_error)?;
        let record = match settings.codec {
            Codec::H264 => bitstream::avc_decoder_configuration(&parameter_sets),
            Codec::Hevc => bitstream::hevc_decoder_configuration(&parameter_sets),
            Codec::Av1 => bitstream::av1_decoder_configuration(&parameter_sets),
        }
        .map_err(|error| {
            EncoderError::InitializationFailed(format!(
                "the parameter sets NVENC returned cannot be stored: {error}"
            ))
        })?;
        let buffers = bitstream_buffers(settings.b_frames);
        let arenas = Arenas::new(arena_bytes(settings.width, settings.height));
        let free = (0..buffers)
            .map(|_| session.create_bitstream())
            .collect::<Result<Vec<_>, _>>()
            .map_err(open_error)?;
        let inputs = Inputs::open(&mut session, &settings, buffers)?;
        tracing::info!(
            codec = ?settings.codec,
            width = settings.width,
            height = settings.height,
            preset = settings.preset,
            tuning = ?settings.tuning,
            b_frames = settings.b_frames,
            "NVENC encoder opened"
        );
        Ok(Self {
            session,
            timeline: Timeline::new(settings.frame_rate, settings.b_frames),
            config,
            settings,
            caps,
            codec_config: Bytes::from(record),
            free,
            pending: VecDeque::with_capacity(buffers),
            ready: 0,
            done: Vec::with_capacity(buffers),
            inputs,
            arenas,
            keyframe_requested: false,
            frame_idx: 0,
        })
    }

    fn encode_error(&self, failure: &Failure) -> EncoderError {
        map_failure(failure, Phase::Encode, self.session.attached().is_lost())
    }

    /// Submit `input`, whose rows are `pitch` bytes apart, as the picture
    /// shown at `pts`, its packet written to `output`. A refused one is
    /// released by the caller.
    fn encode(
        &mut self,
        guard: &Guard<'_>,
        input: Held,
        pitch: u32,
        pts: Timestamp,
        output: Bitstream,
    ) -> Result<(), EncoderError> {
        let timestamp = self.timeline.submit(pts);
        let flags = if self.keyframe_requested {
            sys::pic_flag::FORCEIDR | sys::pic_flag::OUTPUT_SPSPPS
        } else {
            0
        };
        let picture = Picture {
            input: input.input(),
            pitch,
            output,
            width: self.settings.width,
            height: self.settings.height,
            flags,
            frame_idx: self.frame_idx,
            timestamp,
        };
        match self.session.encode(guard, picture) {
            Ok(submitted) => {
                self.frame_idx = self.frame_idx.wrapping_add(1);
                self.keyframe_requested = false;
                self.pending.push_back(Pending { output, input });
                if submitted == Submitted::Ready {
                    self.ready = self.pending.len();
                }
                Ok(())
            }
            Err(failure) => {
                self.timeline.cancel(timestamp);
                Err(self.encode_error(&failure))
            }
        }
    }

    /// The packet of the oldest ready picture. Its input is released in the
    /// next guard section.
    fn read_next(&mut self) -> Result<Option<EncodedPacket>, EncoderError> {
        if self.ready == 0 {
            return Ok(None);
        }
        let Some(entry) = self.pending.pop_front() else {
            self.ready = 0;
            return Ok(None);
        };
        self.ready -= 1;
        let (arenas, codec) = (&mut self.arenas, self.settings.codec);
        let read = self
            .session
            .read(entry.output, |payload| arenas.packet(codec, payload));
        self.free.push(entry.output);
        self.done.push(entry);
        let (data, readout) = read.map_err(|failure| self.encode_error(&failure))?;
        let backend_error = |message: String| EncoderError::BackendError {
            backend: BackendId::new(NVENC_BACKEND_ID),
            message,
        };
        let data = data.map_err(|error| backend_error(format!("bitstream: {error}")))?;
        let (pts, dts) = self
            .timeline
            .packet(readout.timestamp)
            .map_err(|error| backend_error(error.to_string()))?;
        Ok(Some(EncodedPacket {
            video_codec: Some(codec.video_codec()),
            framing: framing(codec),
            data,
            pts,
            dts,
            is_keyframe: readout.picture_type == sys::pic_type::IDR,
        }))
    }
}

impl VideoEncoder for NvencEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let expected = (self.settings.width, self.settings.height);
        let attached = self.session.attached().clone();
        let picture = input::check(frame, expected, attached.device())?;
        let pts = frame.pts();
        self.timeline
            .check(pts)
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        let Some(output) = self.free.pop() else {
            return Err(EncoderError::EncoderBusy);
        };
        let guard = attached.lock();
        let submitted = self
            .release_done(&guard)
            .and_then(|()| self.submit(&guard, &picture, pts, output));
        drop(guard);
        self.done.clear();
        if submitted.is_err() {
            self.free.push(output);
        }
        submitted
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        while let Some(packet) = self.read_next()? {
            out.push(packet);
        }
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let attached = self.session.attached().clone();
        let guard = attached.lock();
        let ended = self.release_done(&guard).and_then(|()| {
            self.session
                .end_of_stream(&guard)
                .map_err(|failure| self.encode_error(&failure))
        });
        drop(guard);
        self.done.clear();
        ended?;
        self.ready = self.pending.len();
        let drained = self.drain(out);
        let guard = attached.lock();
        let released = self.release_done(&guard);
        drop(guard);
        self.done.clear();
        drained.and(released)
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    /// Reconfigure the session for `mode` (ADR-0090): the settings `mode`
    /// maps to, applied to the preset's configuration (asked of the driver
    /// again) as when the session was opened, so only the rate control and the adaptive quantization
    /// that follows it change. The rate control is reset, and the driver
    /// then starts the next picture as an IDR whether `keyframe` asked for
    /// one or not (measured); `keyframe` also sets the picture's own flag.
    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        let mut wanted = self.config.clone();
        wanted.rate_control = mode;
        let settings = config::settings(&wanted)?;
        config::check_caps(&settings, &self.caps)?;
        let settings = config::fit_caps(settings, &self.caps);
        let attached = self.session.attached().clone();
        let _entered = attached.enter();
        let failed = |failure: Failure| map_failure(&failure, Phase::Open, attached.is_lost());
        let mut encode_config = self
            .session
            .preset_config(
                codec_guid(settings.codec),
                preset_guid(settings.preset),
                tuning_value(settings.tuning),
            )
            .map_err(failed)?;
        apply(&settings, &mut encode_config);
        self.session
            .reconfigure(&initialize_params(&settings), &encode_config)
            .map_err(failed)?;
        tracing::info!(rate = ?settings.rate_control, "NVENC rate switched");
        self.settings = settings;
        self.config = wanted;
        self.keyframe_requested |= keyframe;
        Ok(())
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(self.codec_config.clone())
    }

    fn input_storage(&self) -> FrameStorage {
        input::STORAGE
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::FrameRate;

    use super::*;
    use crate::config::Aq;

    fn settings(codec: Codec, rate_control: RateControl, b_frames: u8) -> Settings {
        Settings {
            codec,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            preset: 4,
            tuning: Tuning::LowLatency,
            rate_control,
            gop_length: 120,
            b_frames,
            aq: Aq {
                spatial: true,
                temporal: false,
            },
            vui: Vui {
                primaries: 1,
                transfer: 1,
                matrix: 1,
                full_range: false,
            },
        }
    }

    #[test]
    fn aq_and_lookahead_replace_the_presets_and_other_bits_stay() {
        let other = sys::rc_flag::STRICT_GOP_TARGET;
        for (aq, expected) in [
            (
                Aq {
                    spatial: false,
                    temporal: false,
                },
                other,
            ),
            (
                Aq {
                    spatial: true,
                    temporal: true,
                },
                other | sys::rc_flag::ENABLE_AQ | sys::rc_flag::ENABLE_TEMPORAL_AQ,
            ),
        ] {
            let mut config = sys::EncodeConfig::zeroed();
            // A preset with lookahead over 16 pictures and AQ at strength 8.
            config.rc_params.flags =
                other | sys::rc_flag::ENABLE_LOOKAHEAD | sys::rc_flag::ENABLE_AQ | (8 << 12);
            config.rc_params.lookahead_depth = 16;
            let settings = Settings {
                aq,
                ..settings(Codec::Hevc, RateControl::ConstantQuality { target: 23 }, 2)
            };
            apply(&settings, &mut config);
            assert_eq!(config.rc_params.flags, expected, "{aq:?}");
            assert_eq!(config.rc_params.lookahead_depth, 0);
        }
    }

    #[test]
    fn settings_override_the_preset_for_h264() {
        let mut config = sys::EncodeConfig::zeroed();
        config.rc_params.vbv_buffer_size = 7;
        apply(
            &settings(
                Codec::H264,
                RateControl::Cbr {
                    bitrate: 6_000_000,
                    vbv_bits: 6_000_000,
                },
                0,
            ),
            &mut config,
        );
        assert_eq!(config.profile_guid, sys::guid::H264_PROFILE_HIGH);
        assert_eq!(config.gop_length, 120);
        assert_eq!(config.frame_interval_p, 1);
        assert_eq!(config.rc_params.rate_control_mode, sys::rc_mode::CBR);
        assert_eq!(config.rc_params.average_bit_rate, 6_000_000);
        assert_eq!(config.rc_params.max_bit_rate, 6_000_000);
        assert_eq!(config.rc_params.vbv_buffer_size, 6_000_000);
        assert_eq!(config.rc_params.flags, sys::rc_flag::ENABLE_AQ);
        // SAFETY: the H.264 member was just written by `apply`.
        let h264 = unsafe { config.codec_config.h264 };
        assert_eq!(h264.idr_period, 120);
        assert_eq!(h264.vui.colour_description_present_flag, 1);
        assert_eq!(
            (
                h264.vui.colour_primaries,
                h264.vui.transfer_characteristics,
                h264.vui.colour_matrix
            ),
            (1, 1, 1)
        );
        assert_eq!(h264.vui.video_full_range_flag, 0);
    }

    #[test]
    fn settings_override_the_preset_for_hevc_with_b_frames() {
        let mut config = sys::EncodeConfig::zeroed();
        apply(
            &settings(Codec::Hevc, RateControl::ConstantQuality { target: 23 }, 2),
            &mut config,
        );
        assert_eq!(config.profile_guid, sys::guid::HEVC_PROFILE_MAIN);
        assert_eq!(config.frame_interval_p, 3);
        assert_eq!(config.rc_params.rate_control_mode, sys::rc_mode::VBR);
        assert_eq!(config.rc_params.target_quality, 23);
        assert_eq!(config.rc_params.average_bit_rate, 0);
        // SAFETY: the HEVC member was just written by `apply`.
        let hevc = unsafe { config.codec_config.hevc };
        assert_eq!(hevc.idr_period, 120);
        assert_eq!(hevc.use_bframes_as_ref, sys::BFRAME_REF_MODE_DISABLED);
        assert_eq!(hevc.vui.video_signal_type_present_flag, 1);
    }

    #[test]
    fn settings_override_the_preset_for_av1() {
        let mut config = sys::EncodeConfig::zeroed();
        // A preset asking for annex B, no sequence header and 4:4:4.
        let other = 1 << 9;
        // SAFETY: every member is plain data.
        let preset = unsafe { &mut config.codec_config.av1 };
        preset.flags = other
            | sys::av1_flag::OUTPUT_ANNEX_B
            | sys::av1_flag::DISABLE_SEQ_HDR
            | sys::av1_flag::CHROMA_FORMAT;
        preset.level = 24;
        apply(
            &settings(Codec::Av1, RateControl::ConstantQuality { target: 28 }, 0),
            &mut config,
        );
        assert_eq!(config.profile_guid, sys::guid::AV1_PROFILE_MAIN);
        assert_eq!(config.frame_interval_p, 1);
        assert_eq!(config.rc_params.target_quality, 28);
        // SAFETY: the AV1 member was just written by `apply`.
        let av1 = unsafe { config.codec_config.av1 };
        assert_eq!(
            av1.flags,
            other | sys::av1_flag::REPEAT_SEQ_HDR | sys::av1_flag::CHROMA_420
        );
        assert_eq!((av1.level, av1.idr_period), (24, 120));
        // The preset here says no depth.
        assert_eq!(bit_depths(Codec::Av1, &config), [8, 8]);
        assert_eq!(av1.reserved1[2..], [0; 233]);
        assert_eq!(
            (
                av1.color_primaries,
                av1.transfer_characteristics,
                av1.matrix_coefficients,
                av1.color_range
            ),
            (1, 1, 1, 0)
        );
    }

    #[test]
    fn av1_packets_are_the_drivers_bytes_and_nal_units_get_lengths() {
        let mut arenas = Arenas::new(arena_bytes(1920, 1080));
        // Bytes that hold a start code are no NAL units in AV1.
        let payload = [0x12, 0, 0x32, 4, 0, 0, 0, 1];
        let packet = arenas.packet(Codec::Av1, &payload).unwrap();
        assert_eq!(&packet[..], payload);
        assert_eq!(framing(Codec::Av1), PacketFraming::Obu);
        let packet = arenas.packet(Codec::Hevc, &[0, 0, 0, 1, 0x40]).unwrap();
        assert_eq!(&packet[..], [0, 0, 0, 1, 0x40]);
        assert_eq!(framing(Codec::Hevc), PacketFraming::LengthPrefixed4);
    }

    /// Encode `seconds` of 60 fps at `mbps`, a keyframe ten times a frame
    /// every two seconds, each packet kept until the fragment after its own
    /// is complete. The buffers taken, and the bytes of the packets kept at
    /// most.
    fn arenas_of(size: usize, mbps: usize, seconds: usize) -> (Arenas, usize) {
        let mut arenas = Arenas::new(size);
        let mut kept = VecDeque::new();
        let (mut bytes, mut most) = (0, 0);
        let frame = mbps * 1_000_000 / 8 / 60;
        let payload = vec![0x5A; 10 * frame];
        for index in 0..seconds * 60 {
            if index % 120 == 0 {
                // The muxer writes the fragment that ends here.
                bytes = 0;
                kept.clear();
            }
            let length = if index % 120 == 0 { 10 * frame } else { frame };
            let packet = arenas.packet(Codec::Av1, &payload[..length]).unwrap();
            assert_eq!(packet.len(), length);
            bytes += length;
            most = most.max(bytes);
            kept.push_back(packet);
        }
        (arenas, most)
    }

    #[test]
    fn arenas_take_about_what_a_fragment_holds() {
        let taken = |arenas: &Arenas| arenas.buffers.len() * arenas.size;
        for (sides, mbps, buffers) in [
            ((1920, 1080), 6, 3),
            ((1080, 1920), 12, 5),
            ((2560, 1440), 24, 5),
            ((3840, 2160), 40, 4),
        ] {
            let size = arena_bytes(sides.0, sides.1);
            let (arenas, most) = arenas_of(size, mbps, 6);
            assert!(
                arenas.buffers.len() <= buffers,
                "{sides:?} at {mbps}: {}",
                arenas.buffers.len()
            );
            assert!(taken(&arenas) < most + 3 * size, "{sides:?} at {mbps}");
            // Warm: as many more seconds take nothing new.
            let (longer, _) = arenas_of(size, mbps, 20);
            assert_eq!(longer.buffers.len(), arenas.buffers.len());
        }
    }

    #[test]
    fn arenas_stop_growing_at_their_ceiling_and_take_any_packet() {
        for size in [1 << 20, 2 << 20, 4 << 20] {
            let mut arenas = Arenas::new(size);
            let payload = vec![7; size / 2 + 1];
            // Nobody lets go of a packet: one buffer for each.
            let kept: Vec<Bytes> = (0..2 * MAX_ARENA_BYTES / size)
                .map(|_| arenas.packet(Codec::Av1, &payload).unwrap())
                .collect();
            assert_eq!(arenas.buffers.len() * size, MAX_ARENA_BYTES);
            assert!(kept.iter().all(|packet| packet[..] == payload));
            let large = vec![9; 2 * size + 3];
            assert_eq!(arenas.packet(Codec::Av1, &large).unwrap()[..], large);
        }
    }

    #[test]
    fn constant_qp_sets_every_picture_type() {
        let mut config = sys::EncodeConfig::zeroed();
        apply(
            &settings(Codec::H264, RateControl::ConstantQp { qp: 30 }, 0),
            &mut config,
        );
        let qp = config.rc_params.const_qp;
        assert_eq!((qp.inter_p, qp.inter_b, qp.intra), (30, 30, 30));
        assert_eq!(config.rc_params.rate_control_mode, sys::rc_mode::CONSTQP);
    }

    #[test]
    fn initialization_names_codec_preset_size_rate_and_tuning() {
        let params = initialize_params(&settings(
            Codec::Hevc,
            RateControl::Vbr { average: 1, max: 2 },
            0,
        ));
        assert_eq!(params.encode_guid, sys::guid::CODEC_HEVC);
        assert_eq!(params.preset_guid, sys::guid::PRESETS[3]);
        assert_eq!((params.encode_width, params.encode_height), (1920, 1080));
        assert_eq!((params.frame_rate_num, params.frame_rate_den), (60, 1));
        assert_eq!(params.enable_ptd, 1);
        assert_eq!(params.enable_encode_async, 0);
        assert_eq!(params.tuning_info, sys::tuning::LOW_LATENCY);
        assert!(params.encode_config.is_null());
        assert_eq!(preset_guid(0), sys::guid::PRESETS[0]);
        assert_eq!(preset_guid(9), sys::guid::PRESETS[6]);
    }
}
