//! Time: timestamps and frame rates.

use std::fmt;

/// A monotonic timestamp in a given time base.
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
}
