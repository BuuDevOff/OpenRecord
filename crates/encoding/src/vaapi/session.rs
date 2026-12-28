//! A VA-API encoder session behind the encoder port.

use std::collections::VecDeque;
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    BackendDescriptor, Bytes, EncodedPacket, EncoderError, PacketFraming, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_media_core::bitstream::{
    avc_decoder_configuration, h264_nal, h264_nal_type, hevc_decoder_configuration, hevc_nal,
    hevc_nal_type, split_annex_b,
};
use openrecord_media_core::{PixelFormat, Timestamp, VideoFrame};

use super::bits::Nal;
use super::buffers::{self, Quantizer, Targets};
use super::choice::{limits, VaEntry};
use super::context::{Context, Nv12, Submission, SLOTS};
use super::device::Display;
use super::gop::{Gop, Picture};
use super::library::backend_error;
use super::mapping::{quality_level, rate_plan, RatePlan};
use super::{h264, hevc, sys};

/// The stream's headers, in either codec.
#[derive(Debug)]
enum Stream {
    H264(h264::Stream),
    Hevc(hevc::Stream),
}

impl Stream {
    fn of(entry: &VaEntry, config: &VideoEncoderConfig) -> Self {
        let (width, height) = (config.width, config.height);
        let (frame_rate, color) = (config.frame_rate, config.color_space);
        if entry.codec == VideoCodec::Hevc {
            Self::Hevc(hevc::Stream {
                tools: hevc::Tools::of(entry.hevc_features, entry.hevc_blocks),
                width,
                height,
                frame_rate,
                color,
                both_lists: entry.both_lists,
            })
        } else {
            Self::H264(h264::Stream {
                profile: match entry.profile {
                    sys::VAProfileH264High => h264::Profile::High,
                    sys::VAProfileH264Main => h264::Profile::Main,
                    _ => h264::Profile::ConstrainedBaseline,
                },
                width,
                height,
                frame_rate,
                color,
            })
        }
    }

    /// The parameter sets but the picture's, then the picture's.
    fn parameter_sets(&self, init_qp: u8) -> (Vec<Nal>, Nal) {
        match self {
            Self::H264(stream) => (vec![stream.sps()], stream.pps(init_qp)),
            Self::Hevc(stream) => (vec![stream.vps(), stream.sps()], stream.pps(init_qp)),
        }
    }
}

/// A picture handed to the driver and not read back yet.
#[derive(Debug, Clone, Copy)]
struct InFlight {
    slot: usize,
    pts: Timestamp,
    idr: bool,
}

/// A VA-API encoder session: H.264 or HEVC in Annex B, one packet for each
/// frame in the order fed, the parameter sets in front of every keyframe.
///
/// A packet comes out of [`drain`](VideoEncoder::drain) as soon as the
/// driver says its picture is ready, and at the latest after the next
/// frame was fed.
#[derive(Debug)]
pub struct VaapiVideoEncoder {
    context: Context,
    display: Arc<Display>,
    entry: VaEntry,
    descriptor: BackendDescriptor,
    config: VideoEncoderConfig,
    stream: Stream,
    /// The headers this session writes, `VA_ENC_PACKED_HEADER_*`.
    packed: u32,
    rate: RatePlan,
    /// Whether the driver has not heard of `rate` yet.
    rate_changed: bool,
    gop: Gop,
    /// Pictures handed over, for the slots and the reconstructed surfaces.
    submitted: usize,
    in_flight: VecDeque<InFlight>,
    pending: Vec<EncodedPacket>,
    keyframe_requested: bool,
    /// The parameter sets of the stream, behind start codes.
    parameter_sets: Vec<u8>,
    codec_config: Bytes,
    flushed: bool,
}

impl VaapiVideoEncoder {
    /// Open `entry` on `display` for `config`, already checked against
    /// `descriptor`. One grey picture is encoded for the parameter sets,
    /// which most drivers write themselves.
    pub(super) fn open(
        display: Arc<Display>,
        entry: VaEntry,
        descriptor: BackendDescriptor,
        config: VideoEncoderConfig,
    ) -> Result<Self, EncoderError> {
        let rate = rate_plan(config.rate_control, entry.rate_controls).ok_or_else(|| {
            EncoderError::UnsupportedConfig(format!(
                "the driver has no {:?} rate control",
                config.rate_control.kind()
            ))
        })?;
        let packed = entry.packed_headers
            & (sys::VA_ENC_PACKED_HEADER_SEQUENCE
                | sys::VA_ENC_PACKED_HEADER_PICTURE
                | sys::VA_ENC_PACKED_HEADER_SLICE);
        let size = (
            config.width.next_multiple_of(16),
            config.height.next_multiple_of(16),
        );
        let context = Context::open(Arc::clone(&display), &entry, rate.control, packed, size)?;
        let mut encoder = Self {
            context,
            display,
            stream: Stream::of(&entry, &config),
            gop: Gop::new(config.gop.keyframe_interval_frames),
            entry,
            descriptor,
            config,
            packed,
            rate,
            rate_changed: false,
            submitted: 0,
            in_flight: VecDeque::with_capacity(SLOTS),
            pending: Vec::with_capacity(SLOTS),
            keyframe_requested: false,
            parameter_sets: Vec::new(),
            codec_config: Bytes::new(),
            flushed: false,
        };
        encoder.learn_parameter_sets()?;
        tracing::debug!(
            driver = %encoder.entry.driver,
            codec = ?encoder.config.codec,
            control = rate.control,
            packed,
            "VA-API encoder opened"
        );
        Ok(encoder)
    }

    /// Encode a grey picture and keep its parameter sets, or ours when the
    /// driver writes none.
    fn learn_parameter_sets(&mut self) -> Result<(), EncoderError> {
        let grey = grey(&self.config, 0);
        self.submit(nv12(&self.config, &grey)?, grey.pts())?;
        let picture = self
            .in_flight
            .pop_front()
            .ok_or_else(|| backend_error("no picture in flight".to_owned()))?;
        let stream = self.context.read(picture.slot)?;
        self.parameter_sets = parameter_sets(self.config.codec, &stream).unwrap_or_else(|| {
            let (first, last) = self.stream.parameter_sets(self.quantizer().init);
            first
                .into_iter()
                .chain([last])
                .flat_map(|unit| unit.bytes)
                .collect()
        });
        self.codec_config = self.record(&self.parameter_sets)?;
        self.gop.restart();
        Ok(())
    }

    /// The `avcC` or `hvcC` record of `sets`, which must be complete.
    fn record(&self, sets: &[u8]) -> Result<Bytes, EncoderError> {
        match self.config.codec {
            VideoCodec::Hevc => hevc_decoder_configuration(sets),
            _ => avc_decoder_configuration(sets),
        }
        .map(Bytes::from)
        .map_err(|error| {
            EncoderError::InitializationFailed(format!(
                "the driver's parameter sets give no configuration record: {error}"
            ))
        })
    }

    fn quantizer(&self) -> Quantizer {
        Quantizer::of(
            self.rate.qp,
            self.packed & sys::VA_ENC_PACKED_HEADER_SLICE != 0,
        )
    }

    /// Hand `picture` to the driver. A failure leaves the group of pictures
    /// where it was.
    fn submit(&mut self, picture: Nv12<'_>, pts: Timestamp) -> Result<(), EncoderError> {
        let slot = self.submitted % SLOTS;
        self.context.upload(slot, picture)?;
        let next = self.gop.peek(self.keyframe_requested);
        let targets = Targets {
            reconstructed: self.context.reconstructed(self.submitted),
            reference: self.context.reconstructed(self.submitted.wrapping_sub(1)),
            coded: self.context.coded(slot),
        };
        let mut list = self.context.picture();
        self.describe(&mut list, next, targets)?;
        list.encode(slot)?;
        self.gop.submitted(next);
        self.submitted += 1;
        self.keyframe_requested = false;
        self.rate_changed = false;
        self.in_flight.push_back(InFlight {
            slot,
            pts,
            idr: next.idr,
        });
        Ok(())
    }

    /// The buffers of `picture`, in the order drivers read them: the
    /// sequence, what goes with it, the picture, its headers, the slice.
    fn describe(
        &self,
        list: &mut Submission<'_>,
        picture: Picture,
        targets: Targets,
    ) -> Result<(), EncoderError> {
        let interval = self.gop.interval();
        let qp = self.quantizer();
        if picture.idr {
            let kind = sys::VAEncSequenceParameterBufferType;
            match &self.stream {
                Stream::H264(stream) => {
                    list.parameter(kind, &buffers::h264_sequence(stream, interval, &self.rate))?;
                }
                Stream::Hevc(stream) => {
                    list.parameter(kind, &buffers::hevc_sequence(stream, interval, &self.rate))?;
                }
            }
        }
        if self.rate.controlled() && (picture.idr || self.rate_changed) {
            list.misc(
                sys::VAEncMiscParameterTypeRateControl,
                buffers::rate_control(&self.rate, self.rate_changed),
            )?;
            if self.rate.buffer_bits > 0 {
                list.misc(
                    sys::VAEncMiscParameterTypeHRD,
                    buffers::buffering(&self.rate),
                )?;
            }
            list.misc(
                sys::VAEncMiscParameterTypeFrameRate,
                buffers::frame_rate(self.config.frame_rate),
            )?;
        }
        if picture.idr {
            let level = quality_level(
                self.config.preset,
                self.entry.quality_levels,
                self.entry.is_mesa(),
            );
            if let Some(quality_level) = level {
                list.misc(
                    sys::VAEncMiscParameterTypeQualityLevel,
                    sys::VAEncMiscParameterBufferQualityLevel {
                        quality_level,
                        va_reserved: [0; 4],
                    },
                )?;
            }
        }
        let kind = sys::VAEncPictureParameterBufferType;
        match &self.stream {
            Stream::H264(stream) => list.parameter(
                kind,
                &buffers::h264_picture_parameters(stream, picture, targets, qp),
            )?,
            Stream::Hevc(stream) => list.parameter(
                kind,
                &buffers::hevc_picture_parameters(stream, picture, targets, qp),
            )?,
        }
        self.headers(list, picture, qp)?;
        let kind = sys::VAEncSliceParameterBufferType;
        match &self.stream {
            Stream::H264(stream) => {
                list.parameter(kind, &buffers::h264_slice(stream, picture, targets, qp))
            }
            Stream::Hevc(stream) => {
                list.parameter(kind, &buffers::hevc_slice(stream, picture, targets, qp))
            }
        }
    }

    /// The headers of `picture` the driver asks for.
    fn headers(
        &self,
        list: &mut Submission<'_>,
        picture: Picture,
        qp: Quantizer,
    ) -> Result<(), EncoderError> {
        let asked = |header: u32| self.packed & header != 0;
        if picture.idr {
            let (mut sequence, of_picture) = self.stream.parameter_sets(qp.init);
            let apart = asked(sys::VA_ENC_PACKED_HEADER_PICTURE);
            let mut picture_set = Vec::new();
            if apart {
                picture_set.push(of_picture);
            } else {
                sequence.push(of_picture);
            }
            if asked(sys::VA_ENC_PACKED_HEADER_SEQUENCE) {
                list.header(sys::VAEncPackedHeaderSequence, &sequence)?;
            }
            list.header(sys::VAEncPackedHeaderPicture, &picture_set)?;
        }
        if asked(sys::VA_ENC_PACKED_HEADER_SLICE) {
            let header = match &self.stream {
                Stream::H264(stream) => stream.slice_header(picture, qp.delta),
                Stream::Hevc(stream) => stream.slice_header(picture, qp.delta),
            };
            list.header(sys::VAEncPackedHeaderSlice, &[header])?;
        }
        Ok(())
    }

    /// Wait for the oldest picture and make its packet.
    fn collect(&mut self) -> Result<(), EncoderError> {
        let Some(picture) = self.in_flight.pop_front() else {
            return Ok(());
        };
        let mut data = self.context.read(picture.slot)?;
        if data.is_empty() {
            return Err(backend_error("the driver gave an empty picture".to_owned()));
        }
        if picture.idr {
            // Mesa writes the sequence's again only when it changed.
            match parameter_sets(self.config.codec, &data) {
                Some(sets) if sets == self.parameter_sets => {}
                Some(sets) if self.record(&sets).is_ok() => {
                    tracing::warn!("the driver changed the parameter sets of a running stream");
                    self.parameter_sets = sets;
                }
                _ => data = [&self.parameter_sets[..], &data].concat(),
            }
        }
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(data),
            pts: picture.pts,
            dts: picture.pts,
            is_keyframe: picture.idr,
        });
        Ok(())
    }

    /// Feed the mid-grey frames of places `range`.
    pub(super) fn feed_grey(&mut self, range: std::ops::Range<u32>) -> Result<(), EncoderError> {
        for index in range {
            self.feed(&grey(&self.config, index))?;
        }
        Ok(())
    }
}

impl VideoEncoder for VaapiVideoEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InitializationFailed(
                "the encoder was flushed; open a new one".into(),
            ));
        }
        let picture = nv12(&self.config, frame)?;
        while self.in_flight.len() >= SLOTS {
            self.collect()?;
        }
        self.submit(picture, frame.pts())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        // The driver has had a whole frame's time for every picture but the
        // last, so those are waited for: Mesa never says one is ready.
        while let Some(oldest) = self.in_flight.front() {
            if self.in_flight.len() == 1 && !self.context.ready(oldest.slot) {
                break;
            }
            self.collect()?;
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.flushed = true;
        while !self.in_flight.is_empty() {
            self.collect()?;
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InitializationFailed(
                "the encoder was flushed; open a new one".into(),
            ));
        }
        let mut wanted = self.config.clone();
        wanted.rate_control = mode;
        check_video_settings(&self.descriptor, &limits(), &wanted)?;
        // The control is part of the driver's config. A constant QP is in
        // the parameter sets, unless the slice headers are ours.
        let same = rate_plan(mode, self.entry.rate_controls).filter(|plan| {
            plan.control == self.rate.control
                && (plan.controlled() || self.packed & sys::VA_ENC_PACKED_HEADER_SLICE != 0)
        });
        if let Some(plan) = same {
            self.rate = plan;
            self.rate_changed = true;
            self.config = wanted;
            self.keyframe_requested |= keyframe;
            return Ok(());
        }
        let mut next = Self::open(
            Arc::clone(&self.display),
            self.entry.clone(),
            self.descriptor.clone(),
            wanted,
        )?;
        if next.codec_config != self.codec_config {
            return Err(EncoderError::UnsupportedConfig(
                "this rate writes other parameter sets than the running stream's".into(),
            ));
        }
        while !self.in_flight.is_empty() {
            self.collect()?;
        }
        next.pending = std::mem::take(&mut self.pending);
        *self = next;
        tracing::info!(kind = ?mode.kind(), "a second encoder session took over at the new rate");
        Ok(())
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(self.codec_config.clone())
    }
}

/// `frame` as a session of `config` reads it, checked.
fn nv12<'a>(config: &VideoEncoderConfig, frame: &'a VideoFrame) -> Result<Nv12<'a>, EncoderError> {
    let format = frame.format();
    if format != PixelFormat::Nv12 {
        return Err(EncoderError::InvalidFrame(format!(
            "frame pixel format {format:?}, the session takes NV12"
        )));
    }
    let (width, height) = frame.size();
    if (width, height) != (config.width, config.height) {
        return Err(EncoderError::InvalidFrame(format!(
            "frame {width}x{height} does not match session {}x{}",
            config.width, config.height
        )));
    }
    let VideoFrame::Cpu { stride, data, .. } = frame else {
        return Err(EncoderError::InvalidFrame(
            "this session takes CPU frames, not textures".into(),
        ));
    };
    let (width, height, stride) = (width as usize, height as usize, *stride as usize);
    let needed = stride * (height + height / 2);
    if stride < width || data.len() < needed {
        return Err(EncoderError::InvalidFrame(format!(
            "NV12 frame needs {needed} bytes with stride {stride}, got {}",
            data.len()
        )));
    }
    Ok(Nv12 {
        data,
        width,
        height,
        stride,
    })
}

/// The mid-grey frame of place `index` for a session of `config`.
fn grey(config: &VideoEncoderConfig, index: u32) -> VideoFrame {
    let len = config.width as usize * config.height as usize * 3 / 2;
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width: config.width,
        height: config.height,
        stride: config.width,
        data: Arc::from(vec![128_u8; len]),
        color_space: config.color_space,
        pts: Timestamp::new(
            i64::from(index) * i64::from(config.frame_rate.den),
            config.frame_rate.num,
        ),
    }
}

/// The parameter sets of an access unit behind start codes, or `None` when
/// it has none.
fn parameter_sets(codec: VideoCodec, access_unit: &[u8]) -> Option<Vec<u8>> {
    let mut sets = Vec::new();
    for unit in split_annex_b(access_unit).ok()? {
        let wanted = match codec {
            VideoCodec::Hevc => matches!(
                hevc_nal_type(unit),
                hevc_nal::VPS | hevc_nal::SPS | hevc_nal::PPS
            ),
            _ => matches!(h264_nal_type(unit), h264_nal::SPS | h264_nal::PPS),
        };
        if wanted {
            sets.extend_from_slice(&[0, 0, 0, 1]);
            sets.extend_from_slice(unit);
        }
    }
    (!sets.is_empty()).then_some(sets)
}
