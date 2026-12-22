//! Stored content played at another speed, or with a mark on its picture:
//! the effects of Instant Delay's Cinematic profile (`TASK.md` 17.7a and
//! 17.7d, ADR-0301).
//!
//! The rest of Instant Delay moves encoded packets and never opens a
//! codec. These effects change the picture or the sound, so the content is
//! read from the store, decoded, changed and encoded again with the
//! stream's own settings, on a thread of its own:
//!
//! - [`stretch`]: sound at another speed with its pitch kept (WSOLA).
//! - [`marker`]: the REPLAY sign drawn on a picture.
//! - [`picture`]: a decoded picture as the converters read one.
//! - [`retimer`]: the chain from stored packets to new ones, which keeps
//!   for each packet the capture time of the newest content in it, for the
//!   leak guard.
//! - [`run`]: the thread that feeds a retimer from the store, a few
//!   seconds ahead of what plays.
//!
//! Nothing here runs in the Competitive and Balanced profiles, nor while
//! no effect plays.

pub mod marker;
pub mod picture;
pub mod retimer;
pub mod run;
pub mod stretch;

#[cfg(test)]
pub(crate) mod retimer_tests;
#[cfg(test)]
pub(crate) mod run_tests;

/// How fast content plays, in hundredths of its own speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Speed(u16);

impl Speed {
    /// The slowest replay.
    pub const MIN: Self = Self(25);
    /// Its own speed.
    pub const NORMAL: Self = Self(100);
    /// The fastest catch-up.
    pub const MAX: Self = Self(200);
    /// The slowest catch-up.
    pub const MIN_CATCH_UP: Self = Self(105);

    /// `percent` of the content's own speed; `None` outside
    /// [`Self::MIN`] to [`Self::MAX`].
    #[must_use]
    pub const fn from_percent(percent: u16) -> Option<Self> {
        if percent >= Self::MIN.0 && percent <= Self::MAX.0 {
            Some(Self(percent))
        } else {
            None
        }
    }

    /// In hundredths.
    #[must_use]
    pub const fn percent(self) -> u16 {
        self.0
    }

    /// Source time that plays in `played_ns` of output.
    #[must_use]
    pub fn source_ns(self, played_ns: i64) -> i64 {
        scaled(played_ns, i128::from(self.0), 100)
    }

    /// Output time that `source_ns` of content takes.
    #[must_use]
    pub fn played_ns(self, source_ns: i64) -> i64 {
        scaled(source_ns, 100, i128::from(self.0))
    }

    /// How long playing at this speed takes to remove `delay_ns` of delay:
    /// `delay / (speed - 1)`; `None` at or below the content's own speed.
    #[must_use]
    pub fn catch_up_ns(self, delay_ns: i64) -> Option<i64> {
        (self.0 > Self::NORMAL.0).then(|| scaled(delay_ns, 100, i128::from(self.0 - 100)))
    }
}

fn scaled(value: i64, by: i128, over: i128) -> i64 {
    let exact = (i128::from(value) * by).div_euclid(over);
    i64::try_from(exact).unwrap_or(if exact < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_maps_output_time_to_content_and_back() {
        let double = Speed::from_percent(200).unwrap();
        assert_eq!(double.source_ns(1_000), 2_000);
        assert_eq!(double.played_ns(2_000), 1_000);
        // Removing 60 s takes 600 s at 1.1, 240 s at 1.25 and 60 s at 2
        // (spec, section 6.3).
        for (percent, seconds) in [(110, 600), (125, 240), (200, 60), (105, 1_200)] {
            let speed = Speed::from_percent(percent).unwrap();
            assert_eq!(speed.catch_up_ns(60), Some(seconds));
        }
        assert_eq!(Speed::NORMAL.catch_up_ns(60), None);
        assert_eq!(Speed::MIN.catch_up_ns(60), None);
        assert_eq!(Speed::from_percent(24), None);
        assert_eq!(Speed::from_percent(201), None);
        assert_eq!(double.source_ns(i64::MAX), i64::MAX, "never wraps");
    }
}
