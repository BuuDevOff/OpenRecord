//! Presentation and decoding timestamps of the packets NVENC returns
//! (ADR-0018).
//!
//! NVENC carries one 64-bit `inputTimeStamp` per picture through to the
//! packet's `outputTimeStamp`. The session stores the submission index
//! there and keeps the frames' own [`Timestamp`]s here, so any time base
//! survives. With B-frames, packets come out in decode order, each at most
//! `max_b_frames` places before the frame it shows; the decoding time of
//! the i-th packet is therefore the presentation time of the frame
//! submitted `max_b_frames` places before the i-th, and the first packets,
//! which have no such frame, count whole frame durations back from the
//! first one. For frames at a constant rate that is the i-th frame's time
//! minus the reorder delay, `max_b_frames` frame durations. Where frames
//! are missing (a stall leaves canvas slots empty) decoding times still
//! increase and never pass the presentation time.
//!
//! A handful of pictures are in flight at once (one per bitstream
//! buffer), so both lists are small vectors sized up front: submitting a
//! picture and reading its packet allocate nothing.

use std::collections::VecDeque;

use openrecord_media_core::{FrameRate, Timestamp};

/// Pictures in flight the lists hold before they grow; the encoder keeps
/// at most `1 + B-frames + 2` (seven).
pub const IN_FLIGHT_CAPACITY: usize = 16;

/// Why a packet's timestamps could not be found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineError {
    /// The packet names a picture that was never submitted, or whose packet
    /// already came out.
    UnknownPicture(u64),
    /// More packets than submitted pictures.
    NoPendingPicture,
    /// The decoding time, the presentation time minus the reorder delay,
    /// does not fit in 64-bit ticks.
    OutOfRange(Timestamp),
}

impl std::fmt::Display for TimelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownPicture(index) => {
                write!(f, "a packet for picture {index}, which is not in flight")
            }
            Self::NoPendingPicture => f.write_str("more packets than submitted pictures"),
            Self::OutOfRange(pts) => write!(
                f,
                "a frame at {pts} is too close to the start of time for its decoding time"
            ),
        }
    }
}

impl std::error::Error for TimelineError {}

/// Timestamps of the pictures in flight.
#[derive(Debug, Clone)]
pub struct Timeline {
    frame_rate: FrameRate,
    reorder_frames: u32,
    next_index: u64,
    /// `(submission index, presentation time)` of each picture whose
    /// packet has not come out, in no particular order.
    presentation: Vec<(u64, Timestamp)>,
    /// Decoding times of the packets to come: one per B-frame counted back
    /// from the first picture, then the presentation times in submission
    /// order. `None` does not fit in 64-bit ticks.
    decode_order: VecDeque<Option<Timestamp>>,
}

impl Timeline {
    /// A timeline for frames at `frame_rate`, reordered by up to
    /// `b_frames` B-frames, with room for [`IN_FLIGHT_CAPACITY`] pictures
    /// in flight before its lists grow.
    #[must_use]
    pub fn new(frame_rate: FrameRate, b_frames: u8) -> Self {
        Self {
            frame_rate,
            reorder_frames: u32::from(b_frames),
            next_index: 0,
            presentation: Vec::with_capacity(IN_FLIGHT_CAPACITY),
            decode_order: VecDeque::with_capacity(IN_FLIGHT_CAPACITY + usize::from(b_frames)),
        }
    }

    /// Remove and return the presentation time of picture `index`.
    fn take(&mut self, index: u64) -> Option<Timestamp> {
        let position = self
            .presentation
            .iter()
            .position(|(known, _)| *known == index)?;
        Some(self.presentation.swap_remove(position).1)
    }

    /// [`TimelineError::OutOfRange`] when a frame at `pts` would get a
    /// decoding time that cannot be represented. Check before
    /// [`submit`](Self::submit): no decoding time is earlier than a
    /// submitted presentation time minus the delay.
    pub fn check(&self, pts: Timestamp) -> Result<(), TimelineError> {
        self.minus_frames(pts, self.reorder_frames)
            .map(|_| ())
            .ok_or(TimelineError::OutOfRange(pts))
    }

    /// Record a picture presented at `pts`; returns the index to store in
    /// its `inputTimeStamp`.
    pub fn submit(&mut self, pts: Timestamp) -> u64 {
        let index = self.next_index;
        self.next_index += 1;
        self.presentation.push((index, pts));
        if index == 0 {
            for frames in (1..=self.reorder_frames).rev() {
                let before = self.minus_frames(pts, frames);
                self.decode_order.push_back(before);
            }
        }
        self.decode_order.push_back(Some(pts));
        index
    }

    /// Forget the picture last submitted, when the driver refused it.
    pub fn cancel(&mut self, index: u64) {
        if index + 1 == self.next_index && self.take(index).is_some() {
            self.decode_order.pop_back();
            if index == 0 {
                self.decode_order.clear();
            }
            self.next_index = index;
        }
    }

    /// Pictures submitted whose packet has not come out.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.presentation.len()
    }

    /// `(pts, dts)` of the next packet in decode order, which carries
    /// `output_timestamp`.
    pub fn packet(
        &mut self,
        output_timestamp: u64,
    ) -> Result<(Timestamp, Timestamp), TimelineError> {
        let pts = self
            .take(output_timestamp)
            .ok_or(TimelineError::UnknownPicture(output_timestamp))?;
        let Some(dts) = self.decode_order.pop_front() else {
            // Keep the state consistent: the picture is gone either way.
            return Err(TimelineError::NoPendingPicture);
        };
        let dts = dts.ok_or(TimelineError::OutOfRange(pts))?;
        Ok((pts, dts))
    }

    /// `at` minus the duration of `frames` frames, in the time base of
    /// `at`, rounded to the nearest tick; `None` when that leaves 64-bit
    /// ticks.
    fn minus_frames(&self, at: Timestamp, frames: u32) -> Option<Timestamp> {
        if frames == 0 || !self.frame_rate.is_valid() {
            return Some(at);
        }
        let numerator =
            i128::from(frames) * i128::from(self.frame_rate.den) * i128::from(at.time_base_hz);
        let denominator = i128::from(self.frame_rate.num);
        let delay = (numerator + denominator / 2) / denominator;
        let ticks = i128::from(at.ticks) - delay;
        let ticks = i64::try_from(ticks).ok()?;
        Some(Timestamp::new(ticks, at.time_base_hz))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decode order of an IPBB GOP with two B-frames, as display indices:
    /// each P picture comes out before the B pictures that precede it.
    const DECODE_ORDER: [u64; 10] = [0, 3, 1, 2, 6, 4, 5, 9, 7, 8];

    #[test]
    fn a_decoding_time_before_i64_min_is_refused() {
        let rate = FrameRate::FPS_30;
        let mut timeline = Timeline::new(rate, 2);
        let early = Timestamp::new(i64::MIN + 1, 30);
        assert_eq!(timeline.check(early), Err(TimelineError::OutOfRange(early)));
        assert_eq!(timeline.check(rate.pts(0)), Ok(()));
        // Without B-frames the decoding time is the presentation time.
        assert_eq!(Timeline::new(rate, 0).check(early), Ok(()));
        // Had it been submitted anyway, its packet says so instead of
        // carrying a saturated time.
        let index = timeline.submit(early);
        assert_eq!(
            timeline.packet(index),
            Err(TimelineError::OutOfRange(early))
        );
    }

    #[test]
    fn without_b_frames_dts_equals_pts() {
        let rate = FrameRate::FPS_30;
        let mut timeline = Timeline::new(rate, 0);
        for index in 0..5 {
            assert_eq!(
                timeline.submit(rate.pts(index)),
                u64::try_from(index).unwrap()
            );
        }
        assert_eq!(timeline.in_flight(), 5);
        for index in 0..5 {
            let (pts, dts) = timeline.packet(u64::try_from(index).unwrap()).unwrap();
            assert_eq!(pts, rate.pts(index));
            assert_eq!(dts, pts);
        }
        assert_eq!(timeline.in_flight(), 0);
    }

    #[test]
    fn with_two_b_frames_dts_increases_and_never_passes_pts() {
        let rate = FrameRate::FPS_30;
        let mut timeline = Timeline::new(rate, 2);
        for index in 0..10 {
            timeline.submit(rate.pts(index));
        }
        let mut last_dts = None;
        let mut seen = Vec::new();
        for picture in DECODE_ORDER {
            let (pts, dts) = timeline.packet(picture).unwrap();
            assert_eq!(pts, rate.pts(i64::try_from(picture).unwrap()));
            assert!(dts.ticks <= pts.ticks, "dts {dts} after pts {pts}");
            if let Some(last) = last_dts {
                assert!(dts.ticks > last, "dts {dts} does not increase");
            }
            last_dts = Some(dts.ticks);
            seen.push(dts.ticks);
        }
        // pts of the i-th submitted frame minus two frames (one tick each).
        assert_eq!(seen, (-2..8).collect::<Vec<i64>>());
    }

    /// A stall leaves canvas slots empty: the frames around the hole are
    /// further apart than one frame.
    #[test]
    fn missing_frames_keep_dts_increasing_and_never_past_pts() {
        let rate = FrameRate::FPS_30;
        for b_frames in 1..=7_u8 {
            let group = u64::from(b_frames) + 1;
            for hole_before in 1..=2 * group {
                let mut timeline = Timeline::new(rate, b_frames);
                for index in 0..=3 * group {
                    let lost = if index >= hole_before { 40 } else { 0 };
                    timeline.submit(rate.pts(i64::try_from(index + lost).unwrap()));
                }
                // The first picture, then each P before its B pictures.
                let mut order = vec![0];
                for last in (1..=3).map(|nth| nth * group) {
                    order.push(last);
                    order.extend(last - group + 1..last);
                }
                let mut last_dts = i64::MIN;
                for picture in order {
                    let (pts, dts) = timeline.packet(picture).unwrap();
                    let context = format!("{b_frames} B, hole before {hole_before}, {picture}");
                    assert!(dts.ticks <= pts.ticks, "{dts} after {pts}: {context}");
                    assert!(dts.ticks > last_dts, "{dts} does not increase: {context}");
                    last_dts = dts.ticks;
                }
            }
        }
    }

    #[test]
    fn a_first_picture_refused_with_b_frames_leaves_no_decoding_time() {
        let rate = FrameRate::FPS_30;
        let mut timeline = Timeline::new(rate, 2);
        let refused = timeline.submit(rate.pts(0));
        timeline.cancel(refused);
        let first = timeline.submit(rate.pts(50));
        assert_eq!(timeline.packet(first), Ok((rate.pts(50), rate.pts(48))));
    }

    #[test]
    fn the_delay_is_expressed_in_the_frames_own_time_base() {
        let rate = FrameRate::FILM;
        let mut timeline = Timeline::new(rate, 1);
        // 24000/1001 fps in nanoseconds: one frame is 41 708 333.3 ns.
        timeline.submit(Timestamp::from_nanos(1_000_000_000));
        let (pts, dts) = timeline.packet(0).unwrap();
        assert_eq!(pts, Timestamp::from_nanos(1_000_000_000));
        assert_eq!(dts, Timestamp::from_nanos(1_000_000_000 - 41_708_333));
        // In the rate's own time base the delay is exactly den ticks.
        let mut timeline = Timeline::new(rate, 1);
        timeline.submit(rate.pts(10));
        let (_, dts) = timeline.packet(0).unwrap();
        assert_eq!(dts, rate.pts(9));
    }

    #[test]
    fn pictures_in_flight_fit_in_the_lists_sized_up_front() {
        let rate = FrameRate::FPS_60;
        let mut timeline = Timeline::new(rate, 2);
        let capacity = (
            timeline.presentation.capacity(),
            timeline.decode_order.capacity(),
        );
        for round in 0..100_i64 {
            for index in 0..7 {
                timeline.submit(rate.pts(round * 7 + index));
            }
            for index in [0, 3, 1, 2, 6, 4, 5] {
                let picture = u64::try_from(round * 7 + index).unwrap();
                let (pts, _) = timeline.packet(picture).unwrap();
                assert_eq!(pts, rate.pts(round * 7 + index));
            }
        }
        assert_eq!(timeline.in_flight(), 0);
        assert_eq!(
            (
                timeline.presentation.capacity(),
                timeline.decode_order.capacity()
            ),
            capacity
        );
    }

    #[test]
    fn unknown_packets_are_reported_and_refused_pictures_forgotten() {
        let rate = FrameRate::FPS_60;
        let mut timeline = Timeline::new(rate, 0);
        assert_eq!(timeline.packet(0), Err(TimelineError::UnknownPicture(0)));
        let first = timeline.submit(rate.pts(0));
        let second = timeline.submit(rate.pts(1));
        timeline.cancel(first); // not the last one: kept
        assert_eq!(timeline.in_flight(), 2);
        timeline.cancel(second);
        assert_eq!(timeline.in_flight(), 1);
        assert_eq!(timeline.submit(rate.pts(1)), second, "the index is reused");
        assert!(timeline.packet(first).is_ok());
        assert!(timeline.packet(first).is_err());
    }
}
