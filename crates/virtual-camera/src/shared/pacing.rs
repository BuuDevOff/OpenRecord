//! Drift-free frame pacing in 100 ns units.
//!
//! Due times are computed from the origin (`origin + n * 10^7 * den /
//! num`) instead of adding a rounded interval each frame, so 30000/1001
//! fps stays exact over hours. A caller late by more than one interval
//! resynchronises on the current time instead of delivering a burst.

use super::formats::UNITS_PER_SECOND;

/// What to do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// Deliver one frame due at this time.
    Deliver {
        /// The frame's due time.
        due: u64,
    },
    /// Wait this long (100 ns units) before polling again.
    Wait(u64),
}

/// Paces frames at a fixed rate.
#[derive(Debug, Clone)]
pub struct Pacer {
    origin: u64,
    index: u64,
    fps_num: u64,
    fps_den: u64,
    resyncs: u64,
}

impl Pacer {
    /// A pacer at `fps_num / fps_den` frames per second whose first frame
    /// is due at `start`. `None` for a zero rate.
    #[must_use]
    pub fn new(start: u64, fps_num: u32, fps_den: u32) -> Option<Self> {
        if fps_num == 0 || fps_den == 0 {
            return None;
        }
        Some(Self {
            origin: start,
            index: 0,
            fps_num: u64::from(fps_num),
            fps_den: u64::from(fps_den),
            resyncs: 0,
        })
    }

    /// Due time of frame `index` counted from the origin.
    #[must_use]
    pub fn due(&self, index: u64) -> Option<u64> {
        let offset = u128::from(index)
            .checked_mul(u128::from(UNITS_PER_SECOND))?
            .checked_mul(u128::from(self.fps_den))?
            .checked_div(u128::from(self.fps_num))?;
        u64::try_from(offset).ok()?.checked_add(self.origin)
    }

    /// One frame interval, rounded down.
    #[must_use]
    pub fn interval(&self) -> u64 {
        self.due(1)
            .and_then(|due| due.checked_sub(self.origin))
            .unwrap_or(0)
    }

    /// Times the pacer had to resynchronise because the caller was late.
    #[must_use]
    pub fn resyncs(&self) -> u64 {
        self.resyncs
    }

    /// Decide what to do at time `now`.
    pub fn poll(&mut self, now: u64) -> Pace {
        match self.due(self.index) {
            Some(due) if now < due => Pace::Wait(due.saturating_sub(now)),
            Some(due) if now.saturating_sub(due) <= self.interval() => {
                self.index = self.index.saturating_add(1);
                Pace::Deliver { due }
            }
            // Late by more than one interval, or out of range: start over.
            _ => {
                self.origin = now;
                self.index = 1;
                self.resyncs = self.resyncs.saturating_add(1);
                Pace::Deliver { due: now }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::arithmetic_side_effects, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn ntsc_rate_does_not_drift_over_ten_thousand_frames() {
        let start = 123_456_789;
        let mut pacer = Pacer::new(start, 30_000, 1_001).unwrap();
        let mut now = start;
        let mut delivered = 0u64;
        while delivered < 10_000 {
            match pacer.poll(now) {
                Pace::Deliver { due } => {
                    // Exact due time of frame n, within the 100 ns unit.
                    let exact = u128::from(delivered) * 10_000_000 * 1_001;
                    let exact_floor = u64::try_from(exact / 30_000).unwrap();
                    assert_eq!(due - start, exact_floor);
                    delivered += 1;
                }
                Pace::Wait(wait) => now += wait,
            }
        }
        assert_eq!(pacer.resyncs(), 0);
        assert_eq!(pacer.due(10_000).unwrap() - start, 3_336_666_666);
        assert_eq!(pacer.interval(), 333_666);
    }

    #[test]
    fn a_late_caller_resynchronises_instead_of_bursting() {
        let mut pacer = Pacer::new(0, 30, 1).unwrap();
        let interval = pacer.interval();
        assert_eq!(pacer.poll(0), Pace::Deliver { due: 0 });
        // Slightly late is fine and keeps the schedule.
        assert_eq!(pacer.poll(interval + 10), Pace::Deliver { due: interval });
        // Five intervals late: one frame now, the next one interval later.
        let late = 7 * interval;
        assert_eq!(pacer.poll(late), Pace::Deliver { due: late });
        assert_eq!(pacer.resyncs(), 1);
        assert_eq!(pacer.poll(late), Pace::Wait(interval));
    }

    #[test]
    fn a_zero_rate_is_rejected() {
        assert!(Pacer::new(0, 0, 1).is_none());
        assert!(Pacer::new(0, 30, 0).is_none());
    }
}
