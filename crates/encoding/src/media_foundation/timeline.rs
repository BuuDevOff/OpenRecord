//! Presentation and decoding timestamps of the packets an encoder MFT
//! returns (ADR-0237).
//!
//! Media Foundation counts time in 100-nanosecond units. Each frame goes
//! in at its own time rounded to that unit. An MFT may move every output
//! time by the same amount: the Microsoft H.264 encoder adds one frame
//! duration when it makes B-frames. The first packet is always the first
//! frame fed, so it gives that shift; every later packet is matched to
//! the frame in flight nearest its time minus the shift, less than half a
//! frame away, and gets that frame's own [`Timestamp`], in any time base.
//! With B-frames, packets come out in decode order; the decoding time of
//! the i-th packet is the presentation time of the frame fed `b_frames`
//! places before the i-th, and the first packets, which have no such
//! frame, count whole frame durations back from the first one, as for
//! NVENC (ADR-0018). Decoding times so increase and never pass the
//! presentation time, even where a stall left frames out.

use std::collections::VecDeque;

use openrecord_media_core::{FrameRate, Timestamp};

/// 100-nanosecond units per second.
pub const HNS_PER_SECOND: u32 = 10_000_000;

/// Why a packet's timestamps could not be found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimelineError {
    /// A frame's time does not fit Media Foundation's 64-bit time.
    OutOfRange(Timestamp),
    /// Two frames in flight at the same 100 ns time.
    SameTime(i64),
    /// A packet at a time no frame in flight has.
    UnknownTime(i64),
}

impl std::fmt::Display for TimelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfRange(pts) => write!(f, "the frame time {pts} is out of range"),
            Self::SameTime(hns) => {
                write!(f, "two frames in flight at the same time ({hns} x 100 ns)")
            }
            Self::UnknownTime(hns) => write!(
                f,
                "a packet at {hns} x 100 ns, which no frame in flight has"
            ),
        }
    }
}

impl std::error::Error for TimelineError {}

/// Timestamps of the frames in flight.
#[derive(Debug, Clone)]
pub struct Timeline {
    frame_rate: FrameRate,
    reorder_frames: u32,
    /// Frames fed and not yet out: their 100 ns time and own timestamp.
    in_flight: VecDeque<(i64, Timestamp)>,
    /// Decoding times of the packets to come: one per B-frame counted back
    /// from the first frame, then the presentation times in the order fed.
    /// `None` is out of range.
    decode_order: VecDeque<Option<Timestamp>>,
    /// What the MFT adds to every time, read from the first packet.
    shift: Option<i64>,
}

impl Timeline {
    /// A timeline for frames at `frame_rate` with `reorder_frames`
    /// B-frames.
    #[must_use]
    pub fn new(frame_rate: FrameRate, reorder_frames: u32) -> Self {
        Self {
            frame_rate,
            reorder_frames,
            in_flight: VecDeque::with_capacity(16),
            decode_order: VecDeque::with_capacity(16),
            shift: None,
        }
    }

    /// The 100 ns time and duration a frame at `pts` goes in with.
    ///
    /// # Errors
    ///
    /// [`TimelineError::OutOfRange`] when the time does not fit, and
    /// [`TimelineError::SameTime`] when a frame in flight has the same.
    pub fn submit(&mut self, pts: Timestamp) -> Result<(i64, i64), TimelineError> {
        let time = pts
            .rescale(HNS_PER_SECOND)
            .map_err(|_| TimelineError::OutOfRange(pts))?
            .ticks;
        if self.in_flight.iter().any(|&(at, _)| at == time) {
            return Err(TimelineError::SameTime(time));
        }
        if self.decode_order.is_empty() && self.shift.is_none() {
            for frames in (1..=self.reorder_frames).rev() {
                let before = self.minus_frames(pts, frames);
                self.decode_order.push_back(before);
            }
        }
        self.in_flight.push_back((time, pts));
        self.decode_order.push_back(Some(pts));
        Ok((time, self.frame_hns()))
    }

    /// Forget the newest frame, which the MFT did not take.
    pub fn cancel_last(&mut self) {
        self.in_flight.pop_back();
        self.decode_order.pop_back();
        if self.in_flight.is_empty() && self.shift.is_none() {
            self.decode_order.clear();
        }
    }

    /// One frame's duration in 100 ns units, at least 1.
    #[must_use]
    pub fn frame_hns(&self) -> i64 {
        let num = i64::from(self.frame_rate.num.max(1));
        let den = i64::from(self.frame_rate.den.max(1));
        (i64::from(HNS_PER_SECOND) * den / num).max(1)
    }

    /// The presentation and decoding timestamps of the packet the MFT
    /// stamped `time`.
    ///
    /// # Errors
    ///
    /// [`TimelineError::UnknownTime`] when no frame in flight has `time`.
    pub fn packet(&mut self, time: i64) -> Result<(Timestamp, Timestamp), TimelineError> {
        let first = self
            .in_flight
            .front()
            .map(|&(at, _)| at)
            .ok_or(TimelineError::UnknownTime(time))?;
        let shift = *self.shift.get_or_insert(time - first);
        let target = time - shift;
        let tolerance = self.frame_hns() / 2;
        let index = self
            .in_flight
            .iter()
            .enumerate()
            .map(|(index, &(at, _))| (index, at.abs_diff(target)))
            .filter(|&(_, distance)| distance < tolerance.unsigned_abs())
            .min_by_key(|&(_, distance)| distance)
            .map(|(index, _)| index)
            .ok_or(TimelineError::UnknownTime(time))?;
        let (_, pts) = self
            .in_flight
            .remove(index)
            .ok_or(TimelineError::UnknownTime(time))?;
        let dts = self.decode_order.pop_front().unwrap_or(Some(pts));
        Ok((pts, dts.ok_or(TimelineError::OutOfRange(pts))?))
    }

    /// Frames fed whose packet has not come out.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// `pts` minus the duration of `frames` frames, in `pts`'s time base,
    /// rounded to the nearest tick.
    fn minus_frames(&self, pts: Timestamp, frames: u32) -> Option<Timestamp> {
        let num = i128::from(self.frame_rate.num.max(1));
        let den = i128::from(self.frame_rate.den.max(1));
        let delay = (i128::from(pts.time_base_hz) * den * i128::from(frames) + num / 2) / num;
        let ticks = i64::try_from(i128::from(pts.ticks) - delay).ok()?;
        Some(Timestamp::new(ticks, pts.time_base_hz))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::NANOSECOND_TIME_BASE;

    use super::*;

    #[test]
    fn frames_keep_their_own_timestamps_in_any_time_base() {
        let mut timeline = Timeline::new(FrameRate::FPS_60, 0);
        let first = Timestamp::new(90_000, 90_000);
        let second = Timestamp::new(91_500, 90_000);
        assert_eq!(timeline.submit(first).unwrap(), (10_000_000, 166_666));
        let (time, _) = timeline.submit(second).unwrap();
        assert_eq!(time, 10_166_667);
        assert_eq!(timeline.packet(10_000_000).unwrap(), (first, first));
        assert_eq!(timeline.packet(time).unwrap(), (second, second));
        assert_eq!(timeline.in_flight(), 0);
        assert_eq!(timeline.packet(time), Err(TimelineError::UnknownTime(time)));
    }

    #[test]
    fn b_frames_come_out_in_decode_order_with_earlier_decoding_times() {
        let mut timeline = Timeline::new(FrameRate::FPS_30, 2);
        let frame = |index: i64| Timestamp::from_nanos(1_000_000_000 + index * 33_333_333);
        let times: Vec<i64> = (0..4)
            .map(|index| timeline.submit(frame(index)).unwrap().0)
            .collect();
        // Decode order I0 P3 B1 B2.
        let order: [usize; 4] = [0, 3, 1, 2];
        let mut previous_dts = i64::MIN;
        for (packet, &index) in order.iter().enumerate() {
            let (pts, dts) = timeline.packet(times[index]).unwrap();
            assert_eq!(pts, frame(i64::try_from(index).unwrap()));
            let fed = frame(i64::try_from(packet).unwrap());
            assert_eq!(dts.time_base_hz, NANOSECOND_TIME_BASE);
            // Two frames before it, to the nanosecond a frame rounds to.
            assert!(dts.ticks.abs_diff(fed.ticks - 66_666_667) <= 1, "{dts}");
            assert!(dts.ticks <= pts.ticks, "decoded before shown");
            assert!(dts.ticks > previous_dts, "decoding times increase");
            previous_dts = dts.ticks;
        }
    }

    /// A stall left the frames 3 to 5 out: P6 is decoded before B1 and B2.
    #[test]
    fn frames_left_out_keep_decoding_times_increasing_and_before_shown() {
        let mut timeline = Timeline::new(FrameRate::FPS_30, 2);
        let slots = [0_i64, 1, 2, 6, 7, 8, 9];
        let times = slots.map(|slot| {
            let pts = Timestamp::from_nanos(slot * 33_333_333);
            timeline.submit(pts).unwrap().0
        });
        let mut previous_dts = i64::MIN;
        for index in [0_usize, 3, 1, 2, 6, 4, 5] {
            let (pts, dts) = timeline.packet(times[index]).unwrap();
            assert!(dts.ticks <= pts.ticks, "{dts} after {pts}");
            assert!(dts.ticks > previous_dts, "{dts} does not increase");
            previous_dts = dts.ticks;
        }
    }

    /// The Microsoft H.264 encoder with B-frames: every time one frame
    /// later, and a unit off where the frame's time was rounded up.
    #[test]
    fn a_constant_shift_of_every_output_time_is_taken_off() {
        let mut timeline = Timeline::new(FrameRate::FPS_30, 2);
        let frame = |index: i64| Timestamp::new(180_000 + index * 3_000, 90_000);
        let times: Vec<i64> = (0..7)
            .map(|index| timeline.submit(frame(index)).unwrap().0)
            .collect();
        assert_eq!(times[1], 20_333_333);
        assert_eq!(times[2], 20_666_667);
        // Decode order I0 P3 B1 B2 P6 B4 B5, each stamped its time plus
        // 333 333 units; B1 at 20 666 666 is the frame at 20 333 333,
        // not the one at 20 666 667.
        for index in [0_usize, 3, 1, 2, 6, 4, 5] {
            let stamped = 20_000_000 + i64::try_from(index).unwrap() * 333_333 + 333_333;
            let (pts, dts) = timeline.packet(stamped).unwrap();
            assert_eq!(pts, frame(i64::try_from(index).unwrap()), "frame {index}");
            assert!(dts.ticks <= pts.ticks);
        }
        assert_eq!(timeline.in_flight(), 0);
    }

    #[test]
    fn a_refused_frame_is_forgotten_and_equal_times_are_refused() {
        let mut timeline = Timeline::new(FrameRate::FPS_60, 0);
        let pts = Timestamp::new(1, 60);
        timeline.submit(pts).unwrap();
        assert_eq!(timeline.submit(pts), Err(TimelineError::SameTime(166_667)));
        timeline.cancel_last();
        assert_eq!(timeline.in_flight(), 0);
        assert!(timeline.submit(pts).is_ok());
        let huge = Timestamp::new(i64::MAX, 1);
        assert_eq!(timeline.submit(huge), Err(TimelineError::OutOfRange(huge)));
    }
}
