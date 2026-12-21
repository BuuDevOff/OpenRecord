//! Pause and resume of a recording (TASK.md 8.1b).
//!
//! A pause cuts a span out of the recording's timeline: the canvas and
//! the audio taps go on running, and what they make during the span is
//! dropped before the encoders, so the file plays on without a gap.
//!
//! The span starts at the first canvas slot at or after the moment the
//! user pressed Pause and ends at the first slot at or after the moment
//! they pressed Resume, both on the canvas's frame grid. Everything
//! after it is shifted back by its length. Video frames and audio
//! samples are captured after the press that bounds them, so whichever
//! side reaches the timeline first, it reads the same span: a frame
//! with a time inside it, or a sample, is dropped; after it, both are
//! moved by the same length, rounded to the nearest audio sample.
//!
//! [`PausedSession`] applies the timeline to the video before the
//! encoder (and before the origin probe of ADR-0022, so the audio gate
//! sees the video's shifted timeline); [`PauseTimeline::audio`] tells the
//! gate which part of an audio block to keep and where it goes.

use std::sync::{Mutex, PoisonError};

use openrecord_media_core::{FrameRate, Timestamp};

use crate::ports::audio_engine::ENGINE_SAMPLE_RATE;
use crate::ports::capture::CapturedVideoFrame;
use crate::ports::encoding::{EncodedPacket, EncoderError};
use crate::services::encode_loop::EncodeSession;

/// Why a pause or a resume was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PauseError {
    /// No frame reached the encoder yet: there is nothing to pause.
    #[error("the recording has no frame yet")]
    NotStarted,
    /// Paused already.
    #[error("the recording is paused already")]
    Paused,
    /// Not paused.
    #[error("the recording is not paused")]
    NotPaused,
    /// A time could not be expressed on the frame grid.
    #[error("the time cannot be placed on the frame grid")]
    Time,
}

/// One span cut out of the timeline, in ticks of the canvas's time base
/// (`rate.num` per second): `[start, end)`, `end` unknown while paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: i64,
    end: Option<i64>,
}

#[derive(Debug, Default)]
struct State {
    /// The time of a frame on the grid, once one was seen.
    anchor: Option<i64>,
    spans: Vec<Span>,
}

/// The spans a recording was paused for. Shared by the video side and
/// the audio gate.
#[derive(Debug)]
pub struct PauseTimeline {
    rate: FrameRate,
    state: Mutex<State>,
}

/// A span cut out of a recording, on the media clock: from the first
/// slot of the canvas it dropped to the first one it kept again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PausedSpan {
    /// The first slot dropped.
    pub start: Timestamp,
    /// The first slot kept after it; `None` when the recording stopped
    /// paused.
    pub end: Option<Timestamp>,
}

/// The part of an audio block to keep: `take` samples from `skip`,
/// presented at `start` (engine samples).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioPiece {
    /// Samples skipped from the block's start.
    pub skip: i64,
    /// Samples kept.
    pub take: i64,
    /// Where the kept samples start on the recording's timeline.
    pub start: i64,
}

impl PauseTimeline {
    /// A timeline on the frame grid of `rate`, never paused yet.
    #[must_use]
    pub fn new(rate: FrameRate) -> Self {
        Self {
            rate,
            state: Mutex::new(State::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ticks of the canvas time base for `at`.
    fn ticks(&self, at: Timestamp) -> Result<i64, PauseError> {
        at.rescale(self.rate.num)
            .map(|at| at.ticks)
            .map_err(|_| PauseError::Time)
    }

    /// Ticks of the canvas time base at or after `at`: a press between
    /// two ticks belongs to the later one.
    fn ticks_ceil(&self, at: Timestamp) -> Result<i64, PauseError> {
        let nanos = i128::from(at.as_nanos().map_err(|_| PauseError::Time)?);
        let scaled = nanos * i128::from(self.rate.num);
        let ticks = (scaled + 999_999_999).div_euclid(1_000_000_000);
        i64::try_from(ticks).map_err(|_| PauseError::Time)
    }

    /// The first slot of the grid at or after `ticks`.
    fn slot_at_or_after(&self, anchor: i64, ticks: i64) -> i64 {
        let step = i64::from(self.rate.den.max(1));
        let ahead = (ticks - anchor).max(0);
        anchor + (ahead + step - 1) / step * step
    }

    /// Start a pause at the first slot at or after `now`.
    ///
    /// # Errors
    ///
    /// [`PauseError::NotStarted`] before the first frame;
    /// [`PauseError::Paused`] when paused already.
    pub fn pause(&self, now: Timestamp) -> Result<(), PauseError> {
        let ticks = self.ticks_ceil(now)?;
        let mut state = self.lock();
        let anchor = state.anchor.ok_or(PauseError::NotStarted)?;
        if state.spans.last().is_some_and(|span| span.end.is_none()) {
            return Err(PauseError::Paused);
        }
        let start = self.slot_at_or_after(anchor, ticks);
        // A pause never starts before the end of the last one.
        let start = start.max(state.spans.last().and_then(|s| s.end).unwrap_or(i64::MIN));
        state.spans.push(Span { start, end: None });
        Ok(())
    }

    /// End the pause at the first slot at or after `now`. A pause that
    /// covered no slot is forgotten.
    ///
    /// # Errors
    ///
    /// [`PauseError::NotPaused`] when not paused.
    pub fn resume(&self, now: Timestamp) -> Result<(), PauseError> {
        let ticks = self.ticks_ceil(now)?;
        let mut state = self.lock();
        let anchor = state.anchor.ok_or(PauseError::NotPaused)?;
        let Some(span) = state.spans.last_mut().filter(|span| span.end.is_none()) else {
            return Err(PauseError::NotPaused);
        };
        let end = self.slot_at_or_after(anchor, ticks);
        if end <= span.start {
            state.spans.pop();
        } else {
            span.end = Some(end);
        }
        Ok(())
    }

    /// Every span cut so far, oldest first.
    #[must_use]
    pub fn spans(&self) -> Vec<PausedSpan> {
        let at = |ticks: i64| Timestamp::new(ticks, self.rate.num);
        self.lock()
            .spans
            .iter()
            .map(|span| PausedSpan {
                start: at(span.start),
                end: span.end.map(at),
            })
            .collect()
    }

    /// Whether a pause is open.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.lock()
            .spans
            .last()
            .is_some_and(|span| span.end.is_none())
    }

    /// Time cut out so far, in nanoseconds; an open pause counts up to
    /// its start.
    #[must_use]
    pub fn cut_nanos(&self) -> i64 {
        let state = self.lock();
        let ticks: i64 = state
            .spans
            .iter()
            .filter_map(|span| span.end.map(|end| end - span.start))
            .sum();
        Timestamp::new(ticks, self.rate.num).as_nanos().unwrap_or(0)
    }

    /// Where a video frame presented at `pts` goes: `None` inside a
    /// pause, its time moved back by the pauses before it otherwise.
    #[must_use]
    pub fn video(&self, pts: Timestamp) -> Option<Timestamp> {
        let Ok(ticks) = self.ticks(pts) else {
            return Some(pts);
        };
        let mut state = self.lock();
        if state.anchor.is_none() {
            state.anchor = Some(ticks);
        }
        if state.spans.is_empty() {
            return Some(pts);
        }
        let mut cut = 0;
        for span in &state.spans {
            if ticks < span.start {
                break;
            }
            match span.end {
                Some(end) if ticks >= end => cut += end - span.start,
                _ => return None,
            }
        }
        if cut == 0 {
            return Some(pts);
        }
        // In the frame's own time base, as the encoder got it.
        Timestamp::new(ticks - cut, self.rate.num)
            .rescale(pts.time_base_hz)
            .ok()
    }

    /// Engine samples at `ticks` of the canvas time base.
    fn samples(&self, ticks: i64) -> i64 {
        Timestamp::new(ticks, self.rate.num)
            .rescale(ENGINE_SAMPLE_RATE)
            .map_or(i64::MAX, |at| at.ticks)
    }

    /// The parts of an audio block of `count` samples starting at engine
    /// sample `start` that the recording keeps, each with where it goes.
    #[must_use]
    pub fn audio(&self, start: i64, count: i64) -> Vec<AudioPiece> {
        let state = self.lock();
        if state.spans.is_empty() {
            return vec![AudioPiece {
                skip: 0,
                take: count,
                start,
            }];
        }
        let spans: Vec<(i64, i64)> = state
            .spans
            .iter()
            .map(|span| {
                (
                    self.samples(span.start),
                    span.end.map_or(i64::MAX, |end| self.samples(end)),
                )
            })
            .collect();
        drop(state);
        let mut pieces = Vec::new();
        let (mut at, stop) = (start, start + count);
        let mut cut = 0;
        for (from, to) in spans {
            if at >= stop {
                break;
            }
            if to <= at {
                cut += to - from;
                continue;
            }
            if from > at {
                let take = from.min(stop) - at;
                pieces.push(AudioPiece {
                    skip: at - start,
                    take,
                    start: at - cut,
                });
            }
            if to == i64::MAX {
                return pieces;
            }
            at = at.max(to);
            cut += to - from;
        }
        if at < stop {
            pieces.push(AudioPiece {
                skip: at - start,
                take: stop - at,
                start: at - cut,
            });
        }
        pieces
    }
}

/// An encode session that drops the frames of a pause and moves the
/// ones after it back, before `inner` sees them.
pub struct PausedSession<S> {
    inner: S,
    timeline: std::sync::Arc<PauseTimeline>,
}

impl<S> PausedSession<S> {
    /// `inner`, fed through `timeline`.
    pub fn new(inner: S, timeline: std::sync::Arc<PauseTimeline>) -> Self {
        Self { inner, timeline }
    }
}

impl<S> std::fmt::Debug for PausedSession<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PausedSession").finish_non_exhaustive()
    }
}

impl<S: EncodeSession<Input = CapturedVideoFrame>> EncodeSession for PausedSession<S> {
    type Input = CapturedVideoFrame;

    fn feed(&mut self, input: &CapturedVideoFrame) -> Result<(), EncoderError> {
        let pts = input.frame.pts();
        match self.timeline.video(pts) {
            // Held back by `holds_back`; fed anyway, it makes no packet.
            None => Ok(()),
            Some(at) if at == pts => self.inner.feed(input),
            Some(at) => {
                let moved = CapturedVideoFrame {
                    frame: input.frame.with_pts(at),
                    source: input.source.clone(),
                    capture_pts: input.capture_pts,
                    dropped_since_last: input.dropped_since_last,
                };
                self.inner.feed(&moved)
            }
        }
    }

    /// A frame inside a pause.
    fn holds_back(&self, input: &CapturedVideoFrame) -> bool {
        self.timeline.video(input.frame.pts()).is_none()
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.drain(out)
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.inner.flush(out)
    }

    /// The time the frame's packet will carry, moved back by the pauses
    /// before it.
    fn input_pts(&self, input: &CapturedVideoFrame) -> Option<Timestamp> {
        let pts = input.frame.pts();
        match self.timeline.video(pts) {
            Some(at) if at == pts => self.inner.input_pts(input),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: FrameRate = FrameRate { num: 30, den: 1 };

    fn at(frame: i64) -> Timestamp {
        Timestamp::new(frame, 30)
    }

    fn ms(millis: i64) -> Timestamp {
        Timestamp::from_nanos(millis * 1_000_000)
    }

    #[test]
    fn a_pause_cuts_whole_slots_and_moves_what_follows_back() {
        let timeline = PauseTimeline::new(RATE);
        assert_eq!(timeline.pause(ms(0)), Err(PauseError::NotStarted));
        // Frames 100 to 109 go through untouched.
        for frame in 100..110 {
            assert_eq!(timeline.video(at(frame)), Some(at(frame)));
        }
        // Pause pressed at 3.34 s: the first slot after is frame 101
        // (3.3667 s); resume at 4.01 s: frame 121 (4.0333 s).
        timeline.pause(ms(3_340)).unwrap();
        assert!(timeline.is_paused());
        assert_eq!(timeline.pause(ms(3_400)), Err(PauseError::Paused));
        assert_eq!(timeline.video(at(101)), None);
        assert_eq!(timeline.video(at(150)), None, "paused: everything after");
        timeline.resume(ms(4_010)).unwrap();
        assert!(!timeline.is_paused());
        assert_eq!(timeline.video(at(100)), Some(at(100)));
        assert_eq!(timeline.video(at(101)), None);
        assert_eq!(timeline.video(at(120)), None);
        assert_eq!(timeline.video(at(121)), Some(at(101)));
        assert_eq!(timeline.video(at(130)), Some(at(110)));
        assert_eq!(timeline.cut_nanos(), 666_666_667);
        assert_eq!(timeline.resume(ms(5_000)), Err(PauseError::NotPaused));

        // A second pause adds its own length.
        timeline.pause(ms(5_000)).unwrap(); // frame 150
        timeline.resume(ms(5_500)).unwrap(); // frame 165
        assert_eq!(timeline.video(at(149)), Some(at(129)));
        assert_eq!(timeline.video(at(165)), Some(at(130)));
    }

    #[test]
    fn audio_is_cut_on_the_same_slots_to_the_sample() {
        let timeline = PauseTimeline::new(RATE);
        // Untouched before any pause.
        assert_eq!(
            timeline.audio(1_000, 480),
            [AudioPiece {
                skip: 0,
                take: 480,
                start: 1_000
            }]
        );
        assert_eq!(timeline.video(at(100)), Some(at(100)));
        timeline.pause(ms(3_340)).unwrap(); // frame 101 = sample 161,600
                                            // A block across the start keeps its head; one inside is gone.
        assert_eq!(
            timeline.audio(161_400, 480),
            [AudioPiece {
                skip: 0,
                take: 200,
                start: 161_400
            }]
        );
        assert_eq!(timeline.audio(170_000, 480), []);
        timeline.resume(ms(4_010)).unwrap(); // frame 121 = sample 193,600
                                             // A block across the end keeps its tail, moved back by 32,000
                                             // samples (20 frames of 1,600), where frame 121's video went.
        assert_eq!(
            timeline.audio(193_400, 480),
            [AudioPiece {
                skip: 200,
                take: 280,
                start: 161_600
            }]
        );
        assert_eq!(
            timeline.audio(200_000, 480),
            [AudioPiece {
                skip: 0,
                take: 480,
                start: 168_000
            }]
        );
        // A block spanning the whole pause keeps both sides, back to
        // back.
        assert_eq!(
            timeline.audio(161_000, 33_000),
            [
                AudioPiece {
                    skip: 0,
                    take: 600,
                    start: 161_000
                },
                AudioPiece {
                    skip: 32_600,
                    take: 400,
                    start: 161_600
                }
            ]
        );
    }

    #[test]
    fn a_resume_in_the_same_slot_cuts_nothing() {
        let timeline = PauseTimeline::new(RATE);
        assert_eq!(timeline.video(at(100)), Some(at(100)));
        timeline.pause(ms(3_340)).unwrap();
        timeline.resume(ms(3_350)).unwrap();
        assert_eq!(timeline.video(at(101)), Some(at(101)));
        assert_eq!(timeline.cut_nanos(), 0);
        assert_eq!(timeline.audio(161_400, 480).len(), 1);
    }

    #[test]
    fn rates_that_are_not_whole_frames_keep_audio_and_video_together() {
        let ntsc = FrameRate {
            num: 30_000,
            den: 1_001,
        };
        let timeline = PauseTimeline::new(ntsc);
        assert!(timeline.video(Timestamp::new(0, 30_000)).is_some());
        timeline.pause(ms(1_000)).unwrap(); // slot 30: tick 30,030
        timeline.resume(ms(2_000)).unwrap(); // slot 60: tick 60,060
        let video = timeline.video(Timestamp::new(60_060, 30_000)).unwrap();
        assert_eq!(video, Timestamp::new(30_030, 30_000));
        // Audio after the pause lands where that frame went, to the
        // sample: 60,060 ticks is 96,096 samples, 30,030 is 48,048.
        assert_eq!(
            timeline.audio(96_096, 480),
            [AudioPiece {
                skip: 0,
                take: 480,
                start: 48_048
            }]
        );
    }
}
