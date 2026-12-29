//! One Media Foundation encoder session (Windows, ADR-0062 sections 5 to
//! 7, ADR-0237, ADR-0324).
//!
//! - Input: CPU NV12 frames, copied into a tightly packed buffer (stride
//!   equal to the width) per frame; or, when opened with a
//!   [`TextureDevice`], NV12 textures of that device, read by the MFT with
//!   no copy to the CPU when it is Direct3D 11 aware ([`super::textures`],
//!   ADR-0330).
//! - Settings: the `ICodecAPI` values of [`plan`], set before the media
//!   types; a required one the MFT does not support fails the open with
//!   its name.
//! - Output: one Annex B access unit per sample, keyframes from
//!   `MFSampleExtension_CleanPoint`, timestamps from [`Timeline`]. The
//!   `avcC` or `hvcC` record comes from the output type's
//!   `MF_MT_MPEG_SEQUENCE_HEADER`, or from the first keyframe's parameter
//!   sets when the MFT sets none. VP8 and VP9 packets are the codec's
//!   own frames and need no record.
//! - An H.264 bitrate is changed on the running MFT; any other change of
//!   rate opens a second session, whose first picture is a
//!   keyframe, and drains the first (see [`VideoEncoder::switch_rate`]).
//! - Synchronous MFTs (the Microsoft software encoders) follow the basic
//!   processing model: input until `MF_E_NOTACCEPTING`, output until
//!   `MF_E_TRANSFORM_NEED_MORE_INPUT`. Asynchronous MFTs (every hardware
//!   one) are unlocked with `MF_TRANSFORM_ASYNC_UNLOCK` and driven by
//!   their `METransformNeedInput` and `METransformHaveOutput` events, read
//!   without waiting; `feed` waits at most two frame durations for an
//!   input credit, then returns `EncoderBusy`. The tests run that path
//!   on an asynchronous MFT of their own over Microsoft's software
//!   encoder (`asynchronous_tests`), never on a hardware one.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::mem::ManuallyDrop;
use std::num::NonZeroU8;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, EncodedPacket, EncoderError, PacketFraming, RateControlMode,
    RateControlModeKind, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_media_core::bitstream::{
    avc_decoder_configuration, h264_nal, h264_nal_type, hevc_decoder_configuration, hevc_nal,
    hevc_nal_type, split_annex_b,
};
use openrecord_media_core::{FrameStorage, GpuTextureHandle, PixelFormat, VideoFrame};
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonBufferSize, CODECAPI_AVEncCommonMaxBitRate,
    CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonQuality,
    CODECAPI_AVEncCommonQualityVsSpeed, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVDefaultBPictureCount, CODECAPI_AVEncMPVGOPSize,
    CODECAPI_AVEncNumWorkerThreads, CODECAPI_AVEncVideoEncodeQP, CODECAPI_AVEncVideoForceKeyFrame,
    CODECAPI_AVLowLatencyMode, ICodecAPI, IMFActivate, IMFMediaEventGenerator, IMFMediaType,
    IMFSample, IMFShutdown, IMFTransform, MEError, METransformDrainComplete, METransformHaveOutput,
    METransformNeedInput, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFMediaType_Video, MFSampleExtension_CleanPoint, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_END_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
    MF_EVENT_FLAG_NO_WAIT, MF_E_NOTACCEPTING, MF_E_NO_EVENTS_AVAILABLE,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_AVG_BITRATE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE, MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_PIXEL_ASPECT_RATIO,
    MF_MT_SUBTYPE, MF_TRANSFORM_ASYNC, MF_TRANSFORM_ASYNC_UNLOCK,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_UI4, VT_UI8};

use super::choice::limits;
use super::color::color_attributes;
use super::com::{apartment_error, backend_error, ensure_mta, MfRuntime};
use super::enumerate::{subtype, Listed};
use super::mapping::{plan, CodecProperty, CodecValue, EncodePlan};
use super::step;
use super::textures::{DeviceManager, TextureDevice, TexturesInFlight};
use super::timeline::{Timeline, HNS_PER_SECOND};

/// How long `flush` waits for an asynchronous MFT to finish draining.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a throwaway session may stay busy before it takes a frame.
const GREY_TIMEOUT: Duration = Duration::from_secs(3);

/// The `ICodecAPI` GUID of `property`.
fn property_guid(property: CodecProperty) -> GUID {
    match property {
        CodecProperty::RateControlMode => CODECAPI_AVEncCommonRateControlMode,
        CodecProperty::MeanBitRate => CODECAPI_AVEncCommonMeanBitRate,
        CodecProperty::MaxBitRate => CODECAPI_AVEncCommonMaxBitRate,
        CodecProperty::BufferSize => CODECAPI_AVEncCommonBufferSize,
        CodecProperty::Quality => CODECAPI_AVEncCommonQuality,
        CodecProperty::EncodeQp => CODECAPI_AVEncVideoEncodeQP,
        CodecProperty::QualityVsSpeed => CODECAPI_AVEncCommonQualityVsSpeed,
        CodecProperty::GopSize => CODECAPI_AVEncMPVGOPSize,
        CodecProperty::BPictureCount => CODECAPI_AVEncMPVDefaultBPictureCount,
        CodecProperty::LowLatency => CODECAPI_AVLowLatencyMode,
    }
}

/// The `codecapi.h` name of `property`, for refusals.
const fn property_name(property: CodecProperty) -> &'static str {
    match property {
        CodecProperty::RateControlMode => "CODECAPI_AVEncCommonRateControlMode",
        CodecProperty::MeanBitRate => "CODECAPI_AVEncCommonMeanBitRate",
        CodecProperty::MaxBitRate => "CODECAPI_AVEncCommonMaxBitRate",
        CodecProperty::BufferSize => "CODECAPI_AVEncCommonBufferSize",
        CodecProperty::Quality => "CODECAPI_AVEncCommonQuality",
        CodecProperty::EncodeQp => "CODECAPI_AVEncVideoEncodeQP",
        CodecProperty::QualityVsSpeed => "CODECAPI_AVEncCommonQualityVsSpeed",
        CodecProperty::GopSize => "CODECAPI_AVEncMPVGOPSize",
        CodecProperty::BPictureCount => "CODECAPI_AVEncMPVDefaultBPictureCount",
        CodecProperty::LowLatency => "CODECAPI_AVLowLatencyMode",
    }
}

fn variant(value: CodecValue) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: the variant is zeroed (`VT_EMPTY`); the type tag and the
    // matching member of the plain-data union are written together, so
    // the variant is well formed and owns nothing to release.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        match value {
            CodecValue::U32(number) => {
                inner.vt = VT_UI4;
                inner.Anonymous.ulVal = number;
            }
            CodecValue::U64(number) => {
                inner.vt = VT_UI8;
                inner.Anonymous.ullVal = number;
            }
            CodecValue::Bool(flag) => {
                inner.vt = VT_BOOL;
                inner.Anonymous.boolVal = if flag { VARIANT_TRUE } else { VARIANT_FALSE };
            }
        }
    }
    variant
}

/// Two 32-bit values packed as Media Foundation packs a size or a ratio.
fn packed(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn video_type(subtype: &GUID, config: &VideoEncoderConfig) -> windows::core::Result<IMFMediaType> {
    // SAFETY: factory call; attribute setters on the returned object with
    // GUID pointers to constants.
    unsafe {
        let media_type = MFCreateMediaType()?;
        media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media_type.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        media_type.SetUINT64(&MF_MT_FRAME_SIZE, packed(config.width, config.height))?;
        media_type.SetUINT64(
            &MF_MT_FRAME_RATE,
            packed(config.frame_rate.num, config.frame_rate.den),
        )?;
        media_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, packed(1, 1))?;
        media_type.SetUINT32(
            &MF_MT_INTERLACE_MODE,
            u32::try_from(MFVideoInterlace_Progressive.0).unwrap_or(2),
        )?;
        for (attribute, value) in color_attributes(config.color_space) {
            media_type.SetUINT32(attribute, value)?;
        }
        Ok(media_type)
    }
}

/// Whether containers keep a configuration record of `codec`'s stream.
pub const fn has_record(codec: VideoCodec) -> bool {
    matches!(codec, VideoCodec::H264 | VideoCodec::Hevc)
}

/// How this backend's packets of `codec` are laid out.
const fn framing(codec: VideoCodec) -> PacketFraming {
    if has_record(codec) {
        PacketFraming::AnnexB
    } else {
        PacketFraming::Raw
    }
}

/// The access unit's parameter sets (SPS and PPS, and the VPS for HEVC)
/// behind start codes, or `None` when it has none, as every VP8 and VP9
/// frame.
fn parameter_sets(codec: VideoCodec, access_unit: &[u8]) -> Option<Vec<u8>> {
    if !has_record(codec) {
        return None;
    }
    let mut out = Vec::new();
    for unit in split_annex_b(access_unit).ok()? {
        let wanted = match codec {
            VideoCodec::Hevc => matches!(
                hevc_nal_type(unit),
                hevc_nal::VPS | hevc_nal::SPS | hevc_nal::PPS
            ),
            _ => matches!(h264_nal_type(unit), h264_nal::SPS | h264_nal::PPS),
        };
        if wanted {
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(unit);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The `avcC` or `hvcC` record of Annex B parameter sets.
fn record(codec: VideoCodec, parameter_sets: &[u8]) -> Option<Bytes> {
    let built = match codec {
        VideoCodec::Hevc => hevc_decoder_configuration(parameter_sets),
        _ => avc_decoder_configuration(parameter_sets),
    };
    match built {
        Ok(bytes) => Some(Bytes::from(bytes)),
        Err(error) => {
            tracing::warn!(%error, "the encoder's parameter sets give no configuration record");
            None
        }
    }
}

/// What an asynchronous MFT's events said so far.
struct AsyncEvents {
    generator: IMFMediaEventGenerator,
    /// Inputs it asked for and did not get yet.
    credits: u32,
    /// Outputs it announced that were not read yet.
    outputs_ready: u32,
    /// Whether it finished draining.
    drained: bool,
}

/// Opens another session of the MFT a session runs on.
pub type Reopen = Box<dyn Fn(VideoEncoderConfig) -> Result<MfVideoEncoder, EncoderError> + Send>;

/// What a session needs to change its rate while it runs.
pub struct RateSwitch {
    /// The backend the new rate is checked against.
    pub descriptor: BackendDescriptor,
    /// Opens the session that takes over when the running MFT cannot
    /// change to the new rate.
    pub reopen: Reopen,
}

impl std::fmt::Debug for RateSwitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RateSwitch")
            .field("backend", &self.descriptor.id)
            .finish_non_exhaustive()
    }
}

/// What a session reading textures holds besides the MFT.
struct TextureInput {
    device: TextureDevice,
    /// The device as a Direct3D 11 aware MFT was given it.
    manager: Option<DeviceManager>,
    /// The frames the MFT has not let go of yet.
    in_flight: TexturesInFlight,
}

impl TextureInput {
    /// The textures of `device`, if any, given to `transform` when it is
    /// Direct3D 11 aware.
    fn given(
        device: Option<TextureDevice>,
        transform: &IMFTransform,
    ) -> windows::core::Result<Option<Self>> {
        let Some(device) = device else {
            return Ok(None);
        };
        Ok(Some(Self {
            manager: DeviceManager::give(transform, &device)?,
            device,
            in_flight: TexturesInFlight::default(),
        }))
    }

    /// How the MFT reads them, for logs.
    const fn name(&self) -> &'static str {
        if self.manager.is_some() {
            "textures"
        } else {
            "textures through their buffers"
        }
    }
}

/// A Media Foundation encoder session behind the encoder port.
pub struct MfVideoEncoder {
    backend: &'static str,
    transform: IMFTransform,
    codec_api: ICodecAPI,
    /// The events of an asynchronous MFT.
    events: Option<AsyncEvents>,
    /// What created the MFT, shut down with it.
    activate: Option<IMFActivate>,
    /// Set by the backend; without it the rate stays.
    switch: Option<RateSwitch>,
    config: VideoEncoderConfig,
    plan: EncodePlan,
    timeline: Timeline,
    codec_config: Option<Bytes>,
    provides_samples: bool,
    output_size: u32,
    spare: Option<IMFSample>,
    keyframe_requested: bool,
    pending: Vec<EncodedPacket>,
    flushed: bool,
    /// The device whose textures it reads; CPU frames without it.
    /// Released after the transform, which may still hold some.
    textures: Option<TextureInput>,
    // Declared last: released after the transform.
    _runtime: MfRuntime,
}

// SAFETY: the transform and its interfaces were created in the MTA, whose
// interface pointers are valid on any thread of the apartment; every
// method that touches them joins the calling thread to the MTA first and
// fails on a single-threaded apartment thread, and `&mut self` keeps
// calls on one thread at a time.
unsafe impl Send for MfVideoEncoder {}

impl std::fmt::Debug for MfVideoEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MfVideoEncoder")
            .field("backend", &self.backend)
            .field("config", &self.config)
            .field("asynchronous", &self.events.is_some())
            .field("in_flight", &self.timeline.in_flight())
            .finish_non_exhaustive()
    }
}

impl MfVideoEncoder {
    /// Open the MFT of `listed` for `config`, already checked against the
    /// backend's descriptor. Runs in the MTA, with `runtime` started. With
    /// `textures` the session takes frames of that device only; with
    /// `threads` the MFT runs on so many, when it can be told.
    pub fn open(
        backend: &'static str,
        listed: Listed,
        config: VideoEncoderConfig,
        textures: Option<TextureDevice>,
        threads: Option<NonZeroU8>,
        runtime: MfRuntime,
    ) -> Result<Self, EncoderError> {
        let Listed { entry, activate } = listed;
        step::at(CardRefusal::Activate);
        // SAFETY: creates the MFT the activation object describes.
        let transform: IMFTransform = unsafe { activate.ActivateObject() }
            .map_err(|e| backend_error(backend, "activate the encoder MFT", &e))?;
        // Before the media types: the encoder reads it as it sets them.
        if let Some(threads) = threads {
            let kept = worker_threads(&transform, threads);
            tracing::debug!(backend, threads, kept, "the software encoder's threads");
        }
        let mut encoder = Self::open_transform(
            backend,
            transform,
            entry.asynchronous,
            config,
            textures,
            runtime,
        )?;
        encoder.activate = Some(activate);
        Ok(encoder)
    }

    /// Open a session on `transform`, an encoder MFT created in the MTA,
    /// driven by its events when `asynchronous`.
    pub fn open_transform(
        backend: &'static str,
        transform: IMFTransform,
        asynchronous: bool,
        config: VideoEncoderConfig,
        textures: Option<TextureDevice>,
        runtime: MfRuntime,
    ) -> Result<Self, EncoderError> {
        let error = |context: &'static str| {
            move |e: windows::core::Error| backend_error(backend, context, &e)
        };
        let output_subtype = subtype(config.codec).ok_or_else(|| {
            EncoderError::UnsupportedConfig(format!(
                "{backend} encodes H.264, HEVC, VP8 and VP9, not {:?}",
                config.codec
            ))
        })?;
        let plan = plan(&config);
        let events = if asynchronous {
            Some(AsyncEvents {
                generator: unlock(&transform).map_err(error("unlock the asynchronous MFT"))?,
                credits: 0,
                outputs_ready: 0,
                drained: false,
            })
        } else {
            None
        };
        // Before the media types, as Direct3D 11 aware MFTs ask.
        step::at(CardRefusal::Device);
        let textures = TextureInput::given(textures, &transform)
            .map_err(error("give the MFT the Direct3D 11 device"))?;
        step::at(CardRefusal::Settings);
        let codec_api: ICodecAPI = transform
            .cast()
            .map_err(error("read the MFT's ICodecAPI"))?;
        apply(backend, &codec_api, &plan)?;
        step::at(CardRefusal::Types);
        let output = video_type(&output_subtype, &config).map_err(error("describe the output"))?;
        let input =
            video_type(&MFVideoFormat_NV12, &config).map_err(error("describe the NV12 input"))?;
        // SAFETY: attribute setters on types owned here, then the output
        // and input types of stream 0 (output first, as encoders ask).
        unsafe {
            output
                .SetUINT32(&MF_MT_AVG_BITRATE, plan.average_bitrate)
                .and_then(|()| {
                    plan.profile.map_or(Ok(()), |profile| {
                        output.SetUINT32(&MF_MT_MPEG2_PROFILE, profile)
                    })
                })
                .map_err(error("describe the output"))?;
            input
                .SetUINT32(&MF_MT_DEFAULT_STRIDE, config.width)
                .map_err(error("describe the NV12 input"))?;
            transform
                .SetOutputType(0, &output, 0)
                .map_err(error("set the output type"))?;
            transform
                .SetInputType(0, &input, 0)
                .map_err(error("set the NV12 input type"))?;
        }
        let codec_config = announced_record(&transform, config.codec, asynchronous);
        if codec_config.is_none() && has_record(config.codec) {
            tracing::debug!(
                backend,
                "no sequence header at open; the record comes from the first keyframe"
            );
        }
        // SAFETY: stream 0 exists once both types are set.
        let info =
            unsafe { transform.GetOutputStreamInfo(0) }.map_err(error("read the output stream"))?;
        let provides_samples =
            info.dwFlags & u32::try_from(MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0).unwrap_or(0) != 0;
        let frame_bytes = config.width.saturating_mul(config.height).saturating_mul(3) / 2;
        // SAFETY: notifications without parameters.
        unsafe {
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .and_then(|()| transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0))
                .map_err(error("start streaming"))?;
        }
        tracing::debug!(
            backend,
            codec = ?config.codec,
            asynchronous,
            input = textures.as_ref().map_or("frames", TextureInput::name),
            "Media Foundation encoder opened"
        );
        Ok(Self {
            backend,
            transform,
            codec_api,
            events,
            activate: None,
            switch: None,
            timeline: Timeline::new(config.frame_rate, plan.b_frames),
            config,
            plan,
            codec_config,
            provides_samples,
            output_size: if info.cbSize == 0 {
                frame_bytes.max(4096)
            } else {
                info.cbSize
            },
            spare: None,
            keyframe_requested: false,
            pending: Vec::with_capacity(8),
            flushed: false,
            textures,
            _runtime: runtime,
        })
    }

    /// The `ICodecAPI` plan the session was opened with.
    #[must_use]
    pub fn plan(&self) -> &EncodePlan {
        &self.plan
    }

    /// The `avcC` or `hvcC` record of this session's parameter sets,
    /// learned from a mid-grey frame this (throwaway) session encodes. For
    /// MFTs that set no `MF_MT_MPEG_SEQUENCE_HEADER` at open, such as the
    /// HEVC Video Extensions encoder: a session opened with the same
    /// config writes the same parameter sets.
    pub fn probe_record(mut self) -> Result<Option<Bytes>, EncoderError> {
        self.feed_grey(0..1)?;
        self.flush(&mut Vec::with_capacity(1))?;
        Ok(self.codec_config.take())
    }

    /// Feed the mid-grey frames of places `range`, giving a busy encoder
    /// each one again for a while: a hardware one may take a moment to ask
    /// for its first frame.
    pub fn feed_grey(&mut self, range: std::ops::Range<u32>) -> Result<(), EncoderError> {
        let (width, height) = (self.config.width, self.config.height);
        let grey = if let Some(input) = &self.textures {
            input.device.grey(width, height)?
        } else {
            let len = usize::try_from(u64::from(width) * u64::from(height) * 3 / 2).unwrap_or(0);
            VideoFrame::Cpu {
                format: PixelFormat::Nv12,
                width,
                height,
                stride: width,
                data: std::sync::Arc::from(vec![128_u8; len]),
                color_space: self.config.color_space,
                pts: openrecord_media_core::Timestamp::new(0, HNS_PER_SECOND),
            }
        };
        for index in range {
            let time = i64::from(index) * self.timeline.frame_hns();
            let grey = grey.with_pts(openrecord_media_core::Timestamp::new(time, HNS_PER_SECOND));
            let deadline = Instant::now() + GREY_TIMEOUT;
            while let Err(error) = self.feed(&grey) {
                if !matches!(error, EncoderError::EncoderBusy) || Instant::now() >= deadline {
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// Take `record` as the session's configuration record, when it has
    /// none of its own yet.
    pub fn adopt_record(&mut self, record: Option<Bytes>) {
        if self.codec_config.is_none() {
            self.codec_config = record;
        }
    }

    /// Let the session change its rate while it runs.
    pub fn set_rate_switch(&mut self, switch: RateSwitch) {
        self.switch = Some(switch);
    }

    fn error(&self, context: &str, error: &windows::core::Error) -> EncoderError {
        backend_error(self.backend, context, error)
    }

    fn join(&self) -> Result<(), EncoderError> {
        ensure_mta().map_err(|code| apartment_error(self.backend, code))
    }

    /// Read every queued event of an asynchronous MFT, without waiting.
    fn pump(&mut self) -> Result<(), EncoderError> {
        let backend = self.backend;
        let Some(events) = self.events.as_mut() else {
            return Ok(());
        };
        loop {
            // SAFETY: a non-blocking read of the MFT's event queue.
            let event = match unsafe { events.generator.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(error) if error.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(error) => return Err(backend_error(backend, "read the MFT's events", &error)),
            };
            // SAFETY: reads of an event this function owns.
            let (kind, status) = unsafe { (event.GetType(), event.GetStatus()) };
            let kind = kind.map_err(|e| backend_error(backend, "read an MFT event", &e))?;
            match i32::try_from(kind).unwrap_or(-1) {
                k if k == METransformNeedInput.0 => events.credits += 1,
                k if k == METransformHaveOutput.0 => events.outputs_ready += 1,
                k if k == METransformDrainComplete.0 => events.drained = true,
                k if k == MEError.0 => {
                    let code = status.unwrap_or(windows::core::HRESULT(-1));
                    return Err(backend_error(
                        backend,
                        "the MFT reported an error",
                        &windows::core::Error::from(code),
                    ));
                }
                _ => {}
            }
        }
    }

    /// Read every output the MFT has into [`Self::pending`].
    fn collect(&mut self) -> Result<(), EncoderError> {
        if self.events.is_some() {
            self.pump()?;
            while let Some(events) = self
                .events
                .as_mut()
                .filter(|events| events.outputs_ready > 0)
            {
                events.outputs_ready -= 1;
                if let Some(sample) = self.pull()? {
                    self.packet(&sample)?;
                }
            }
        } else {
            while let Some(sample) = self.pull()? {
                self.packet(&sample)?;
            }
        }
        Ok(())
    }

    /// The next output sample; `None` when the MFT needs input, or when an
    /// asynchronous one changed its output type and will announce the
    /// sample again.
    fn pull(&mut self) -> Result<Option<IMFSample>, EncoderError> {
        loop {
            let offered = if self.provides_samples {
                None
            } else {
                match self.spare.take() {
                    Some(sample) => Some(sample),
                    None => Some(
                        output_sample(self.output_size)
                            .map_err(|e| self.error("allocate an output sample", &e))?,
                    ),
                }
            };
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(offered),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0_u32;
            // SAFETY: one output buffer description for stream 0, valid
            // for the call; the MFT fills `pSample` (when it provides
            // samples) and may set `pEvents`; both are taken back below.
            let result = unsafe {
                self.transform
                    .ProcessOutput(0, &mut buffers, &raw mut status)
            };
            // SAFETY: each field is taken exactly once and never used again.
            let (sample, events) = unsafe {
                (
                    ManuallyDrop::take(&mut buffers[0].pSample),
                    ManuallyDrop::take(&mut buffers[0].pEvents),
                )
            };
            drop(events);
            match result {
                Ok(()) => return Ok(sample),
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                    if !self.provides_samples {
                        self.spare = sample;
                    }
                    return Ok(None);
                }
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    if !self.provides_samples {
                        self.spare = sample;
                    }
                    self.renegotiate()?;
                    if self.events.is_some() {
                        // One read for each event: the MFT announces the
                        // output again once it has its new type.
                        return Ok(None);
                    }
                }
                Err(error) => return Err(self.error("read an encoded sample", &error)),
            }
        }
    }

    /// Take the output type the MFT now offers, after a stream change.
    fn renegotiate(&mut self) -> Result<(), EncoderError> {
        // SAFETY: stream 0 of a running MFT; the type it offers is set
        // back unchanged, then the stream's requirements are read again.
        unsafe {
            let offered = self
                .transform
                .GetOutputAvailableType(0, 0)
                .map_err(|e| self.error("read the changed output type", &e))?;
            self.transform
                .SetOutputType(0, &offered, 0)
                .map_err(|e| self.error("set the changed output type", &e))?;
            let info = self
                .transform
                .GetOutputStreamInfo(0)
                .map_err(|e| self.error("read the output stream", &e))?;
            self.provides_samples = info.dwFlags
                & u32::try_from(MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0).unwrap_or(0)
                != 0;
            if info.cbSize > 0 {
                self.output_size = info.cbSize;
                self.spare = None;
            }
        }
        Ok(())
    }

    /// Turn an output sample into a packet in [`Self::pending`].
    fn packet(&mut self, sample: &IMFSample) -> Result<(), EncoderError> {
        // SAFETY: reads of a sample the MFT handed over.
        let (time, clean) = unsafe {
            (
                sample.GetSampleTime(),
                sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0,
            )
        };
        let time = time.map_err(|e| self.error("read a sample time", &e))?;
        let data = sample_bytes(sample).map_err(|e| self.error("read an encoded sample", &e))?;
        if !self.provides_samples {
            // The buffer is offered again for the next output.
            self.spare = Some(sample.clone());
        }
        if data.is_empty() {
            return Ok(());
        }
        let (pts, dts) =
            self.timeline
                .packet(time)
                .map_err(|error| EncoderError::BackendError {
                    backend: BackendId::new(self.backend),
                    message: error.to_string(),
                })?;
        if clean {
            let written = parameter_sets(self.config.codec, &data)
                .and_then(|sets| record(self.config.codec, &sets));
            match (&self.codec_config, written) {
                (None, written) => self.codec_config = written,
                // What a file or a stream was opened with no longer reads
                // these pictures.
                (Some(known), Some(written)) if *known != written => {
                    return Err(EncoderError::BackendError {
                        backend: BackendId::new(self.backend),
                        message: "a keyframe carries other parameter sets than the stream's".into(),
                    });
                }
                _ => {}
            }
        }
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: framing(self.config.codec),
            data: Bytes::from(data),
            pts,
            dts,
            is_keyframe: clean,
        });
        Ok(())
    }

    /// Wait at most two frame durations for an asynchronous MFT to ask
    /// for input, reading its outputs meanwhile.
    fn await_credit(&mut self) -> Result<bool, EncoderError> {
        let wait =
            Duration::from_nanos(u64::try_from(self.timeline.frame_hns()).unwrap_or(166_667) * 200);
        let deadline = Instant::now() + wait;
        loop {
            self.collect()?;
            if self
                .events
                .as_ref()
                .is_some_and(|events| events.credits > 0)
            {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_micros(250));
        }
    }

    /// End the MFT's stream and read what it still holds into
    /// [`Self::pending`].
    fn finish(&mut self) -> Result<(), EncoderError> {
        // SAFETY: notifications without parameters.
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)
                .and_then(|()| self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0))
        }
        .map_err(|e| self.error("drain the encoder", &e))?;
        if self.events.is_some() {
            let deadline = Instant::now() + DRAIN_TIMEOUT;
            loop {
                self.collect()?;
                if self.events.as_ref().is_some_and(|events| events.drained) {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(EncoderError::BackendError {
                        backend: BackendId::new(self.backend),
                        message: format!(
                            "the encoder MFT did not finish draining in {} s",
                            DRAIN_TIMEOUT.as_secs()
                        ),
                    });
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        } else {
            self.collect()?;
        }
        self.flushed = true;
        Ok(())
    }

    /// Give the running MFT the bitrates of `plan`, a plan of the same
    /// rate-control kind: whether it took them all.
    fn retarget(&self, plan: &EncodePlan) -> bool {
        plan.settings
            .iter()
            .filter(|setting| {
                matches!(
                    setting.property,
                    CodecProperty::MeanBitRate
                        | CodecProperty::MaxBitRate
                        | CodecProperty::BufferSize
                )
            })
            .all(|setting| {
                let guid = property_guid(setting.property);
                let value = variant(setting.value);
                // SAFETY: a property GUID constant and a well-formed
                // variant.
                unsafe { self.codec_api.SetValue(&raw const guid, &raw const value) }.is_ok()
            })
    }

    /// Change to `mode` on the running MFT, or on a session `switch`
    /// opens that takes this one's place.
    fn switch_with(
        &mut self,
        switch: &RateSwitch,
        mode: RateControlMode,
        keyframe: bool,
    ) -> Result<(), EncoderError> {
        let mut wanted = self.config.clone();
        wanted.rate_control = mode;
        check_video_settings(&switch.descriptor, &limits(), &wanted)?;
        let kind = mode.kind();
        if kind == self.config.rate_control.kind()
            && matches!(kind, RateControlModeKind::Cbr | RateControlModeKind::Vbr)
            && follows_new_bitrates(wanted.codec)
        {
            let plan = plan(&wanted);
            if self.retarget(&plan) {
                self.plan = plan;
                self.config = wanted;
                self.keyframe_requested |= keyframe;
                return Ok(());
            }
            // Back to the rate it had, in case it took part of the plan.
            self.retarget(&self.plan);
        }
        let mut next = (switch.reopen)(wanted)?;
        // A session that announces nothing is held to the running stream's
        // record at its first keyframe, which the trial before a recording
        // has seen at both rates: asking a third session now would cost
        // the program some pictures.
        next.adopt_record(self.codec_config.clone());
        if next.codec_config != self.codec_config {
            return Err(EncoderError::UnsupportedConfig(
                "this rate writes other parameter sets than the running stream's".into(),
            ));
        }
        self.finish()?;
        next.pending = std::mem::take(&mut self.pending);
        *self = next;
        tracing::info!(?kind, "a second encoder session took over at the new rate");
        Ok(())
    }

    /// What `frame` hands this session, checked: a CPU picture, or a
    /// texture of the session's device.
    fn picture<'a>(&self, frame: &'a VideoFrame) -> Result<Picture<'a>, EncoderError> {
        let (format, width, height) = match frame {
            VideoFrame::Cpu {
                format,
                width,
                height,
                ..
            }
            | VideoFrame::Gpu {
                format,
                width,
                height,
                ..
            } => (*format, *width, *height),
        };
        if format != PixelFormat::Nv12 {
            return Err(EncoderError::InvalidFrame(format!(
                "frame pixel format {format:?}, the session takes NV12"
            )));
        }
        if (width, height) != (self.config.width, self.config.height) {
            return Err(EncoderError::InvalidFrame(format!(
                "frame {width}x{height} does not match session {}x{}",
                self.config.width, self.config.height
            )));
        }
        match (frame, &self.textures) {
            (VideoFrame::Cpu { stride, data, .. }, None) => {
                let (w, h, s) = (width as usize, height as usize, *stride as usize);
                let needed = s * (h + h / 2);
                if s < w || data.len() < needed {
                    return Err(EncoderError::InvalidFrame(format!(
                        "NV12 frame needs {needed} bytes with stride {s}, got {}",
                        data.len()
                    )));
                }
                Ok(Picture::Cpu(data, (w, h, s)))
            }
            (VideoFrame::Gpu { handle, .. }, Some(_)) => Ok(Picture::Texture(handle)),
            (VideoFrame::Gpu { .. }, None) => Err(EncoderError::InvalidFrame(
                "this session takes CPU frames, not textures".into(),
            )),
            (VideoFrame::Cpu { .. }, Some(_)) => Err(EncoderError::InvalidFrame(
                "this session takes textures of its device, not CPU frames".into(),
            )),
        }
    }

    /// `picture` as an input sample at `time` for `duration` (100 ns).
    fn sample(
        &self,
        picture: &Picture<'_>,
        time: i64,
        duration: i64,
    ) -> Result<IMFSample, EncoderError> {
        match (picture, &self.textures) {
            (Picture::Texture(handle), Some(input)) => {
                let texture = input
                    .device
                    .texture(handle)
                    .map_err(EncoderError::InvalidFrame)?;
                input
                    .in_flight
                    .sample(&texture, (*handle).clone(), time, duration)
                    .map_err(|e| self.error("wrap the frame's texture", &e))
            }
            (Picture::Cpu(data, size), _) => nv12_sample(data, *size, time, duration)
                .map_err(|e| self.error("copy the frame", &e)),
            (Picture::Texture(_), None) => Err(EncoderError::InvalidFrame(
                "this session takes CPU frames, not textures".into(),
            )),
        }
    }

    fn force_keyframe(&mut self) -> Result<(), EncoderError> {
        let value = variant(CodecValue::U32(1));
        // SAFETY: a property GUID constant and a well-formed `VT_UI4`.
        unsafe {
            self.codec_api
                .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &raw const value)
        }
        .map_err(|e| self.error("force a keyframe", &e))
    }
}

/// Whether a running encoder MFT of `codec` follows a bitrate set while it
/// encodes. Microsoft documents it for H.264 encoders; its HEVC encoder
/// takes the value and keeps the old rate, and none answers
/// `ICodecAPI::IsModifiable` (`E_NOTIMPL`).
const fn follows_new_bitrates(codec: VideoCodec) -> bool {
    matches!(codec, VideoCodec::H264)
}

/// A checked input picture.
enum Picture<'a> {
    /// NV12 bytes, with their width, height and stride.
    Cpu(&'a [u8], (usize, usize, usize)),
    /// An NV12 texture.
    Texture(&'a GpuTextureHandle),
}

/// Unlock an asynchronous MFT and return its event generator.
fn unlock(transform: &IMFTransform) -> windows::core::Result<IMFMediaEventGenerator> {
    // SAFETY: attribute reads and writes on the MFT's own store.
    unsafe {
        let attributes = transform.GetAttributes()?;
        if attributes.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        }
    }
    transform.cast()
}

/// The most threads `CODECAPI_AVEncNumWorkerThreads` takes.
pub(super) const MAX_WORKER_THREADS: u8 = 16;

/// Have the encoder MFT `transform` run on `threads` threads; whether it
/// says it does.
pub(super) fn worker_threads(transform: &IMFTransform, threads: NonZeroU8) -> bool {
    let wanted = u32::from(threads.get().min(MAX_WORKER_THREADS));
    let Ok(codec_api) = transform.cast::<ICodecAPI>() else {
        return false;
    };
    let guid = CODECAPI_AVEncNumWorkerThreads;
    let value = variant(CodecValue::U32(wanted));
    // SAFETY: a property GUID constant and a well-formed variant.
    unsafe {
        codec_api.IsSupported(&raw const guid).is_ok()
            && codec_api
                .SetValue(&raw const guid, &raw const value)
                .is_ok()
    }
}

/// Set every setting of `plan`; a required one the MFT does not support
/// fails with its name.
pub(super) fn apply(
    backend: &str,
    codec_api: &ICodecAPI,
    plan: &EncodePlan,
) -> Result<(), EncoderError> {
    for setting in &plan.settings {
        let guid = property_guid(setting.property);
        let name = property_name(setting.property);
        // SAFETY: a property GUID constant.
        if unsafe { codec_api.IsSupported(&raw const guid) }.is_err() {
            if setting.required {
                return Err(EncoderError::UnsupportedConfig(format!(
                    "{backend}: the encoder MFT does not support {name}"
                )));
            }
            continue;
        }
        let value = variant(setting.value);
        // SAFETY: a property GUID constant and a well-formed variant.
        if let Err(error) = unsafe { codec_api.SetValue(&raw const guid, &raw const value) } {
            if setting.required {
                return Err(EncoderError::UnsupportedConfig(format!(
                    "{backend}: the encoder MFT refuses {name} = {:?} ({error})",
                    setting.value
                )));
            }
        }
    }
    Ok(())
}

/// The configuration record of the header an MFT announces: of its
/// parameter sets alone, as it may put other NAL units (SEI) there, which
/// no record holds.
///
/// The header of an asynchronous MFT, a graphics card's, is not taken:
/// AMD's announces another colour description than its keyframes carry,
/// and a file opened with it is refused at its first keyframe. The
/// keyframes say what the stream holds.
fn announced_record(
    transform: &IMFTransform,
    codec: VideoCodec,
    asynchronous: bool,
) -> Option<Bytes> {
    if asynchronous {
        return None;
    }
    let sets = parameter_sets(codec, &sequence_header(transform)?)?;
    record(codec, &sets)
}

/// `MF_MT_MPEG_SEQUENCE_HEADER` of the current output type, when set.
fn sequence_header(transform: &IMFTransform) -> Option<Vec<u8>> {
    let mut data = std::ptr::null_mut();
    let mut len = 0_u32;
    // SAFETY: on success the store allocates a copy of `len` bytes with
    // the COM allocator; it is copied, then freed once.
    unsafe {
        let current = transform.GetOutputCurrentType(0).ok()?;
        current
            .GetAllocatedBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &raw mut data, &raw mut len)
            .ok()?;
        let bytes = if data.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(data, len as usize).to_vec()
        };
        CoTaskMemFree(Some(data.cast_const().cast()));
        (!bytes.is_empty()).then_some(bytes)
    }
}

/// An empty sample with a `size`-byte buffer, for MFTs that do not
/// allocate their output.
fn output_sample(size: u32) -> windows::core::Result<IMFSample> {
    // SAFETY: factory calls on objects owned here.
    unsafe {
        let buffer = MFCreateMemoryBuffer(size)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        Ok(sample)
    }
}

/// The bytes of `sample`, copied; its buffer is emptied for reuse.
fn sample_bytes(sample: &IMFSample) -> windows::core::Result<Vec<u8>> {
    // SAFETY: `Lock` yields a pointer to `len` readable bytes valid until
    // `Unlock`; they are copied before it.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut source = std::ptr::null_mut();
        let mut len = 0_u32;
        buffer.Lock(&raw mut source, None, Some(&raw mut len))?;
        let bytes = if source.is_null() || len == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(source, len as usize).to_vec()
        };
        buffer.Unlock()?;
        buffer.SetCurrentLength(0)?;
        Ok(bytes)
    }
}

/// A sample holding the NV12 picture of `data` (rows of `stride` bytes,
/// the interleaved chroma plane after `height` luma rows) packed with a
/// stride of `width`, at `time` for `duration` (100 ns).
fn nv12_sample(
    data: &[u8],
    (width, height, stride): (usize, usize, usize),
    time: i64,
    duration: i64,
) -> windows::core::Result<IMFSample> {
    let rows = height + height / 2;
    let len = width * rows;
    let len32 = u32::try_from(len).map_err(|_| windows::core::Error::from(MF_E_NOTACCEPTING))?;
    // SAFETY: `MFCreateMemoryBuffer` returns a buffer of at least `len`
    // bytes; `Lock` yields a pointer to `max` writable bytes valid until
    // `Unlock`; every row copied is `width <= stride` bytes from inside
    // `data` (checked by the caller: `data.len() >= stride * rows`) to
    // inside the first `len <= max` bytes of the buffer, without overlap.
    unsafe {
        let buffer = MFCreateMemoryBuffer(len32)?;
        let mut target = std::ptr::null_mut();
        let mut max = 0_u32;
        buffer.Lock(&raw mut target, Some(&raw mut max), None)?;
        if (max as usize) < len || target.is_null() {
            let _ = buffer.Unlock();
            return Err(windows::core::Error::from(MF_E_NOTACCEPTING));
        }
        if stride == width {
            std::ptr::copy_nonoverlapping(data.as_ptr(), target, len);
        } else {
            for row in 0..rows {
                std::ptr::copy_nonoverlapping(
                    data.as_ptr().add(row * stride),
                    target.add(row * width),
                    width,
                );
            }
        }
        buffer.Unlock()?;
        buffer.SetCurrentLength(len32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        Ok(sample)
    }
}

impl VideoEncoder for MfVideoEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame(
                "the encoder was flushed; open a new one".into(),
            ));
        }
        let picture = self.picture(frame)?;
        self.join()?;
        let needs_credit = self
            .events
            .as_ref()
            .is_some_and(|events| events.credits == 0);
        if needs_credit && !self.await_credit()? {
            return Err(EncoderError::EncoderBusy);
        }
        if self.keyframe_requested {
            self.force_keyframe()?;
            self.keyframe_requested = false;
        }
        let (time, duration) = self
            .timeline
            .submit(frame.pts())
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        let sample = match self.sample(&picture, time, duration) {
            Ok(sample) => sample,
            Err(error) => {
                self.timeline.cancel_last();
                return Err(error);
            }
        };
        let mut attempts = 0;
        loop {
            // SAFETY: stream 0, a live sample, no flags.
            match unsafe { self.transform.ProcessInput(0, &sample, 0) } {
                Ok(()) => break,
                Err(error) if error.code() == MF_E_NOTACCEPTING && attempts == 0 => {
                    attempts += 1;
                    if let Err(error) = self.collect() {
                        self.timeline.cancel_last();
                        return Err(error);
                    }
                }
                Err(error) => {
                    self.timeline.cancel_last();
                    if error.code() == MF_E_NOTACCEPTING {
                        return Err(EncoderError::EncoderBusy);
                    }
                    return Err(self.error("encode a frame", &error));
                }
            }
        }
        if let Some(events) = self.events.as_mut() {
            events.credits = events.credits.saturating_sub(1);
        }
        self.collect()
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.join()?;
        if !self.flushed {
            self.collect()?;
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.join()?;
        if !self.flushed {
            self.finish()?;
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }

    /// H.264 bitrates change on the running MFT. Another codec's, or
    /// another kind of rate control, cannot: a second session
    /// of the same MFT takes over, its first picture a keyframe whatever
    /// `keyframe` says, once it wrote the parameter sets containers
    /// already hold; the first session's last packets come out before its
    /// own.
    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::UnsupportedConfig(
                "the encoder was flushed; open a new one".into(),
            ));
        }
        self.join()?;
        let Some(switch) = self.switch.take() else {
            return Err(EncoderError::UnsupportedConfig(
                "this encoder session cannot change its rate while it runs".into(),
            ));
        };
        let switched = self.switch_with(&switch, mode, keyframe);
        self.switch = Some(switch);
        switched
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.codec_config.clone()
    }

    fn input_storage(&self) -> FrameStorage {
        self.textures
            .as_ref()
            .map_or(FrameStorage::Cpu, |input| FrameStorage::Gpu {
                backend: input.device.backend(),
            })
    }
}

impl Drop for MfVideoEncoder {
    fn drop(&mut self) {
        if ensure_mta().is_err() {
            return;
        }
        // SAFETY: a notification without parameters, then the shutdown of
        // the MFT (asynchronous ones expose `IMFShutdown`) and of the
        // activation object that created it, each once.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
            if let Some(activate) = &self.activate {
                let _ = activate.ShutdownObject();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::choice::software_choice;
    use super::super::com::in_mta;
    use super::super::enumerate::list;
    use super::*;

    #[test]
    fn parameter_sets_are_taken_from_a_keyframe() {
        let access_unit = [
            0, 0, 0, 1, 0x67, 0x64, 0, 0x1F, 0, 0, 0, 1, 0x68, 0xEE, 0, 0, 1, 0x65, 0x88, 0x84,
        ];
        assert_eq!(
            parameter_sets(VideoCodec::H264, &access_unit).unwrap(),
            vec![0, 0, 0, 1, 0x67, 0x64, 0, 0x1F, 0, 0, 0, 1, 0x68, 0xEE]
        );
        assert!(parameter_sets(VideoCodec::H264, &[0, 0, 1, 0x41, 0x9A]).is_none());
        // VPS (32), SPS (33), PPS (34) and an IDR slice (19) in HEVC.
        let hevc = [
            0, 0, 1, 0x40, 1, 0, 0, 1, 0x42, 1, 0, 0, 1, 0x44, 1, 0, 0, 1, 0x26, 1,
        ];
        assert_eq!(
            parameter_sets(VideoCodec::Hevc, &hevc).unwrap(),
            vec![0, 0, 0, 1, 0x40, 1, 0, 0, 0, 1, 0x42, 1, 0, 0, 0, 1, 0x44, 1]
        );
    }

    /// Microsoft's H.264 encoder says how many threads it was given
    /// (ADR-0345).
    #[test]
    fn the_software_encoder_takes_the_threads_it_is_given_up_to_sixteen() {
        in_mta(|| {
            let _runtime = MfRuntime::acquire().expect("start Media Foundation");
            let listed = list(VideoCodec::H264).expect("list the encoder MFTs");
            let entries: Vec<_> = listed.iter().map(|item| item.entry.clone()).collect();
            let Some(chosen) = software_choice(&entries, VideoCodec::H264).cloned() else {
                println!("SKIPPED: no Microsoft software H.264 encoder MFT");
                return;
            };
            let item = listed.into_iter().find(|item| item.entry == chosen);
            let item = item.expect("the one chosen is listed");
            // SAFETY: creates the software encoder, in the MTA.
            let transform: IMFTransform =
                unsafe { item.activate.ActivateObject() }.expect("the software encoder");
            for (given, runs) in [(1, 1), (3, 3), (16, 16), (64, 16)] {
                assert!(worker_threads(&transform, NonZeroU8::new(given).unwrap()));
                let codec_api: ICodecAPI = transform.cast().expect("ICodecAPI");
                // SAFETY: a property GUID constant.
                let value = unsafe { codec_api.GetValue(&CODECAPI_AVEncNumWorkerThreads) };
                let value = value.expect("the threads are read back");
                // SAFETY: the tag is read first, then the member it names.
                let threads = unsafe {
                    let inner = &value.Anonymous.Anonymous;
                    assert_eq!(inner.vt, VT_UI4);
                    inner.Anonymous.ulVal
                };
                assert_eq!(threads, runs, "{given} given");
            }
        });
    }

    #[test]
    fn sizes_and_ratios_are_packed_high_then_low() {
        assert_eq!(packed(1920, 1080), 0x0000_0780_0000_0438);
        assert_eq!(packed(30_000, 1_001), (30_000 << 32) | 0x3E9);
    }
}
