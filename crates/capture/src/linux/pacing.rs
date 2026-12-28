//! When the next frame of a capture is due, on the media clock.
//!
//! A tick that was missed is skipped, never caught up: the capture takes
//! the newest picture there is and goes on from there.

use std::time::Duration;

use openrecord_application::ports::capture::CaptureError;
use openrecord_media_core::{FrameRate, MediaClock};

/// The ticks of one capture.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pacer {
    interval: i64,
    next: Option<i64>,
}

impl Pacer {
    /// Ticks at `rate`, the first one at once.
    pub(super) fn new(rate: FrameRate) -> Result<Self, CaptureError> {
        let interval = rate
            .frame_duration()
            .and_then(|duration| i64::try_from(duration.as_nanos()).ok())
            .filter(|&nanos| nanos > 0)
            .ok_or_else(|| CaptureError::UnsupportedConfig("invalid frame rate".into()))?;
        Ok(Self {
            interval,
            next: None,
        })
    }

    /// How long until the next tick, zero when it is due.
    pub(super) fn wait(&self, now: i64) -> Duration {
        self.next.map_or(Duration::ZERO, |next| {
            Duration::from_nanos(u64::try_from(next.saturating_sub(now)).unwrap_or(0))
        })
    }

    /// Whether the next tick is due.
    pub(super) fn is_due(&self, now: i64) -> bool {
        self.wait(now).is_zero()
    }

    /// The tick due at `now` was used.
    pub(super) fn taken(&mut self, now: i64) {
        let regular = self.next.map(|next| next.saturating_add(self.interval));
        self.next = Some(match regular {
            Some(next) if next > now => next,
            _ => now.saturating_add(self.interval),
        });
    }
}

/// Media time in nanoseconds, zero for a clock that cannot say.
pub(super) fn nanos(clock: &dyn MediaClock) -> i64 {
    clock.now().as_nanos().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pacer() -> Pacer {
        Pacer::new(FrameRate { num: 100, den: 1 }).unwrap()
    }

    #[test]
    fn the_first_tick_is_due_at_once_and_the_next_ones_keep_their_beat() {
        let mut pacer = pacer();
        assert!(pacer.is_due(5));
        pacer.taken(5);
        assert_eq!(pacer.wait(5), Duration::from_millis(10));
        // Taken 1 ms late: the next one is not late too.
        pacer.taken(11_000_005);
        assert_eq!(pacer.wait(11_000_005), Duration::from_millis(9));
    }

    #[test]
    fn missed_ticks_are_skipped() {
        let mut pacer = pacer();
        pacer.taken(0);
        pacer.taken(95_000_000);
        assert_eq!(pacer.wait(95_000_000), Duration::from_millis(10));
    }

    #[test]
    fn a_rate_of_nothing_is_refused() {
        assert!(Pacer::new(FrameRate { num: 0, den: 1 }).is_err());
        assert!(Pacer::new(FrameRate { num: 60, den: 0 }).is_err());
    }
}
