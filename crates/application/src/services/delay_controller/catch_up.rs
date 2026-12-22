//! GOP-tail catch-up (`TASK.md` 17.5c, ADR-0089 § 6,
//! `docs/architecture/instant-delay.md` § 6.3).
//!
//! The cursor drops the last part of a GOP (the video frames, which no
//! later frame refers to without B-frames, and the audio captured with
//! them) and plays the next keyframe right where the kept part ended. The
//! delay shrinks by the capture time dropped. Dropping `p` % of every GOP
//! plays content at `100 / (100 - p)` times real time, so removing `r`
//! seconds takes `r × (100 - p) / p` seconds:
//! `catch_up_duration = delay_to_remove / (speed − 1)`. At 10 % that is
//! about ×1.11, and 60 s take 540 s.
//!
//! Which share viewers do not notice is ADR-0089's open question 6; the
//! share is therefore a setting, from 1 to 50 %.

use std::time::Duration;

/// The share of each GOP dropped while catching up, in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrimPercent(u8);

impl TrimPercent {
    /// The smallest share.
    pub const MIN: u8 = 1;
    /// The largest share: half of each GOP.
    pub const MAX: u8 = 50;
    /// The default share, about ×1.11.
    pub const DEFAULT: Self = Self(10);

    /// `percent` if it is from [`Self::MIN`] to [`Self::MAX`].
    #[must_use]
    pub const fn new(percent: u8) -> Option<Self> {
        if percent >= Self::MIN && percent <= Self::MAX {
            Some(Self(percent))
        } else {
            None
        }
    }

    /// The share, in percent.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl Default for TrimPercent {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How long removing `remove` of delay takes while dropping `percent` of
/// every GOP: `remove × (100 - p) / p`, rounded down to the nanosecond.
#[must_use]
pub fn catch_up_duration(remove: Duration, percent: TrimPercent) -> Duration {
    let p = u128::from(percent.get());
    let nanos = remove.as_nanos() * (100 - p) / p;
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
}

/// The cut in a GOP from the keyframe captured at `key_ns` to the next
/// one at `next_ns`, removing at most `excess_ns` of delay: the capture
/// time from which content is dropped, and the delay removed. `None` when
/// nothing is to be removed or the GOP is empty.
#[must_use]
pub fn plan_cut(
    key_ns: i64,
    next_ns: i64,
    excess_ns: i64,
    percent: TrimPercent,
) -> Option<(i64, i64)> {
    let gop = next_ns.checked_sub(key_ns).filter(|gop| *gop > 0)?;
    let share = i64::try_from(i128::from(gop) * i128::from(percent.get()) / 100).ok()?;
    let removed = share.min(excess_ns);
    (removed > 0).then(|| (next_ns - removed, removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_share_is_from_one_to_fifty_percent() {
        assert_eq!(TrimPercent::new(0), None);
        assert_eq!(TrimPercent::new(51), None);
        assert_eq!(TrimPercent::new(1).map(TrimPercent::get), Some(1));
        assert_eq!(TrimPercent::new(50).map(TrimPercent::get), Some(50));
        assert_eq!(TrimPercent::default().get(), 10);
    }

    #[test]
    fn the_duration_follows_the_specification() {
        // 60 s at x1.25 (20 %) take 240 s; at x2 (50 %), 60 s; at 10 %,
        // about x1.11, 540 s.
        let minute = Duration::from_secs(60);
        let p = |p| TrimPercent::new(p).unwrap();
        assert_eq!(catch_up_duration(minute, p(20)), Duration::from_secs(240));
        assert_eq!(catch_up_duration(minute, p(50)), minute);
        assert_eq!(catch_up_duration(minute, p(10)), Duration::from_secs(540));
        assert_eq!(catch_up_duration(Duration::ZERO, p(10)), Duration::ZERO);
        assert_eq!(
            catch_up_duration(Duration::from_mins(20), p(1)),
            Duration::from_hours(33)
        );
    }

    #[test]
    fn a_cut_keeps_the_keyframe_and_never_removes_more_than_asked() {
        let s = 1_000_000_000_i64;
        let p = TrimPercent::DEFAULT;
        // A 2 s GOP gives 200 ms.
        assert_eq!(
            plan_cut(10 * s, 12 * s, 60 * s, p),
            Some((12 * s - s / 5, s / 5))
        );
        // Only 50 ms left to remove.
        let tail = s / 20;
        assert_eq!(
            plan_cut(10 * s, 12 * s, tail, p),
            Some((12 * s - tail, tail))
        );
        assert_eq!(plan_cut(10 * s, 12 * s, 0, p), None);
        assert_eq!(plan_cut(10 * s, 10 * s, s, p), None);
        assert_eq!(plan_cut(12 * s, 10 * s, s, p), None);
        // At most half of the GOP, so the keyframe is always kept.
        let half = TrimPercent::new(50).unwrap();
        let (cut, removed) = plan_cut(0, 2 * s, i64::MAX, half).unwrap();
        assert_eq!((cut, removed), (s, s));
        assert!(plan_cut(i64::MIN, i64::MAX, 1, p).is_none());
    }
}
