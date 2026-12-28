//! Core Audio's host times on the media clock (macOS).
//!
//! A packet's time is a value of `mach_absolute_time`, which `Instant`,
//! and so `SystemMediaClock`, reads too on macOS: the offset between the
//! two is measured once per stream and does not drift.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use objc2_core_audio::{
    AudioConvertHostTimeToNanos, AudioConvertNanosToHostTime, AudioGetCurrentHostTime,
};
use openrecord_media_core::MediaClock;

/// A host time in nanoseconds.
fn nanos(host: u64) -> i64 {
    // SAFETY: arithmetic on a number.
    i64::try_from(unsafe { AudioConvertHostTimeToNanos(host) }).unwrap_or(i64::MAX)
}

/// `nanos` nanoseconds as a length of host time.
pub fn host_ticks(nanos: u64) -> u64 {
    // SAFETY: arithmetic on a number.
    unsafe { AudioConvertNanosToHostTime(nanos) }
}

fn now_ns() -> i64 {
    // SAFETY: reads the clock.
    nanos(unsafe { AudioGetCurrentHostTime() })
}

/// Offset from host time to media time.
#[derive(Debug, Clone, Copy)]
pub struct ClockMap {
    offset_ns: i64,
}

impl ClockMap {
    /// Measure the offset against `clock`: a read of it between two of
    /// the host time, the tightest of a few.
    pub fn measure(clock: &dyn MediaClock) -> Self {
        let offset_ns = (0..5)
            .map(|_| {
                let before = now_ns();
                let media = clock.now().as_nanos().unwrap_or(0);
                let width = now_ns() - before;
                (width, media - (before + width / 2))
            })
            .min_by_key(|(width, _)| *width)
            .map_or(0, |(_, offset)| offset);
        Self { offset_ns }
    }

    /// Media time of the host time `host`. Real time.
    pub fn media_ns(self, host: u64) -> i64 {
        nanos(host).saturating_add(self.offset_ns)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::SystemMediaClock;

    use super::*;

    #[test]
    fn the_system_media_clock_maps_onto_host_time() {
        let clock = SystemMediaClock::new();
        let map = ClockMap::measure(&clock);
        // SAFETY: reads the clock.
        let host = unsafe { AudioGetCurrentHostTime() };
        let media = clock.now().as_nanos().unwrap();
        assert!((map.media_ns(host) - media).abs() < 1_000_000);
        assert!((nanos(host_ticks(10_000_000)) - 10_000_000).abs() < 100);
    }
}
