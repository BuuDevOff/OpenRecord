//! Exact time in one common unit for every track of a layout.
//!
//! A unit is `1 / hz` seconds, where `hz` is the least common multiple of
//! every time base and every frame-duration denominator of the layout, so
//! a stored tick and a frame duration of any track are whole numbers of
//! units. Shifts kept in units never round, so nothing accumulates.

use super::packet::{TimelineLayout, TrackTiming};
use super::TimelineError;

/// Largest unit rate accepted: leaves room to add a few timestamps of 63
/// bits scaled by the rate inside an `i128`.
const MAX_UNIT_HZ: i128 = 1 << 62;

/// One track's ticks and frame duration, in units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TrackUnits {
    /// Units in one tick of the track's time base.
    pub per_tick: i128,
    /// Units in one frame of the track.
    pub frame: i128,
}

impl TrackUnits {
    /// `ticks` of this track, in units. Cannot overflow: 63 bits of ticks
    /// times at most 62 bits of units per tick.
    pub fn of_ticks(self, ticks: i64) -> i128 {
        i128::from(ticks) * self.per_tick
    }

    /// `ticks + floor(shift / per_tick)`: a stored timestamp moved by an
    /// exact shift, rounded down to a tick of the track.
    pub fn shifted(self, ticks: i64, shift: i128) -> Result<i64, TimelineError> {
        let moved = i128::from(ticks)
            .checked_add(shift.div_euclid(self.per_tick))
            .ok_or(TimelineError::Overflow)?;
        i64::try_from(moved).map_err(|_| TimelineError::Overflow)
    }
}

/// The common unit of a layout and each track's place in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Units {
    /// Units per second.
    pub hz: i128,
    /// The video track.
    pub video: TrackUnits,
    /// Each audio track, by index.
    pub audio: Vec<TrackUnits>,
}

impl Units {
    /// The units of `layout`, or [`TimelineError::UnitOverflow`] when its
    /// time bases share too few factors to fit one exact unit.
    pub fn of(layout: &TimelineLayout) -> Result<Self, TimelineError> {
        let mut hz: i128 = 1;
        for timing in std::iter::once(&layout.video).chain(&layout.audio) {
            hz = lcm(hz, i128::from(timing.time_base_hz()))?;
            hz = lcm(hz, i128::from(timing.frame_den()))?;
        }
        let track = |timing: &TrackTiming| TrackUnits {
            per_tick: hz / i128::from(timing.time_base_hz()),
            frame: hz / i128::from(timing.frame_den()) * i128::from(timing.frame_num()),
        };
        Ok(Self {
            hz,
            video: track(&layout.video),
            audio: layout.audio.iter().map(track).collect(),
        })
    }
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn lcm(a: i128, b: i128) -> Result<i128, TimelineError> {
    let value = a / gcd(a, b) * b;
    if value > MAX_UNIT_HZ {
        return Err(TimelineError::UnitOverflow);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::FrameRate;

    use super::*;

    #[test]
    fn units_hold_every_tick_and_frame_exactly() {
        let layout = TimelineLayout {
            epoch: 1,
            video: TrackTiming::video(
                1_000_000_000,
                FrameRate {
                    num: 60_000,
                    den: 1_001,
                },
            )
            .unwrap(),
            audio: vec![
                TrackTiming::aac(48_000, 48_000).unwrap(),
                TrackTiming::aac(44_100, 44_100).unwrap(),
            ],
        };
        let units = Units::of(&layout).unwrap();
        // 2^9 * 3^2 * 5^9 * 7^2: nanoseconds, 60000, 48000 and 44100.
        assert_eq!(units.hz, 441_000_000_000);
        assert_eq!(units.video.per_tick, 441);
        assert_eq!(units.video.frame, 441_000_000_000 / 60_000 * 1_001);
        assert_eq!(units.audio[0].frame, 441_000_000_000 / 48_000 * 1_024);
        assert_eq!(units.audio[1].per_tick, 10_000_000);
    }

    #[test]
    fn coprime_time_bases_too_large_for_one_unit_are_refused() {
        let layout = TimelineLayout {
            epoch: 1,
            video: TrackTiming::new(4_294_967_291, 1, 2).unwrap(),
            audio: vec![TrackTiming::new(4_294_967_279, 1, 3).unwrap()],
        };
        assert_eq!(Units::of(&layout), Err(TimelineError::UnitOverflow));
    }

    #[test]
    fn shifted_rounds_down_and_reports_overflow() {
        let track = TrackUnits {
            per_tick: 10,
            frame: 100,
        };
        assert_eq!(track.shifted(5, 19), Ok(6));
        assert_eq!(track.shifted(5, -1), Ok(4));
        assert_eq!(track.shifted(i64::MAX, 10), Err(TimelineError::Overflow));
        assert_eq!(track.of_ticks(-3), -30);
    }
}
