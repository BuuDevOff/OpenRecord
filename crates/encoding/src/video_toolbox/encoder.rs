//! One VideoToolbox encoder session behind the encoder port (macOS,
//! ADR-0386).
//!
//! - Input: CPU NV12 frames, copied into pixel buffers of the session's
//!   pool.
//! - Settings: the properties of a [`VtPlan`]; one the config needs and the
//!   encoder refuses fails the open with its name, hints may be refused.
//! - Output: one Annex B access unit per frame, in the order of the frames,
//!   each with its frame's own timestamp ([`Timeline`]).
//! - A bitrate is changed on the running session; another kind of rate
//!   opens a second session, whose first picture is a keyframe, and drains
//!   the first (see [`VideoEncoder::switch_rate`]).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use objc2_core_foundation::{CFBoolean, CFNumber, CFString, CFType};
use objc2_video_toolbox::{
    kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AllowOpenGOP,
    kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_DataRateLimits,
    kVTCompressionPropertyKey_ExpectedFrameRate, kVTCompressionPropertyKey_MaxKeyFrameInterval,
    kVTCompressionPropertyKey_ProfileLevel, kVTCompressionPropertyKey_Quality,
    kVTCompressionPropertyKey_RealTime, kVTProfileLevel_H264_High_4_1,
    kVTProfileLevel_H264_High_4_2, kVTProfileLevel_H264_High_5_0, kVTProfileLevel_H264_High_5_1,
    kVTProfileLevel_H264_High_5_2, kVTProfileLevel_H264_High_AutoLevel,
    kVTProfileLevel_HEVC_Main_AutoLevel,
};
use openrecord_application::ports::encoding::{
    BackendDescriptor, BackendId, EncodedPacket, EncoderError, PacketFraming, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::encoder_settings::check_video_settings;
use openrecord_media_core::{ColorRange, PixelFormat, Timestamp, VideoFrame};

use super::access_unit::{access_unit, annex_b, raise_hevc_level, record};
use super::choice::{limits, VtEntry};
use super::color::said;
use super::framework::{
    backend_error, constant_bitrate_key, frame_qp_keys, speed_key, status_text,
};
use super::mapping::{plan, H264Level, VtPlan, VtRate};
use super::session::{Nv12, Output, Session, SessionConfig};
use crate::media_foundation::{Timeline, HNS_PER_SECOND};

/// VideoToolbox times go in with the timeline's own unit.
const TIMESCALE: i32 = HNS_PER_SECOND.cast_signed();
/// Frames a session may hold beyond one for each processor: the software
/// encoder works on as many pictures at once as it has threads.
const FRAMES_HELD: usize = 16;
/// How long a throwaway session may stay busy before it takes a frame.
const GREY_TIMEOUT: Duration = Duration::from_secs(3);

/// What a session needs to change its rate while it runs.
#[derive(Debug, Clone)]
pub struct RateSwitch {
    /// The backend the new rate is checked against.
    pub descriptor: BackendDescriptor,
}

/// A VideoToolbox encoder session behind the encoder port.
pub struct VtVideoEncoder {
    backend: &'static str,
    entry: VtEntry,
    session: Session,
    config: VideoEncoderConfig,
    plan: VtPlan,
    timeline: Timeline,
    /// The time of the newest frame: VideoToolbox asks for growing ones.
    newest: Option<i64>,
    /// The parameter sets of the newest keyframe, behind start codes.
    parameter_sets: Vec<u8>,
    codec_config: Option<Bytes>,
    /// Set by the backend; without it the rate stays.
    switch: Option<RateSwitch>,
    keyframe_requested: bool,
    outputs: Vec<Output>,
    pending: Vec<EncodedPacket>,
    dropped: u64,
    most_held: usize,
    flushed: bool,
}

impl std::fmt::Debug for VtVideoEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VtVideoEncoder")
            .field("backend", &self.backend)
            .field("config", &self.config)
            .field("in_flight", &self.timeline.in_flight())
            .finish_non_exhaustive()
    }
}

/// A property a config needs: refused, the session does not open.
fn needed(
    backend: &str,
    session: &Session,
    name: &str,
    key: &CFString,
    value: &CFType,
) -> Result<(), EncoderError> {
    session
        .set(key, value)
        .map_err(|status| refused(backend, name, status))
}

fn refused(backend: &str, name: &str, status: i32) -> EncoderError {
    EncoderError::UnsupportedConfig(format!(
        "{backend}: the encoder refuses {name} ({})",
        status_text(status)
    ))
}

/// The profile and level a session of `codec` is given.
fn profile_level(codec: VideoCodec, level: H264Level) -> &'static CFString {
    // SAFETY: reads of constants VideoToolbox defines since macOS 10.13 at
    // the latest.
    unsafe {
        match (codec, level) {
            (VideoCodec::Hevc, _) => kVTProfileLevel_HEVC_Main_AutoLevel,
            (_, H264Level::L41) => kVTProfileLevel_H264_High_4_1,
            (_, H264Level::L42) => kVTProfileLevel_H264_High_4_2,
            (_, H264Level::L50) => kVTProfileLevel_H264_High_5_0,
            (_, H264Level::L51) => kVTProfileLevel_H264_High_5_1,
            (_, H264Level::L52) => kVTProfileLevel_H264_High_5_2,
            (_, H264Level::Auto) => kVTProfileLevel_H264_High_AutoLevel,
        }
    }
}

/// Set the rate properties of `rate`.
fn set_rate(backend: &str, session: &Session, rate: VtRate) -> Result<(), EncoderError> {
    let missing = |name: &str| {
        EncoderError::UnsupportedConfig(format!("{backend}: this macOS does not have {name}"))
    };
    match rate {
        VtRate::Constant(bits) => {
            let name = "ConstantBitRate";
            let key = constant_bitrate_key().ok_or_else(|| missing(name))?;
            needed(backend, session, name, key, &CFNumber::new_i32(bits))
        }
        VtRate::Average {
            average,
            limit_bytes,
            window,
        } => {
            // SAFETY: reads of constants of macOS 10.8 and 10.9.
            let (average_key, limits_key) = unsafe {
                (
                    kVTCompressionPropertyKey_AverageBitRate,
                    kVTCompressionPropertyKey_DataRateLimits,
                )
            };
            let bits = CFNumber::new_i32(average);
            needed(backend, session, "AverageBitRate", average_key, &bits)?;
            let limit = [CFNumber::new_i64(limit_bytes), CFNumber::new_f64(window)];
            session
                .set_numbers(limits_key, &limit)
                .map_err(|status| refused(backend, "DataRateLimits", status))
        }
        VtRate::Quality(value) => {
            // SAFETY: a constant of macOS 10.8.
            let key = unsafe { kVTCompressionPropertyKey_Quality };
            let value = CFNumber::new_f64(value);
            needed(backend, session, "Quality", key, &value)
        }
        VtRate::FrameQp(qp) => {
            let name = "MinAllowedFrameQP and MaxAllowedFrameQP";
            let (least, most) = frame_qp_keys().ok_or_else(|| missing(name))?;
            let qp = CFNumber::new_i32(qp);
            needed(backend, session, name, most, &qp)?;
            needed(backend, session, name, least, &qp)
        }
    }
}

/// Whether a running session takes `next` in place of `running`: the same
/// properties with other bitrates.
const fn retargets(running: VtRate, next: VtRate) -> bool {
    matches!(
        (running, next),
        (VtRate::Constant(_), VtRate::Constant(_))
            | (VtRate::Average { .. }, VtRate::Average { .. })
    )
}

impl VtVideoEncoder {
    /// Open the encoder `entry` for `config`, already checked against the
    /// backend's descriptor, with at least `level` when a stream it
    /// continues has one.
    pub fn open(
        backend: &'static str,
        entry: &VtEntry,
        config: VideoEncoderConfig,
        level: Option<H264Level>,
    ) -> Result<Self, EncoderError> {
        let mut encoder = Self::open_session(backend, entry, config.clone(), level)?;
        // VideoToolbox writes no parameter sets before the first picture: a
        // throwaway session with the same settings gives those that
        // consumers read before the first packet.
        let mut probe = Self::open_session(backend, entry, config, level)?;
        probe.feed_grey(0..1)?;
        probe.flush(&mut Vec::with_capacity(1))?;
        encoder.codec_config = probe.codec_config.take();
        Ok(encoder)
    }

    fn open_session(
        backend: &'static str,
        entry: &VtEntry,
        config: VideoEncoderConfig,
        level: Option<H264Level>,
    ) -> Result<Self, EncoderError> {
        let mut plan = plan(&config, entry.rates);
        plan.level = level.map_or(plan.level, |level| level.max(plan.level));
        let colors = said(config.color_space);
        let session = Session::create(&SessionConfig {
            codec: config.codec,
            hardware: entry.hardware,
            width: config.width,
            height: config.height,
            full_range: config.color_space.range == ColorRange::Full,
            attachments: colors
                .iter()
                .map(|said| (said.attachment, said.value))
                .collect(),
        })
        .map_err(|status| backend_error(backend, "open an encoder session", status))?;
        let yes = CFBoolean::new(true);
        let no = CFBoolean::new(false);
        // SAFETY: reads of constants of macOS 10.14 at the latest.
        let (profile, reordering, interval, open_gop, rate, real_time) = unsafe {
            (
                kVTCompressionPropertyKey_ProfileLevel,
                kVTCompressionPropertyKey_AllowFrameReordering,
                kVTCompressionPropertyKey_MaxKeyFrameInterval,
                kVTCompressionPropertyKey_AllowOpenGOP,
                kVTCompressionPropertyKey_ExpectedFrameRate,
                kVTCompressionPropertyKey_RealTime,
            )
        };
        let level = profile_level(config.codec, plan.level);
        needed(backend, &session, "ProfileLevel", profile, level)?;
        needed(backend, &session, "AllowFrameReordering", reordering, no)?;
        let frames = CFNumber::new_i32(plan.keyframe_interval);
        needed(backend, &session, "MaxKeyFrameInterval", interval, &frames)?;
        let frames_per_second = CFNumber::new_f64(
            f64::from(config.frame_rate.num.max(1)) / f64::from(config.frame_rate.den.max(1)),
        );
        // Hints: not every encoder knows them.
        let _ = session.set(open_gop, no);
        let _ = session.set(rate, &frames_per_second);
        let _ = session.set(real_time, if plan.real_time { yes } else { no });
        if let Some(speed) = speed_key() {
            let _ = session.set(speed, if plan.speed_over_quality { yes } else { no });
        }
        for said in &colors {
            let _ = session.set(said.property, said.value);
        }
        set_rate(backend, &session, plan.rate)?;
        session
            .prepare()
            .map_err(|status| backend_error(backend, "prepare the encoder", status))?;
        tracing::debug!(
            backend,
            codec = ?config.codec,
            encoder = entry.name,
            ?plan,
            "VideoToolbox encoder opened"
        );
        let processors = std::thread::available_parallelism().map_or(8, std::num::NonZero::get);
        Ok(Self {
            backend,
            entry: entry.clone(),
            session,
            timeline: Timeline::new(config.frame_rate, 0),
            config,
            plan,
            newest: None,
            parameter_sets: Vec::new(),
            codec_config: None,
            switch: None,
            keyframe_requested: false,
            outputs: Vec::with_capacity(16),
            pending: Vec::with_capacity(16),
            dropped: 0,
            most_held: FRAMES_HELD + processors,
            flushed: false,
        })
    }

    /// The properties the session was given.
    #[must_use]
    pub const fn plan(&self) -> &VtPlan {
        &self.plan
    }

    /// Frames the encoder left out to keep its data rate.
    #[must_use]
    pub const fn dropped_frames(&self) -> u64 {
        self.dropped
    }

    /// Feed the mid-grey frames of places `range`, giving a busy encoder
    /// each one again for a while.
    pub(super) fn feed_grey(&mut self, range: std::ops::Range<u32>) -> Result<(), EncoderError> {
        let (width, height) = (self.config.width, self.config.height);
        let len = usize::try_from(u64::from(width) * u64::from(height) * 3 / 2).unwrap_or(0);
        let data: Arc<[u8]> = Arc::from(vec![128_u8; len]);
        for index in range {
            let grey = VideoFrame::Cpu {
                format: PixelFormat::Nv12,
                width,
                height,
                stride: width,
                data: Arc::clone(&data),
                color_space: self.config.color_space,
                pts: Timestamp::new(i64::from(index) * self.timeline.frame_hns(), HNS_PER_SECOND),
            };
            let deadline = Instant::now() + GREY_TIMEOUT;
            while let Err(error) = self.feed(&grey) {
                if !matches!(error, EncoderError::EncoderBusy) || Instant::now() >= deadline {
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// Let the session change its rate while it runs.
    pub(super) fn set_rate_switch(&mut self, switch: RateSwitch) {
        self.switch = Some(switch);
    }

    /// Turn what the encoder handed back into packets in
    /// [`Self::pending`].
    fn collect(&mut self) -> Result<(), EncoderError> {
        let mut outputs = std::mem::take(&mut self.outputs);
        self.session.take(&mut outputs);
        let mut result = Ok(());
        for output in outputs.drain(..) {
            let taken = self.output(output);
            if result.is_ok() {
                result = taken;
            }
        }
        self.outputs = outputs;
        result
    }

    fn output(&mut self, output: Output) -> Result<(), EncoderError> {
        let failed = |message: String| EncoderError::BackendError {
            backend: BackendId::new(self.backend),
            message,
        };
        let number = match output {
            Output::Packet { number, .. }
            | Output::Dropped { number }
            | Output::Failed { number, .. } => number,
        };
        let (pts, dts) = self
            .timeline
            .packet(number)
            .map_err(|error| failed(error.to_string()))?;
        let (data, mut sets) = match output {
            Output::Packet {
                data,
                parameter_sets,
                ..
            } => (data, parameter_sets),
            Output::Dropped { .. } => {
                self.dropped += 1;
                return Ok(());
            }
            Output::Failed { status, .. } => {
                return Err(backend_error(self.backend, "encode a frame", status));
            }
        };
        if self.config.codec == VideoCodec::Hevc {
            raise_hevc_level(&mut sets, self.plan.hevc_level);
        }
        let sets = annex_b(&sets);
        let (data, is_keyframe) = access_unit(self.config.codec, &data, &sets)
            .map_err(|error| failed(format!("read an encoded picture: {error}")))?;
        if is_keyframe && sets != self.parameter_sets {
            if self.codec_config.is_none() {
                let built = record(self.config.codec, &sets)
                    .map_err(|error| failed(format!("read the parameter sets: {error}")))?;
                self.codec_config = Some(Bytes::from(built));
            }
            self.parameter_sets = sets;
        }
        self.pending.push(EncodedPacket {
            video_codec: Some(self.config.codec),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(data),
            pts,
            dts,
            is_keyframe,
        });
        Ok(())
    }

    /// Wait at most two frame durations for the encoder to finish a frame
    /// when it holds as many as it may.
    fn await_room(&mut self) -> Result<bool, EncoderError> {
        let wait =
            Duration::from_nanos(u64::try_from(self.timeline.frame_hns()).unwrap_or(166_667) * 200);
        let deadline = Instant::now() + wait;
        loop {
            self.collect()?;
            if self.timeline.in_flight() < self.most_held {
                return Ok(true);
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(false);
            };
            self.session.wait(left);
        }
    }

    /// Read what the encoder still holds into [`Self::pending`].
    fn finish(&mut self) -> Result<(), EncoderError> {
        self.session
            .complete()
            .map_err(|status| backend_error(self.backend, "finish the frames", status))?;
        self.flushed = true;
        if self.dropped > 0 {
            tracing::info!(
                backend = self.backend,
                dropped = self.dropped,
                "frames the encoder left out to keep its data rate"
            );
        }
        self.collect()
    }

    /// Change to `mode` on the running session, or on a second one that
    /// takes its place.
    fn switch_with(
        &mut self,
        switch: &RateSwitch,
        mode: RateControlMode,
        keyframe: bool,
    ) -> Result<(), EncoderError> {
        let mut wanted = self.config.clone();
        wanted.rate_control = mode;
        check_video_settings(&switch.descriptor, &limits(), &wanted)?;
        let next_plan = plan(&wanted, self.entry.rates);
        if next_plan.level <= self.plan.level && retargets(self.plan.rate, next_plan.rate) {
            match set_rate(self.backend, &self.session, next_plan.rate) {
                Ok(()) => {
                    self.plan.rate = next_plan.rate;
                    self.config = wanted;
                    self.keyframe_requested |= keyframe;
                    return Ok(());
                }
                Err(error) => {
                    tracing::debug!(%error, "the running session keeps its rate");
                    // Back to the rate it had, in case it took a part.
                    let _ = set_rate(self.backend, &self.session, self.plan.rate);
                }
            }
        }
        let mut next = Self::open(self.backend, &self.entry, wanted, Some(self.plan.level))?;
        if next.codec_config != self.codec_config {
            return Err(EncoderError::UnsupportedConfig(
                "this rate writes other parameter sets than the running stream's".into(),
            ));
        }
        self.finish()?;
        next.pending = std::mem::take(&mut self.pending);
        next.dropped = self.dropped;
        *self = next;
        tracing::info!(kind = ?mode.kind(), "a second encoder session took over at the new rate");
        Ok(())
    }

    /// The NV12 bytes of `frame`, checked against the session.
    fn picture<'a>(&self, frame: &'a VideoFrame) -> Result<Nv12<'a>, EncoderError> {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            return Err(EncoderError::InvalidFrame(
                "this session takes CPU frames, not textures".into(),
            ));
        };
        if *format != PixelFormat::Nv12 {
            return Err(EncoderError::InvalidFrame(format!(
                "frame pixel format {format:?}, the session takes NV12"
            )));
        }
        if (*width, *height) != (self.config.width, self.config.height) {
            return Err(EncoderError::InvalidFrame(format!(
                "frame {width}x{height} does not match session {}x{}",
                self.config.width, self.config.height
            )));
        }
        let (width, height, stride) = (*width as usize, *height as usize, *stride as usize);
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
}

impl VideoEncoder for VtVideoEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame(
                "the encoder was flushed; open a new one".into(),
            ));
        }
        let picture = self.picture(frame)?;
        if !self.await_room()? {
            return Err(EncoderError::EncoderBusy);
        }
        let (time, duration) = self
            .timeline
            .submit(frame.pts())
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        if self.newest.is_some_and(|newest| time <= newest) {
            self.timeline.cancel_last();
            return Err(EncoderError::InvalidFrame(format!(
                "the frame at {} does not come after the one before it",
                frame.pts()
            )));
        }
        let encoded = self.session.encode(
            picture,
            time,
            (time, duration, TIMESCALE),
            self.keyframe_requested,
        );
        if let Err(status) = encoded {
            self.timeline.cancel_last();
            return Err(backend_error(self.backend, "encode a frame", status));
        }
        self.newest = Some(time);
        self.keyframe_requested = false;
        self.collect()
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let collected = self.collect();
        out.append(&mut self.pending);
        collected
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let finished = if self.flushed { Ok(()) } else { self.finish() };
        out.append(&mut self.pending);
        finished
    }

    fn request_keyframe(&mut self) {
        self.keyframe_requested = true;
    }

    /// Bitrates change on the running session. Another kind of rate cannot:
    /// a second session of the same encoder takes over, its first picture a
    /// keyframe whatever `keyframe` says, once it wrote the parameter sets
    /// containers already hold; the first session's last packets come out
    /// before its own.
    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::UnsupportedConfig(
                "the encoder was flushed; open a new one".into(),
            ));
        }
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
}
