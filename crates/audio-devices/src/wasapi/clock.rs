//! Mapping WASAPI's performance-counter timestamps to the media clock.
//!
//! `IAudioCaptureClient::GetBuffer` reports the performance counter
//! value, converted to 100-nanosecond units, at which the device
//! recorded the first frame of a packet. The media clock (ADR-0007) has
//! its own epoch, so the device thread measures the offset between the
//! two once, bracketing a media-clock read between two counter reads and
//! keeping the tightest of a few tries:
//! `media_ns = qpc_100ns × 100 + offset`. `SystemMediaClock` is backed by
//! `Instant`, itself the performance counter on Windows, so the offset
//! does not drift.

use std::sync::OnceLock;

use ::windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use openrecord_media_core::MediaClock;

fn frequency() -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    *FREQUENCY.get_or_init(|| {
        let mut frequency = 0_i64;
        // SAFETY: valid out pointer. The call cannot fail on Windows XP
        // and later; a zero result is replaced below.
        let _ = unsafe { QueryPerformanceFrequency(&raw mut frequency) };
        frequency.max(1)
    })
}

/// Current performance counter, in nanoseconds.
pub(crate) fn qpc_now_ns() -> i64 {
    let mut counter = 0_i64;
    // SAFETY: valid out pointer; cannot fail on Windows XP and later.
    let _ = unsafe { QueryPerformanceCounter(&raw mut counter) };
    let ns = i128::from(counter) * 1_000_000_000 / i128::from(frequency());
    i64::try_from(ns).unwrap_or(i64::MAX)
}

/// Offset from performance-counter time to media time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClockMap {
    offset_ns: i64,
}

impl ClockMap {
    /// Measure the offset against `clock`.
    pub(crate) fn measure(clock: &dyn MediaClock) -> Self {
        let mut best: Option<(i64, i64)> = None;
        for _ in 0..5 {
            let before = qpc_now_ns();
            let media = clock.now().as_nanos().unwrap_or(0);
            let after = qpc_now_ns();
            let width = after - before;
            let offset = media - (before + width / 2);
            if best.is_none_or(|(w, _)| width < w) {
                best = Some((width, offset));
            }
        }
        Self {
            offset_ns: best.map_or(0, |(_, offset)| offset),
        }
    }

    /// Media time of a `GetBuffer` QPC position (100 ns units).
    pub(crate) fn media_ns(self, qpc_100ns: u64) -> i64 {
        let ns = i64::try_from(qpc_100ns)
            .unwrap_or(i64::MAX / 100)
            .saturating_mul(100);
        ns.saturating_add(self.offset_ns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openrecord_media_core::SystemMediaClock;

    #[test]
    fn the_system_media_clock_maps_onto_the_performance_counter() {
        let clock = SystemMediaClock::new();
        let map = ClockMap::measure(&clock);
        let qpc_100ns = u64::try_from(qpc_now_ns() / 100).unwrap();
        let media = clock.now().as_nanos().unwrap();
        // Same underlying counter: the mapped time is within 1 ms.
        assert!((map.media_ns(qpc_100ns) - media).abs() < 1_000_000);
    }
}
