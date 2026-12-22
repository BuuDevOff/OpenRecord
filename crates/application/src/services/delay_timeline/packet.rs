//! The abstract packet description the timeline reads, and the timing of
//! each track.
//!
//! The store of encoded packets (`TASK.md` 17.2a) keeps more per record
//! (payload, length, checksum, position); the timeline needs only what is
//! here, so it does not depend on how the store lays records out.

use openrecord_media_core::{FrameRate, Timestamp};

use super::TimelineError;

/// Samples in one AAC-LC frame.
pub const AAC_FRAME_SAMPLES: u32 = 1_024;

/// A track of the delayed stream: the one video track or an audio track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Track {
    /// The video track.
    Video,
    /// The audio track at this index of [`TimelineLayout::audio`].
    Audio(u8),
}

/// The time base of a track and the exact duration of one of its frames.
///
/// A frame lasts `frame_num / frame_den` seconds: `1001 / 30000` for a
/// 29.97 fps picture, `1024 / 48000` for an AAC frame at 48 kHz. Keeping
/// it as a fraction lets the timeline stay exact in a time base where a
/// frame is not a whole number of ticks (nanoseconds at 60 fps).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrackTiming {
    time_base_hz: u32,
    frame_num: u32,
    frame_den: u32,
}

impl TrackTiming {
    /// A track counted in `time_base_hz` whose frames last
    /// `frame_num / frame_den` seconds. A frame must last at least one
    /// tick, so two frames never share a tick after rounding.
    pub fn new(time_base_hz: u32, frame_num: u32, frame_den: u32) -> Result<Self, TimelineError> {
        if time_base_hz == 0 || frame_num == 0 || frame_den == 0 {
            return Err(TimelineError::InvalidTiming);
        }
        if u64::from(frame_num) * u64::from(time_base_hz) < u64::from(frame_den) {
            return Err(TimelineError::InvalidTiming);
        }
        Ok(Self {
            time_base_hz,
            frame_num,
            frame_den,
        })
    }

    /// A video track at `rate`, counted in `time_base_hz`.
    pub fn video(time_base_hz: u32, rate: FrameRate) -> Result<Self, TimelineError> {
        Self::new(time_base_hz, rate.den, rate.num)
    }

    /// An AAC-LC track (1024 samples per frame) at `sample_rate`, counted
    /// in `time_base_hz` (usually the sample rate itself).
    pub fn aac(time_base_hz: u32, sample_rate: u32) -> Result<Self, TimelineError> {
        Self::new(time_base_hz, AAC_FRAME_SAMPLES, sample_rate)
    }

    /// Ticks per second.
    #[must_use]
    pub const fn time_base_hz(self) -> u32 {
        self.time_base_hz
    }

    /// Numerator of the frame duration in seconds.
    #[must_use]
    pub const fn frame_num(self) -> u32 {
        self.frame_num
    }

    /// Denominator of the frame duration in seconds.
    #[must_use]
    pub const fn frame_den(self) -> u32 {
        self.frame_den
    }
}

/// The tracks of one connection: the codec configuration (epoch) whose
/// sequence headers the connection sent, and each track's timing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineLayout {
    /// The epoch whose sequence headers the connection has sent.
    pub epoch: u32,
    /// Timing of the video track.
    pub video: TrackTiming,
    /// Timing of each audio track, by index.
    pub audio: Vec<TrackTiming>,
}

impl TimelineLayout {
    /// The timing of `track`, or `None` for an audio index out of range.
    #[must_use]
    pub fn timing(&self, track: Track) -> Option<TrackTiming> {
        match track {
            Track::Video => Some(self.video),
            Track::Audio(index) => self.audio.get(usize::from(index)).copied(),
        }
    }
}

/// The last times a track was given on a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrackEnd {
    /// The latest presentation timestamp given.
    pub pts: Timestamp,
    /// The last decoding timestamp given.
    pub dts: Timestamp,
}

/// What a connection was given before a cursor took its lane over: the
/// timeline goes on after it ([`super::OutputTimeline::after`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GivenBefore {
    /// The video track; `None` when nothing was given.
    pub video: Option<TrackEnd>,
    /// Each audio track, by its index in the stream.
    pub audio: Vec<Option<TrackEnd>>,
}

/// What the timeline knows of a stored packet.
///
/// `pts` and `dts` are in ticks of the track's [`TrackTiming`]; every
/// track counts from the same origin, as the encoders' packets do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimelinePacket {
    /// Encoder session and codec configuration.
    pub epoch: u32,
    /// The track the packet belongs to.
    pub track: Track,
    /// Whether the packet starts a keyframe (always true for audio).
    pub keyframe: bool,
    /// Presentation timestamp, in track ticks.
    pub pts: i64,
    /// Decoding timestamp, in track ticks.
    pub dts: i64,
    /// Capture time on the media clock, in nanoseconds.
    pub capture_ns: i64,
}

impl TimelinePacket {
    /// The description of a packet whose timestamps carry their time base,
    /// as the store's records do. Refused with
    /// [`TimelineError::TimeBase`] when a timestamp is not counted in its
    /// track's time base (rescaling would round), and with
    /// [`TimelineError::UnknownTrack`] for a track the layout lacks.
    pub fn from_timestamps(
        layout: &TimelineLayout,
        epoch: u32,
        track: Track,
        keyframe: bool,
        pts: Timestamp,
        dts: Timestamp,
        capture: Timestamp,
    ) -> Result<Self, TimelineError> {
        let timing = layout.timing(track).ok_or(TimelineError::UnknownTrack)?;
        let base = timing.time_base_hz();
        if pts.time_base_hz != base || dts.time_base_hz != base {
            return Err(TimelineError::TimeBase);
        }
        let capture_ns = capture.as_nanos().map_err(|_| TimelineError::Overflow)?;
        Ok(Self {
            epoch,
            track,
            keyframe,
            pts: pts.ticks,
            dts: dts.ticks,
            capture_ns,
        })
    }
}
