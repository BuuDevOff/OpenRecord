//! One cursor's output timeline (`TASK.md` 17.4a).

use openrecord_media_core::Timestamp;

use super::exact::Units;
use super::packet::{GivenBefore, TimelineLayout, TimelinePacket, Track};
use super::TimelineError;

/// The timestamps a stored packet leaves with, in its track's time base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OutputTimes {
    /// Output presentation timestamp.
    pub pts: Timestamp,
    /// Output decoding timestamp.
    pub dts: Timestamp,
}

/// Why a packet fed in a segment does not leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Skipped {
    /// Older than the splice: a video packet before the segment's
    /// keyframe, or an audio frame that ends at or before it.
    BeforeSplice,
    /// An audio frame that would overlap one already sent: the previous
    /// segment's audio ran past the splice.
    Overlap,
}

/// What [`OutputTimeline::map`] decided for a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mapped {
    /// Send the packet with these timestamps.
    Send(OutputTimes),
    /// Do not send the packet.
    Skip(Skipped),
}

/// The shift of a segment: output time minus stored time, exactly, a
/// whole number of video frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shift {
    /// The shift in video frames.
    pub video_frames: i128,
    /// The shift, in units of `1 / unit_hz` seconds.
    pub units: i128,
    /// Units per second.
    pub unit_hz: i128,
}

impl Shift {
    /// The shift in nanoseconds, rounded down; `None` past 128 bits.
    #[must_use]
    pub fn as_nanos_floor(self) -> Option<i128> {
        let scaled = self.units.checked_mul(1_000_000_000)?;
        Some(scaled.div_euclid(self.unit_hz))
    }
}

/// What a splice did to the output timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Splice {
    /// Output DTS of the last video packet sent before the splice.
    pub previous_dts: Option<Timestamp>,
    /// Output DTS the segment's keyframe will leave with.
    pub first_dts: Timestamp,
    /// Output PTS the segment's keyframe will leave with.
    pub first_pts: Timestamp,
    /// The segment's shift.
    pub shift: Shift,
}

/// The segment being sent: stored content from one keyframe on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Segment {
    keyframe_dts: i64,
    keyframe_pts: i64,
    /// Exact output minus stored time, in units.
    shift: i128,
    video_started: bool,
    last_video_dts: Option<i64>,
    last_audio_dts: Vec<Option<i64>>,
}

/// The end of what an audio track has sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AudioEnd {
    /// Exact output end of the last frame sent, in units.
    end: i128,
    /// Output DTS of the last frame sent, in ticks.
    dts: i64,
    /// Exact stored start of the last frame sent, in units: where the
    /// track's frames fall on the stored timeline.
    start: i128,
}

/// One cursor's output timeline: continuous and monotonic across splices.
///
/// The cursor starts a segment at a stored keyframe with
/// [`OutputTimeline::splice`], then feeds the segment's packets through
/// [`OutputTimeline::map`] in stored order (by stored time; at equal times
/// video first). Every packet of a segment moves by the same exact shift,
/// on every track, so PTS − DTS and the stored A/V alignment are kept. At
/// a splice the shift is recomputed from exact values, in whole video
/// frames: the keyframe's output DTS follows the last video DTS sent by
/// one frame duration (exactly when the time base counts whole frames,
/// within a tick otherwise), and its PTS follows every PTS sent likewise.
/// Stored content on a grid of frames stays on one output grid, so the
/// output never drifts. Audio moves by the same shift; an audio frame of
/// the new segment that would overlap audio already sent is skipped, so
/// the audio splice leaves a gap shorter than one AAC frame and no
/// overlap. When the audio sent runs more than one AAC frame past the
/// video sent (an encoder that reorders frames hands its video over
/// later than the audio of the same moment), the shift grows by the
/// whole frames that keep the audio frame after the one covering the
/// splice: the segment's audio still starts within one AAC frame of its
/// video, and the output's video leaves that many frames' gap.
///
/// The first segment keeps the stored timestamps (a shift of zero), so a
/// cursor at the head of the store sends what the encoder produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputTimeline {
    layout: TimelineLayout,
    units: Units,
    segment: Option<Segment>,
    /// Exact output decode end of the last video packet sent.
    video_decode_end: Option<i128>,
    /// Exact output presentation end of every video packet sent.
    video_presentation_end: Option<i128>,
    last_video_dts: Option<i64>,
    max_video_pts: Option<i64>,
    audio: Vec<Option<AudioEnd>>,
}

impl OutputTimeline {
    /// A timeline for a connection that sent `layout.epoch`'s sequence
    /// headers. Nothing is sent before the first [`Self::splice`].
    pub fn new(layout: TimelineLayout) -> Result<Self, TimelineError> {
        if layout.audio.len() > usize::from(u8::MAX) + 1 {
            return Err(TimelineError::UnknownTrack);
        }
        let units = Units::of(&layout)?;
        let audio = vec![None; layout.audio.len()];
        Ok(Self {
            layout,
            units,
            segment: None,
            video_decode_end: None,
            video_presentation_end: None,
            last_video_dts: None,
            max_video_pts: None,
            audio,
        })
    }

    /// [`Self::new`] for a connection already given `before` by the
    /// producers: the first splice follows it as a splice follows the
    /// segment before, so the lane's times only grow when a cursor takes
    /// it over.
    ///
    /// # Errors
    ///
    /// As [`Self::new`], and [`TimelineError::TimeBase`] when a track was
    /// given times of another base than the layout's.
    pub fn after(layout: TimelineLayout, before: &GivenBefore) -> Result<Self, TimelineError> {
        let mut timeline = Self::new(layout)?;
        let overflow = TimelineError::Overflow;
        if let Some(video) = before.video {
            let base = timeline.layout.video.time_base_hz();
            if video.pts.time_base_hz != base || video.dts.time_base_hz != base {
                return Err(TimelineError::TimeBase);
            }
            let units = timeline.units.video;
            let end = |ticks| {
                units
                    .of_ticks(ticks)
                    .checked_add(units.frame)
                    .ok_or(overflow)
            };
            timeline.video_decode_end = Some(end(video.dts.ticks)?);
            timeline.video_presentation_end = Some(end(video.pts.ticks)?);
            timeline.last_video_dts = Some(video.dts.ticks);
            timeline.max_video_pts = Some(video.pts.ticks);
        }
        for (index, given) in before.audio.iter().enumerate() {
            let (Some(given), Some(timing), Some(&units)) = (
                given,
                timeline.layout.audio.get(index),
                timeline.units.audio.get(index),
            ) else {
                continue;
            };
            let base = timing.time_base_hz();
            if given.pts.time_base_hz != base || given.dts.time_base_hz != base {
                return Err(TimelineError::TimeBase);
            }
            let start = units.of_ticks(given.pts.ticks);
            timeline.audio[index] = Some(AudioEnd {
                end: start.checked_add(units.frame).ok_or(overflow)?,
                dts: given.dts.ticks,
                start,
            });
        }
        Ok(timeline)
    }

    /// The layout the timeline was made for.
    #[must_use]
    pub fn layout(&self) -> &TimelineLayout {
        &self.layout
    }

    /// The current segment's shift, if a segment started.
    #[must_use]
    pub fn shift(&self) -> Option<Shift> {
        self.segment
            .as_ref()
            .map(|segment| self.shift_of(segment.shift))
    }

    /// Start a segment at the stored video `keyframe`. Refused, with the
    /// timeline unchanged, for a packet that is not a video keyframe or
    /// that belongs to another epoch than the connection's.
    pub fn splice(&mut self, keyframe: &TimelinePacket) -> Result<Splice, TimelineError> {
        if keyframe.track != Track::Video || !keyframe.keyframe {
            return Err(TimelineError::NotAVideoKeyframe);
        }
        self.check_epoch(keyframe)?;
        let shift = self.next_shift(keyframe)?;
        let video = self.units.video;
        let decode_at = video.shifted(keyframe.dts, shift)?;
        let present_at = video.shifted(keyframe.pts, shift)?;
        let base = self.layout.video.time_base_hz();
        self.segment = Some(Segment {
            keyframe_dts: keyframe.dts,
            keyframe_pts: keyframe.pts,
            shift,
            video_started: false,
            last_video_dts: None,
            last_audio_dts: vec![None; self.layout.audio.len()],
        });
        Ok(Splice {
            previous_dts: self.last_video_dts.map(|dts| Timestamp::new(dts, base)),
            first_dts: Timestamp::new(decode_at, base),
            first_pts: Timestamp::new(present_at, base),
            shift: self.shift_of(shift),
        })
    }

    /// The shift of a segment starting at `keyframe`, in whole video
    /// frames so a stored grid of frames stays on the output grid and
    /// rounding of stored ticks never adds up: the keyframe's exact output
    /// time is the nearest whole frame to one frame after the last video
    /// packet sent (and after every presentation time sent), and never at
    /// or before a DTS or PTS already sent.
    fn next_shift(&self, keyframe: &TimelinePacket) -> Result<i128, TimelineError> {
        let video = self.units.video;
        let frame = video.frame;
        let Some(decode_end) = self.video_decode_end else {
            return Ok(self.segment.as_ref().map_or(0, |segment| segment.shift));
        };
        let overflow = TimelineError::Overflow;
        // Whole frames from `at` to `end`, rounded to the nearest.
        let nearest = |end: i128, at: i64| {
            end.checked_sub(video.of_ticks(at))
                .and_then(|span| span.checked_add(frame / 2))
                .map(|span| span.div_euclid(frame))
                .ok_or(overflow)
        };
        // Fewest whole frames that move `at` past the tick `sent`.
        let past = |sent: i64, at: i64| {
            let target = (i128::from(sent) + 1) * video.per_tick;
            target
                .checked_sub(video.of_ticks(at))
                .map(|span| -(-span).div_euclid(frame))
                .ok_or(overflow)
        };
        let mut frames = nearest(decode_end, keyframe.dts)?;
        if let Some(end) = self.video_presentation_end {
            frames = frames.max(nearest(end, keyframe.pts)?);
        }
        if let Some(sent) = self.last_video_dts {
            frames = frames.max(past(sent, keyframe.dts)?);
        }
        if let Some(sent) = self.max_video_pts {
            frames = frames.max(past(sent, keyframe.pts)?);
        }
        let splice = video.of_ticks(keyframe.pts);
        let shown = self.video_presentation_end.unwrap_or(decode_end);
        for (sent, audio) in self.audio.iter().zip(&self.units.audio) {
            // Audio sent up to the frame covering the video's end is the
            // rule above. Audio sent further (an encoder that reorders
            // frames hands its video over later than the audio of the
            // same moment) would make the new segment skip more than
            // one audio frame: the keyframe moves by the whole frames
            // that keep the audio frame after the one covering the
            // splice clear of it. A tick of each track of slack: stored
            // ticks may be rounded.
            let Some(sent) = sent.filter(|sent| {
                shown
                    .checked_add(audio.frame)
                    .and_then(|bound| bound.checked_add(audio.per_tick))
                    .and_then(|bound| bound.checked_add(video.per_tick))
                    .is_some_and(|bound| sent.end > bound)
            }) else {
                continue;
            };
            // The stored frame covering the splice, on the track's grid,
            // and the one after it, which must start past the audio sent
            // (the overlap rule of `map_audio`).
            let covering = splice
                .checked_sub(sent.start)
                .map(|span| span.div_euclid(audio.frame))
                .and_then(|count| count.checked_mul(audio.frame))
                .and_then(|span| sent.start.checked_add(span))
                .ok_or(overflow)?;
            let need = sent
                .end
                .checked_sub(audio.per_tick)
                .and_then(|end| end.checked_sub(covering))
                .and_then(|span| span.checked_sub(audio.frame))
                .and_then(|span| span.checked_add(1))
                .ok_or(overflow)?;
            frames = frames.max(-(-need).div_euclid(frame));
        }
        frames.checked_mul(frame).ok_or(overflow)
    }

    /// Map a stored packet of the current segment to the output timeline.
    pub fn map(&mut self, packet: &TimelinePacket) -> Result<Mapped, TimelineError> {
        self.check_epoch(packet)?;
        match packet.track {
            Track::Video => self.map_video(packet),
            Track::Audio(index) => self.map_audio(usize::from(index), packet),
        }
    }

    fn map_video(&mut self, packet: &TimelinePacket) -> Result<Mapped, TimelineError> {
        let video = self.units.video;
        let segment = self.segment.as_mut().ok_or(TimelineError::NoSegment)?;
        if segment.video_started {
            if segment
                .last_video_dts
                .is_some_and(|last| packet.dts <= last)
            {
                return Err(TimelineError::OutOfOrder);
            }
        } else if packet.dts < segment.keyframe_dts {
            return Ok(Mapped::Skip(Skipped::BeforeSplice));
        } else if !packet.keyframe
            || packet.dts != segment.keyframe_dts
            || packet.pts != segment.keyframe_pts
        {
            return Err(TimelineError::MissingKeyframe);
        }
        let shift = segment.shift;
        let dts = video.shifted(packet.dts, shift)?;
        let pts = video.shifted(packet.pts, shift)?;
        let end = |ticks: i64| {
            video
                .of_ticks(ticks)
                .checked_add(shift)
                .and_then(|at| at.checked_add(video.frame))
                .ok_or(TimelineError::Overflow)
        };
        let decode_end = end(packet.dts)?;
        let presentation_end = end(packet.pts)?;
        segment.video_started = true;
        segment.last_video_dts = Some(packet.dts);
        self.video_decode_end = Some(decode_end);
        self.video_presentation_end = Some(
            self.video_presentation_end
                .map_or(presentation_end, |sent| sent.max(presentation_end)),
        );
        self.last_video_dts = Some(dts);
        self.max_video_pts = Some(self.max_video_pts.map_or(pts, |sent| sent.max(pts)));
        let base = self.layout.video.time_base_hz();
        Ok(Mapped::Send(OutputTimes {
            pts: Timestamp::new(pts, base),
            dts: Timestamp::new(dts, base),
        }))
    }

    fn map_audio(
        &mut self,
        index: usize,
        packet: &TimelinePacket,
    ) -> Result<Mapped, TimelineError> {
        let (Some(timing), Some(&audio)) =
            (self.layout.audio.get(index), self.units.audio.get(index))
        else {
            return Err(TimelineError::UnknownTrack);
        };
        let video = self.units.video;
        let segment = self.segment.as_mut().ok_or(TimelineError::NoSegment)?;
        let splice = video.of_ticks(segment.keyframe_pts);
        if segment.last_audio_dts[index].is_some_and(|last| packet.dts <= last) {
            return Err(TimelineError::OutOfOrder);
        }
        let shift = segment.shift;
        let start = audio.of_ticks(packet.pts);
        let end = start
            .checked_add(audio.frame)
            .ok_or(TimelineError::Overflow)?;
        let out_start = start.checked_add(shift).ok_or(TimelineError::Overflow)?;
        let out_end = end.checked_add(shift).ok_or(TimelineError::Overflow)?;
        let dts = audio.shifted(packet.dts, shift)?;
        let pts = audio.shifted(packet.pts, shift)?;
        segment.last_audio_dts[index] = Some(packet.dts);
        if end <= splice {
            return Ok(Mapped::Skip(Skipped::BeforeSplice));
        }
        if let Some(sent) = self.audio[index] {
            // One tick of slack: a stored tick may be rounded from the
            // exact sample position when the time base is not the rate.
            if out_start <= sent.end.saturating_sub(audio.per_tick) || dts <= sent.dts {
                return Ok(Mapped::Skip(Skipped::Overlap));
            }
        }
        self.audio[index] = Some(AudioEnd {
            end: out_end,
            dts,
            start,
        });
        let base = timing.time_base_hz();
        Ok(Mapped::Send(OutputTimes {
            pts: Timestamp::new(pts, base),
            dts: Timestamp::new(dts, base),
        }))
    }

    fn check_epoch(&self, packet: &TimelinePacket) -> Result<(), TimelineError> {
        if packet.epoch == self.layout.epoch {
            Ok(())
        } else {
            Err(TimelineError::EpochMismatch {
                connection: self.layout.epoch,
                packet: packet.epoch,
            })
        }
    }

    fn shift_of(&self, units: i128) -> Shift {
        Shift {
            video_frames: units / self.units.video.frame,
            units,
            unit_hz: self.units.hz,
        }
    }
}
