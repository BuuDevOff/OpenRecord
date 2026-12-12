//! Time: timestamps, frame rates and the media clock (ADR-0007).
//!
//! The pipeline measures time in nanoseconds since a single epoch owned
//! by a [`MediaClock`]. Each stream may use its own time base (a video
//! stream at 60 fps naturally counts in 1/60 s ticks, an audio stream in
//! samples); [`Timestamp::rescale`] converts between them exactly with
//! 128-bit arithmetic and rounds to the nearest tick.

use std::fmt;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use crate::MediaError;

/// Time base of the media clock: one tick per nanosecond.
pub const NANOSECOND_TIME_BASE: u32 = 1_000_000_000;

/// A point in media time, counted in ticks of a given time base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Timestamp {
    /// Number of time-base ticks since the media epoch.
    pub ticks: i64,
    /// Time base in Hertz (ticks per second).
    pub time_base_hz: u32,
}

impl Timestamp {
    /// Build a new timestamp.
    #[must_use]
    pub const fn new(ticks: i64, time_base_hz: u32) -> Self {
        Self {
            ticks,
            time_base_hz,
        }
    }

    /// A timestamp `nanos` nanoseconds after the media epoch.
    #[must_use]
    pub const fn from_nanos(nanos: i64) -> Self {
        Self::new(nanos, NANOSECOND_TIME_BASE)
    }

    /// Express this timestamp in `time_base_hz`, rounding to the nearest
    /// tick (ties away from zero).
    pub fn rescale(self, time_base_hz: u32) -> Result<Self, MediaError> {
        if self.time_base_hz == 0 || time_base_hz == 0 {
            return Err(MediaError::InvalidTimeBase);
        }
        if self.time_base_hz == time_base_hz {
            return Ok(self);
        }
        let numerator = i128::from(self.ticks) * i128::from(time_base_hz);
        let denominator = i128::from(self.time_base_hz);
        let half = denominator / 2;
        let rounded = if numerator >= 0 {
            (numerator + half) / denominator
        } else {
            (numerator - half) / denominator
        };
        let ticks = i64::try_from(rounded).map_err(|_| MediaError::TimeBaseOverflow)?;
        Ok(Self::new(ticks, time_base_hz))
    }

    /// Nanoseconds since the media epoch, rounded to the nearest one.
    pub fn as_nanos(self) -> Result<i64, MediaError> {
        self.rescale(NANOSECOND_TIME_BASE).map(|t| t.ticks)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}Hz", self.ticks, self.time_base_hz)
    }
}

/// A frame rate expressed as a rational number (numerator / denominator).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameRate {
    /// Numerator of the frame rate.
    pub num: u32,
    /// Denominator of the frame rate.
    pub den: u32,
}

impl FrameRate {
    /// 24000/1001 (approximately 23.976 frames per second).
    pub const FILM: Self = Self {
        num: 24_000,
        den: 1_001,
    };
    /// 30 frames per second.
    pub const FPS_30: Self = Self { num: 30, den: 1 };
    /// 60 frames per second.
    pub const FPS_60: Self = Self { num: 60, den: 1 };

    /// Whether both terms are non-zero.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.num != 0 && self.den != 0
    }

    /// Whether `self` is strictly faster than `other`, compared exactly.
    #[must_use]
    pub fn exceeds(self, other: Self) -> bool {
        u64::from(self.num) * u64::from(other.den) > u64::from(other.num) * u64::from(self.den)
    }

    /// Presentation timestamp of frame `frame_index`, in the frame rate's
    /// natural time base: the time base is `num` and one frame lasts `den`
    /// ticks, so 24000/1001 stays exact.
    #[must_use]
    pub fn pts(self, frame_index: i64) -> Timestamp {
        Timestamp::new(frame_index * i64::from(self.den), self.num)
    }

    /// Duration of one frame rounded to the nearest nanosecond, or `None`
    /// when the rate is not valid.
    #[must_use]
    pub fn frame_duration(self) -> Option<Duration> {
        if !self.is_valid() {
            return None;
        }
        let nanos = (u64::from(self.den) * u64::from(NANOSECOND_TIME_BASE)
            + u64::from(self.num) / 2)
            / u64::from(self.num);
        Some(Duration::from_nanos(nanos))
    }
}

/// The single source of presentation time for the whole pipeline.
///
/// Capture backends convert their native timestamps (QPC on Windows,
/// `mach_absolute_time` on macOS, `CLOCK_MONOTONIC` on Linux) to this
/// clock so that streams from different devices share one epoch, and the
/// compositor schedules its ticks against it.
pub trait MediaClock: Send + Sync + fmt::Debug {
    /// Current media time, in nanoseconds since the clock's epoch.
    fn now(&self) -> Timestamp;
}

/// Monotonic media clock backed by [`Instant`]. Its epoch is the moment
/// it was created.
#[derive(Debug, Clone, Copy)]
pub struct SystemMediaClock {
    epoch: Instant,
}

impl SystemMediaClock {
    /// Start a clock whose epoch is now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }

    /// The instant that maps to media time zero.
    #[must_use]
    pub fn epoch(&self) -> Instant {
        self.epoch
    }

    /// Convert an [`Instant`] (for example one derived from a backend's
    /// native timestamp) to media time. Instants before the epoch give
    /// negative timestamps.
    #[must_use]
    pub fn timestamp_of(&self, instant: Instant) -> Timestamp {
        let nanos = match instant.checked_duration_since(self.epoch) {
            Some(after) => saturating_nanos(after),
            None => -saturating_nanos(self.epoch.duration_since(instant)),
        };
        Timestamp::from_nanos(nanos)
    }
}

impl Default for SystemMediaClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaClock for SystemMediaClock {
    fn now(&self) -> Timestamp {
        self.timestamp_of(Instant::now())
    }
}

/// Media clock that only moves when told to. Used by tests and by
/// offline processing, where wall-clock time must not leak in.
#[derive(Debug, Default)]
pub struct ManualMediaClock {
    nanos: AtomicI64,
}

impl ManualMediaClock {
    /// A clock at media time zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Move the clock forward by `by`, saturating at the maximum time.
    pub fn advance(&self, by: Duration) {
        let step = saturating_nanos(by);
        self.nanos
            .update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current.saturating_add(step)
            });
    }

    /// Jump to `at`, which may be in any time base.
    pub fn set(&self, at: Timestamp) -> Result<(), MediaError> {
        self.nanos.store(at.as_nanos()?, Ordering::Release);
        Ok(())
    }
}

impl MediaClock for ManualMediaClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_nanos(self.nanos.load(Ordering::Acquire))
    }
}

fn saturating_nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescale_is_exact_when_the_bases_divide() {
        let three_frames = FrameRate::FPS_60.pts(3);
        assert_eq!(
            three_frames.rescale(NANOSECOND_TIME_BASE),
            Ok(Timestamp::from_nanos(50_000_000))
        );
        assert_eq!(
            Timestamp::new(48_000, 48_000).rescale(90_000),
            Ok(Timestamp::new(90_000, 90_000))
        );
    }

    #[test]
    fn rescale_rounds_to_the_nearest_tick_away_from_zero() {
        // One frame at 60 fps is 16 666 666.67 ns.
        assert_eq!(FrameRate::FPS_60.pts(1).as_nanos(), Ok(16_666_667));
        assert_eq!(Timestamp::new(-1, 60).as_nanos(), Ok(-16_666_667));
        // Exactly half a tick rounds away from zero.
        assert_eq!(Timestamp::new(1, 2).rescale(1), Ok(Timestamp::new(1, 1)));
        assert_eq!(Timestamp::new(-1, 2).rescale(1), Ok(Timestamp::new(-1, 1)));
    }

    #[test]
    fn rescale_keeps_film_rates_exact() {
        let frame = FrameRate::FILM.pts(24_000);
        // 24 000 frames at 24000/1001 fps last exactly 1001 seconds.
        assert_eq!(frame.rescale(1), Ok(Timestamp::new(1_001, 1)));
    }

    #[test]
    fn rescale_rejects_zero_time_bases_and_overflow() {
        assert_eq!(
            Timestamp::new(1, 0).rescale(60),
            Err(MediaError::InvalidTimeBase)
        );
        assert_eq!(
            Timestamp::new(1, 60).rescale(0),
            Err(MediaError::InvalidTimeBase)
        );
        assert_eq!(
            Timestamp::new(i64::MAX, 1).rescale(NANOSECOND_TIME_BASE),
            Err(MediaError::TimeBaseOverflow)
        );
    }

    #[test]
    fn frame_rate_helpers() {
        assert_eq!(
            FrameRate::FPS_60.frame_duration(),
            Some(Duration::from_nanos(16_666_667))
        );
        assert_eq!(
            FrameRate::FILM.frame_duration(),
            Some(Duration::from_nanos(41_708_333))
        );
        assert_eq!(FrameRate { num: 0, den: 1 }.frame_duration(), None);
        assert!(FrameRate { num: 120, den: 1 }.exceeds(FrameRate::FPS_60));
        assert!(!FrameRate::FPS_60.exceeds(FrameRate::FPS_60));
        assert!(!FrameRate::FILM.exceeds(FrameRate::FPS_30));
        assert_eq!(FrameRate::FILM.pts(3), Timestamp::new(3_003, 24_000));
    }

    #[test]
    fn system_clock_is_monotonic_and_maps_instants_around_its_epoch() {
        let clock = SystemMediaClock::new();
        let first = clock.now();
        let second = clock.now();
        assert_eq!(first.time_base_hz, NANOSECOND_TIME_BASE);
        assert!(second.ticks >= first.ticks);

        let later = clock.epoch() + Duration::from_millis(5);
        assert_eq!(clock.timestamp_of(later), Timestamp::from_nanos(5_000_000));
        if let Some(earlier) = clock.epoch().checked_sub(Duration::from_millis(2)) {
            assert_eq!(
                clock.timestamp_of(earlier),
                Timestamp::from_nanos(-2_000_000)
            );
        }
    }

    #[test]
    fn manual_clock_moves_only_when_told() {
        let clock = ManualMediaClock::new();
        assert_eq!(clock.now(), Timestamp::from_nanos(0));
        clock.advance(Duration::from_millis(16));
        assert_eq!(clock.now(), Timestamp::from_nanos(16_000_000));
        clock.set(FrameRate::FPS_60.pts(120)).unwrap();
        assert_eq!(clock.now(), Timestamp::from_nanos(2_000_000_000));
        clock.set(Timestamp::new(i64::MAX, 1)).unwrap_err();
    }
}
