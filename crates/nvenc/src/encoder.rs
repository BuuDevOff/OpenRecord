//! The NVENC video encoder: `VideoEncoder` over a [`Session`] (ADR-0018).
//!
//! Synchronous mode. `feed` maps the frame's texture and submits it under
//! the device's context guard; `drain` waits for each encoded picture in
//! submission order, outside the guard, and copies its packet into an
//! arena. With B-frames, `nvEncEncodePicture` queues pictures until a
//! reference arrives; their inputs stay mapped and their textures alive
//! until then.
//!
//! The hot path allocates nothing once warm (ADR-0050): the session reuses
//! its call parameters, the timeline its lists, and packets are slices of
//! reused arenas, so the encoder copies a payload once, out of the locked
//! bitstream, without allocating. That copy turns NVENC's Annex B start
//! codes into 4-byte NAL unit lengths, the form MP4 and FLV store, so the
//! muxer and RTMP take packets as they are (ADR-0051); AV1's OBUs carry
//! their sizes and are copied as they come (ADR-0360). The inputs of
//! pictures read by `drain` are unmapped in the next guard section (`feed`
//! or `flush`), so each frame takes the context guard once and `drain`
//! never waits for it.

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
use openrecord_gpu::d3d11::{
    copy_texture, ContextGuard, D3d11Device, PooledTexture, TexturePool, TexturePoolConfig, BACKEND,
};
use openrecord_gpu::GpuError;
use openrecord_media_core::{FrameStorage, GpuTextureHandle, PixelFormat, VideoFrame};
use windows::core::{Interface, GUID};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

use crate::bitstream;
use crate::config::{self, Caps, Codec, RateControl, Settings, Tuning, Vui};
use crate::error::{map_failure, Failure, Phase};
use crate::library;
use crate::session::{Bitstream, Mapping, Picture, Registration, Session, Submitted};
use crate::sys::{self, Plain};
use crate::timing::Timeline;
use crate::NVENC_BACKEND_ID;

/// Registered textures kept before the oldest idle one is unregistered.
/// The compositor's pool hands out a handful of textures again and again.
const MAX_REGISTRATIONS: usize = 32;

/// Bitstream buffers beyond `1 + B-frames`, so `feed` can run ahead of
/// `drain` by a picture or two.
const EXTRA_BITSTREAMS: usize = 2;

/// Bitstream buffers of an encoder making `b_frames` B-frames: the
/// pictures that can be in flight at once.
fn bitstream_buffers(b_frames: u8) -> usize {
    1 + usize::from(b_frames) + EXTRA_BITSTREAMS
}

/// Encoder-owned NV12 textures for frames whose texture is still mapped,
/// made on demand. On a still screen every picture is the same texture:
/// all those queued but one are copies, and the copies of the pictures
/// just read are released only after the next one is submitted, so there
/// may be as many as pictures in flight.
fn copy_textures(b_frames: u8) -> usize {
    bitstream_buffers(b_frames)
}

/// Size of each packet arena: tens of packets at the bitrates of
/// ADR-0018 (a 2160p60 frame at 40 Mb/s is about 85 KB).
const ARENA_BYTES: usize = 4 << 20;

/// Arenas kept at most (64 MiB). The muxer keeps the packets of a whole
/// fragment until it writes it (ADR-0051): two seconds at 40 Mb/s pin
/// three arenas.
const MAX_ARENAS: usize = 16;

/// Buffers the packets are written into. A packet is a frozen slice of
/// one (`split().freeze()`), which allocates nothing once the buffer is
/// shared; a buffer whose packets have all been dropped is reused from
/// its start. The next buffer with room is used when the current one is
/// full; a new one is allocated only when every buffer still has packets
/// alive and no room left, or for a packet larger than a buffer. Beyond
/// [`MAX_ARENAS`] a new buffer replaces one, whose memory is freed with
/// its last packet.
struct Arenas {
    buffers: Vec<BytesMut>,
    current: usize,
}

impl Arenas {
    fn new() -> Self {
        let mut buffers = Vec::with_capacity(MAX_ARENAS);
        buffers.push(BytesMut::with_capacity(ARENA_BYTES));
        buffers.push(BytesMut::with_capacity(ARENA_BYTES));
        Self {
            buffers,
            current: 0,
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
            let fresh = BytesMut::with_capacity(ARENA_BYTES.max(len));
            if count < MAX_ARENAS {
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
pub(crate) fn codec_guid(codec: Codec) -> GUID {
    match codec {
        Codec::H264 => sys::guid::CODEC_H264,
        Codec::Hevc => sys::guid::CODEC_HEVC,
        Codec::Av1 => sys::guid::CODEC_AV1,
    }
}

/// The profile this backend encodes for `codec`: H.264 High, HEVC Main, AV1
/// Main.
pub(crate) fn profile_guid(codec: Codec) -> GUID {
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
pub(crate) fn preset_guid(number: u8) -> GUID {
    let index = usize::from(number.clamp(1, 7) - 1);
    sys::guid::PRESETS[index]
}

/// What the driver reports for `codec`.
pub(crate) fn read_caps(session: &mut Session, codec: GUID) -> Result<Caps, Failure> {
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
    mapping: Mapping,
    registration: Registration,
    /// The frame's texture (or the encoder's copy), alive while mapped.
    _texture: GpuTextureHandle,
}

/// An NVENC H.264, HEVC or AV1 encoder reading NV12 textures of one
/// Direct3D 11 device.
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
    /// Pictures whose packets were read and whose inputs are still mapped,
    /// until the next guard section; their textures are released after it.
    done: Vec<Pending>,
    /// Registered textures by address. The session holds a reference to
    /// each, so an address is never reused while it is listed.
    registered: Vec<(usize, Registration)>,
    copies: TexturePool,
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
            .field("registered", &self.registered.len())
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
        device: &Arc<D3d11Device>,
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
        device: &Arc<D3d11Device>,
        config: VideoEncoderConfig,
        guard_fill: u8,
        adjust: impl FnOnce(&mut Settings),
    ) -> Result<Self, EncoderError> {
        let mut settings = config::settings(&config)?;
        adjust(&mut settings);
        let library = library::library()?;
        let open_error =
            |failure: Failure| map_failure(&failure, Phase::Open, device.removed_reason().is_err());
        let mut session =
            Session::open(library, Arc::clone(device), guard_fill).map_err(open_error)?;
        let codec = codec_guid(settings.codec);
        if !session.codecs().map_err(open_error)?.contains(&codec) {
            return Err(EncoderError::UnsupportedConfig(format!(
                "this GPU ({}) does not encode {:?}",
                device.adapter().description,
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
        let free = (0..buffers)
            .map(|_| session.create_bitstream())
            .collect::<Result<Vec<_>, _>>()
            .map_err(open_error)?;
        let copies = copy_textures(settings.b_frames);
        let copies = TexturePool::new(
            Arc::clone(device),
            TexturePoolConfig::nv12_render_target(copies, copies),
        )
        .map_err(|error| EncoderError::InitializationFailed(error.to_string()))?;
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
            registered: Vec::with_capacity(MAX_REGISTRATIONS),
            copies,
            arenas: Arenas::new(),
            keyframe_requested: false,
            frame_idx: 0,
        })
    }

    fn device(&self) -> Arc<D3d11Device> {
        Arc::clone(self.session.device())
    }

    fn encode_error(&self, failure: &Failure) -> EncoderError {
        map_failure(
            failure,
            Phase::Encode,
            self.session.device().removed_reason().is_err(),
        )
    }

    fn gpu_error(error: &GpuError) -> EncoderError {
        if error.is_device_lost() {
            EncoderError::DeviceLost
        } else {
            EncoderError::BackendError {
                backend: BackendId::new(NVENC_BACKEND_ID),
                message: error.to_string(),
            }
        }
    }

    fn is_mapped(&self, key: usize) -> bool {
        self.registered
            .iter()
            .find(|(known, _)| *known == key)
            .is_some_and(|(_, registration)| {
                self.pending
                    .iter()
                    .any(|pending| pending.registration == *registration)
            })
    }

    /// The registration of `texture`, registering it if needed.
    fn registration_for(
        &mut self,
        guard: &ContextGuard<'_>,
        texture: &ID3D11Texture2D,
    ) -> Result<Registration, EncoderError> {
        let key = texture.as_raw() as usize;
        if let Some((_, registration)) = self.registered.iter().find(|(known, _)| *known == key) {
            return Ok(*registration);
        }
        if self.registered.len() >= MAX_REGISTRATIONS {
            let idle = self.registered.iter().position(|(_, registration)| {
                !self
                    .pending
                    .iter()
                    .any(|pending| pending.registration == *registration)
            });
            if let Some(position) = idle {
                let (_, registration) = self.registered.remove(position);
                self.session
                    .unregister(guard, registration)
                    .map_err(|failure| self.encode_error(&failure))?;
            }
        }
        let registration = self
            .session
            .register(guard, texture, self.settings.width, self.settings.height)
            .map_err(|failure| self.encode_error(&failure))?;
        self.registered.push((key, registration));
        Ok(registration)
    }

    /// Map and submit the frame's texture into `output`.
    fn submit(
        &mut self,
        guard: &ContextGuard<'_>,
        texture: &PooledTexture,
        handle: &GpuTextureHandle,
        pts: openrecord_media_core::Timestamp,
        output: Bitstream,
    ) -> Result<(), EncoderError> {
        let (width, height) = (self.settings.width, self.settings.height);
        let mut source = texture.texture().clone();
        let mut keep = handle.clone();
        if self.is_mapped(source.as_raw() as usize) {
            // The canvas repeats a frame whose texture is still an input of
            // a queued picture: encode a copy instead.
            let copy = self
                .copies
                .acquire(width, height)
                .map_err(|error| Self::gpu_error(&error))?;
            copy_texture(guard, copy.texture(), &source)
                .map_err(|error| Self::gpu_error(&error))?;
            source = copy.texture().clone();
            keep = copy.into_handle();
        }
        let registration = self.registration_for(guard, &source)?;
        let mapping = self
            .session
            .map(guard, registration)
            .map_err(|failure| self.encode_error(&failure))?;
        let timestamp = self.timeline.submit(pts);
        let flags = if self.keyframe_requested {
            sys::pic_flag::FORCEIDR | sys::pic_flag::OUTPUT_SPSPPS
        } else {
            0
        };
        let picture = Picture {
            input: mapping,
            output,
            width,
            height,
            flags,
            frame_idx: self.frame_idx,
            timestamp,
        };
        match self.session.encode(guard, picture) {
            Ok(submitted) => {
                self.frame_idx = self.frame_idx.wrapping_add(1);
                self.keyframe_requested = false;
                self.pending.push_back(Pending {
                    output,
                    mapping,
                    registration,
                    _texture: keep,
                });
                if submitted == Submitted::Ready {
                    self.ready = self.pending.len();
                }
                Ok(())
            }
            Err(failure) => {
                self.timeline.cancel(timestamp);
                let error = self.encode_error(&failure);
                if let Err(unmap) = self.session.unmap(guard, mapping) {
                    tracing::warn!(error = %unmap.describe(), "unmapping a refused input failed");
                }
                Err(error)
            }
        }
    }

    /// Unmap the inputs of the pictures in `done`. Their textures stay
    /// listed until the caller has released `guard` and clears the list:
    /// returning a texture to its pool takes the pool's lock, which is
    /// taken before the context guard elsewhere.
    fn unmap_done(&mut self, guard: &ContextGuard<'_>) -> Result<(), EncoderError> {
        let mut result = Ok(());
        for entry in &self.done {
            if let Err(failure) = self.session.unmap(guard, entry.mapping) {
                if result.is_ok() {
                    result = Err(self.encode_error(&failure));
                }
            }
        }
        result
    }

    /// The packet of the oldest ready picture. Its input is unmapped in the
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
        let VideoFrame::Gpu {
            format,
            width,
            height,
            handle,
            pts,
            ..
        } = frame
        else {
            return Err(EncoderError::InvalidFrame(
                "NVENC encodes Direct3D 11 textures, not CPU frames".into(),
            ));
        };
        let expected = (self.settings.width, self.settings.height);
        if *format != PixelFormat::Nv12 || (*width, *height) != expected {
            return Err(EncoderError::InvalidFrame(format!(
                "a {width}x{height} {format:?} frame; this encoder takes {}x{} NV12",
                expected.0, expected.1
            )));
        }
        let device = self.device();
        let texture = PooledTexture::from_handle(handle, &device)
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        if texture.pixel_format() != Some(PixelFormat::Nv12) || texture.size() != expected {
            return Err(EncoderError::InvalidFrame(format!(
                "the frame's texture is {:?} {}x{}, not NV12 {}x{}",
                texture.pixel_format(),
                texture.size().0,
                texture.size().1,
                expected.0,
                expected.1
            )));
        }
        self.timeline
            .check(*pts)
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        let Some(output) = self.free.pop() else {
            return Err(EncoderError::EncoderBusy);
        };
        let guard = device.lock_context();
        let submitted = self
            .unmap_done(&guard)
            .and_then(|()| self.submit(&guard, texture, handle, *pts, output));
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
        let device = self.device();
        let guard = device.lock_context();
        let ended = self.unmap_done(&guard).and_then(|()| {
            self.session
                .end_of_stream(&guard)
                .map_err(|failure| self.encode_error(&failure))
        });
        drop(guard);
        self.done.clear();
        ended?;
        self.ready = self.pending.len();
        let drained = self.drain(out);
        let guard = device.lock_context();
        let unmapped = self.unmap_done(&guard);
        drop(guard);
        self.done.clear();
        drained.and(unmapped)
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
        let failed = |session: &Session, failure: &Failure| {
            map_failure(
                failure,
                Phase::Open,
                session.device().removed_reason().is_err(),
            )
        };
        let mut encode_config = self
            .session
            .preset_config(
                codec_guid(settings.codec),
                preset_guid(settings.preset),
                tuning_value(settings.tuning),
            )
            .map_err(|failure| failed(&self.session, &failure))?;
        apply(&settings, &mut encode_config);
        self.session
            .reconfigure(&initialize_params(&settings), &encode_config)
            .map_err(|failure| failed(&self.session, &failure))?;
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
        FrameStorage::Gpu { backend: BACKEND }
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

    /// The most copies alive at once while one texture is encoded again
    /// and again: the bookkeeping of `feed`, `submit` and `drain`, without
    /// a driver. Packets are read after every picture, or only once no
    /// bitstream buffer is free.
    fn most_copies_of_a_still_screen(b_frames: u8, read_when_busy: bool) -> usize {
        let group = usize::from(b_frames) + 1;
        // Whether each picture is a copy; the first `ready` can be read.
        let (mut pending, mut done) = (Vec::<bool>::new(), Vec::<bool>::new());
        let (mut ready, mut most) = (0, 0);
        for picture in 0..10 * group {
            if !read_when_busy || pending.len() == bitstream_buffers(b_frames) {
                done.extend(pending.drain(..ready));
                ready = 0;
            }
            assert!(pending.len() < bitstream_buffers(b_frames), "a free buffer");
            let copy = pending.contains(&false);
            let held = pending.iter().chain(&done).filter(|&&copy| copy).count();
            most = most.max(held + usize::from(copy));
            done.clear();
            pending.push(copy);
            if picture % group == 0 {
                ready = pending.len();
            }
        }
        most
    }

    #[test]
    fn a_still_screen_never_runs_out_of_copies_whatever_the_b_frames() {
        // The most the driver reports is 7, for H.264 (ADR-0018).
        for b_frames in 0..=7 {
            for read_when_busy in [false, true] {
                let copies = most_copies_of_a_still_screen(b_frames, read_when_busy);
                assert!(
                    copies <= copy_textures(b_frames),
                    "{copies} copies with {b_frames} B-frames, read when busy: {read_when_busy}"
                );
            }
        }
        // More than the four textures there once were.
        assert_eq!(most_copies_of_a_still_screen(5, false), 5);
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
        let mut arenas = Arenas::new();
        // Bytes that hold a start code are no NAL units in AV1.
        let payload = [0x12, 0, 0x32, 4, 0, 0, 0, 1];
        let packet = arenas.packet(Codec::Av1, &payload).unwrap();
        assert_eq!(&packet[..], payload);
        assert_eq!(framing(Codec::Av1), PacketFraming::Obu);
        let packet = arenas.packet(Codec::Hevc, &[0, 0, 0, 1, 0x40]).unwrap();
        assert_eq!(&packet[..], [0, 0, 0, 1, 0x40]);
        assert_eq!(framing(Codec::Hevc), PacketFraming::LengthPrefixed4);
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
