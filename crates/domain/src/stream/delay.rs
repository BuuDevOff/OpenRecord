//! The Instant Delay value (TASK.md 17.1b, ADR-0089,
//! `docs/architecture/instant-delay.md` § 1).
//!
//! A broadcast delay is a whole number of seconds from 0 (off) to
//! [`StreamDelay::MAX_SECONDS`] (1200 s, 20 minutes), in steps of one
//! second. Negative values, fractions of a second, milliseconds and an
//! unlimited mode do not exist: every way into [`StreamDelay`] refuses
//! them, so a value of this type is always within the limit.
//!
//! The user enters it in one of two units ([`DelayUnit`]) that show the
//! same value:
//!
//! - **seconds**: one or more ASCII digits, `0` to `1200`; leading zeros
//!   are allowed (`015` is 15 s);
//! - **minutes and seconds** (`MM:SS`): one or two ASCII digits of
//!   minutes (0 to 20), a colon, exactly two ASCII digits of seconds
//!   (00 to 59); 20 minutes only with `00` seconds. `1:30` and `01:30`
//!   are both 90 s; `01:5`, `001:30` and `1:30:00` are refused.
//!
//! Text is taken exactly as given: no sign, no whitespace, no decimal
//! separator and no other digit than `0`-`9`. A caller that wants to
//! forgive surrounding spaces trims them first. Formatting gives the
//! canonical form of each unit (`90`, `01:30`), and parsing what it
//! formats gives the same value back, for every value of the limit.

pub mod state;

use std::fmt;
use std::time::Duration;

use thiserror::Error;

/// Why a delay was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DelayError {
    /// Nothing was entered.
    #[error("enter a delay")]
    Empty,
    /// The value is below zero.
    #[error("a delay cannot be negative")]
    Negative,
    /// The value has a fraction of a second.
    #[error("a delay is a whole number of seconds")]
    Fraction,
    /// The value is above 1200 s (20:00), or too large to read at all.
    #[error("a delay is at most 1200 seconds (20:00)")]
    AboveMaximum,
    /// The seconds of a `MM:SS` entry are 60 or more.
    #[error("the seconds of MM:SS go from 00 to 59")]
    SecondsField,
    /// The text is neither whole seconds nor `MM:SS`.
    #[error("enter whole seconds or MM:SS")]
    Invalid,
}

/// A broadcast delay: whole seconds from 0 to 1200. See the module
/// documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct StreamDelay(u16);

impl StreamDelay {
    /// The largest delay in seconds: 20 minutes.
    pub const MAX_SECONDS: u32 = 1200;
    /// No delay.
    pub const OFF: Self = Self(0);
    /// The largest delay, 20:00.
    #[allow(clippy::cast_possible_truncation)] // 1200 fits in u16
    pub const MAX: Self = Self(Self::MAX_SECONDS as u16);
    /// The most minutes a `MM:SS` entry may have.
    pub const MAX_MINUTES: u32 = Self::MAX_SECONDS / 60;

    /// A delay of `seconds` whole seconds.
    ///
    /// # Errors
    ///
    /// [`DelayError::AboveMaximum`] above [`Self::MAX_SECONDS`].
    pub const fn from_seconds(seconds: u32) -> Result<Self, DelayError> {
        if seconds > Self::MAX_SECONDS {
            return Err(DelayError::AboveMaximum);
        }
        #[allow(clippy::cast_possible_truncation)] // at most 1200
        Ok(Self(seconds as u16))
    }

    /// A delay of `minutes` minutes and `seconds` seconds, as a `MM:SS`
    /// entry gives them.
    ///
    /// # Errors
    ///
    /// [`DelayError::SecondsField`] when `seconds` is 60 or more;
    /// [`DelayError::AboveMaximum`] above 20:00.
    pub const fn from_minutes_seconds(minutes: u32, seconds: u32) -> Result<Self, DelayError> {
        if seconds > 59 {
            return Err(DelayError::SecondsField);
        }
        if minutes > Self::MAX_MINUTES {
            return Err(DelayError::AboveMaximum);
        }
        Self::from_seconds(minutes * 60 + seconds)
    }

    /// The delay in whole seconds.
    #[must_use]
    pub const fn seconds(self) -> u32 {
        self.0 as u32
    }

    /// The whole minutes of the `MM:SS` form.
    #[must_use]
    pub const fn minutes_part(self) -> u32 {
        self.seconds() / 60
    }

    /// The seconds of the `MM:SS` form, 0 to 59.
    #[must_use]
    pub const fn seconds_part(self) -> u32 {
        self.seconds() % 60
    }

    /// The delay as a duration.
    #[must_use]
    pub const fn duration(self) -> Duration {
        Duration::from_secs(self.0 as u64)
    }

    /// Whether this is no delay at all.
    #[must_use]
    pub const fn is_off(self) -> bool {
        self.0 == 0
    }

    /// This delay moved by `by` seconds and held within 0 to 1200 s: what
    /// a step button, an arrow key or a slider by the second gives.
    #[must_use]
    pub fn stepped(self, by: i64) -> Self {
        let max = i64::from(Self::MAX_SECONDS);
        let seconds = i64::from(self.0).saturating_add(by).clamp(0, max);
        Self(u16::try_from(seconds).unwrap_or(Self::MAX.0))
    }

    /// Read whole seconds or `MM:SS`, told apart by the colon.
    ///
    /// # Errors
    ///
    /// Why the text is not a delay; see [`DelayError`].
    pub fn parse(text: &str) -> Result<Self, DelayError> {
        if text.contains(':') {
            Self::parse_minutes_seconds(text)
        } else {
            Self::parse_seconds(text)
        }
    }

    /// Read whole seconds: ASCII digits only, 0 to 1200.
    ///
    /// # Errors
    ///
    /// Why the text is not a delay in seconds; see [`DelayError`].
    pub fn parse_seconds(text: &str) -> Result<Self, DelayError> {
        precheck(text)?;
        Self::from_seconds(digits(text)?)
    }

    /// Read `MM:SS`: one or two digits of minutes, a colon, two digits of
    /// seconds; at most 20:00.
    ///
    /// # Errors
    ///
    /// Why the text is not a delay in minutes and seconds; see
    /// [`DelayError`].
    pub fn parse_minutes_seconds(text: &str) -> Result<Self, DelayError> {
        precheck(text)?;
        let Some((minutes, seconds)) = text.split_once(':') else {
            return Err(DelayError::Invalid);
        };
        if !(1..=2).contains(&minutes.len()) || seconds.len() != 2 {
            return Err(DelayError::Invalid);
        }
        Self::from_minutes_seconds(digits(minutes)?, digits(seconds)?)
    }

    /// The canonical seconds form: `0` to `1200`, no leading zero.
    #[must_use]
    pub fn seconds_text(self) -> String {
        self.0.to_string()
    }

    /// The canonical `MM:SS` form: `00:00` to `20:00`.
    #[must_use]
    pub fn minutes_seconds_text(self) -> String {
        self.to_string()
    }
}

/// What every entry refuses before its layout is read: nothing, a sign,
/// a decimal separator.
fn precheck(text: &str) -> Result<(), DelayError> {
    if text.is_empty() {
        return Err(DelayError::Empty);
    }
    if text.starts_with('-') || text.starts_with('\u{2212}') {
        return Err(DelayError::Negative);
    }
    if text.contains(['.', ',']) {
        return Err(DelayError::Fraction);
    }
    Ok(())
}

/// The value of a run of ASCII digits; any other character, or none, is
/// [`DelayError::Invalid`], and a value too large for `u32` is
/// [`DelayError::AboveMaximum`].
fn digits(text: &str) -> Result<u32, DelayError> {
    if text.is_empty() {
        return Err(DelayError::Invalid);
    }
    text.bytes().try_fold(0_u32, |value, byte| {
        if !byte.is_ascii_digit() {
            return Err(DelayError::Invalid);
        }
        value
            .checked_mul(10)
            .and_then(|value| value.checked_add(u32::from(byte - b'0')))
            .ok_or(DelayError::AboveMaximum)
    })
}

impl TryFrom<u32> for StreamDelay {
    type Error = DelayError;

    fn try_from(seconds: u32) -> Result<Self, DelayError> {
        Self::from_seconds(seconds)
    }
}

impl TryFrom<i64> for StreamDelay {
    type Error = DelayError;

    fn try_from(seconds: i64) -> Result<Self, DelayError> {
        if seconds < 0 {
            return Err(DelayError::Negative);
        }
        Self::from_seconds(u32::try_from(seconds).map_err(|_| DelayError::AboveMaximum)?)
    }
}

impl TryFrom<f64> for StreamDelay {
    type Error = DelayError;

    /// A number from a configuration file or a slider: whole, finite and
    /// within the limit.
    fn try_from(seconds: f64) -> Result<Self, DelayError> {
        if seconds.is_nan() {
            return Err(DelayError::Invalid);
        }
        if seconds < 0.0 {
            return Err(DelayError::Negative);
        }
        if seconds > f64::from(Self::MAX_SECONDS) {
            return Err(DelayError::AboveMaximum);
        }
        if seconds.fract() != 0.0 {
            return Err(DelayError::Fraction);
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // whole, 0..=1200
        Self::from_seconds(seconds as u32)
    }
}

impl TryFrom<Duration> for StreamDelay {
    type Error = DelayError;

    /// A duration of whole seconds: any millisecond or smaller part is
    /// refused rather than rounded.
    fn try_from(duration: Duration) -> Result<Self, DelayError> {
        if duration.subsec_nanos() != 0 {
            return Err(DelayError::Fraction);
        }
        Self::from_seconds(u32::try_from(duration.as_secs()).map_err(|_| DelayError::AboveMaximum)?)
    }
}

impl From<StreamDelay> for Duration {
    fn from(delay: StreamDelay) -> Self {
        delay.duration()
    }
}

/// The two ways to enter and show a delay. Switching between them never
/// changes the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DelayUnit {
    /// Whole seconds: `90`.
    #[default]
    Seconds,
    /// Minutes and seconds: `01:30`.
    MinutesSeconds,
}

impl DelayUnit {
    /// Both units, in the order a unit switch lists them.
    pub const ALL: [Self; 2] = [Self::Seconds, Self::MinutesSeconds];

    /// `delay` written in this unit.
    #[must_use]
    pub fn format(self, delay: StreamDelay) -> String {
        match self {
            Self::Seconds => delay.seconds_text(),
            Self::MinutesSeconds => delay.minutes_seconds_text(),
        }
    }

    /// `text` read in this unit only.
    ///
    /// # Errors
    ///
    /// Why the text is not a delay in this unit; see [`DelayError`].
    pub fn parse(self, text: &str) -> Result<StreamDelay, DelayError> {
        match self {
            Self::Seconds => StreamDelay::parse_seconds(text),
            Self::MinutesSeconds => StreamDelay::parse_minutes_seconds(text),
        }
    }
}

/// The built-in delays (spec § 1.3). "Custom" is the entry itself, not a
/// value, so it has no preset here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayPreset {
    /// No delay.
    Off,
    /// 15 seconds.
    Seconds15,
    /// 30 seconds.
    Seconds30,
    /// 45 seconds.
    Seconds45,
    /// 1 minute.
    Minute1,
    /// 1 minute 30 seconds.
    Minute1Seconds30,
    /// 2 minutes.
    Minutes2,
    /// 3 minutes.
    Minutes3,
    /// 5 minutes.
    Minutes5,
    /// 10 minutes.
    Minutes10,
    /// 15 minutes.
    Minutes15,
    /// 20 minutes, the maximum.
    Minutes20,
}

impl DelayPreset {
    /// Every built-in preset, shortest first.
    pub const ALL: [Self; 12] = [
        Self::Off,
        Self::Seconds15,
        Self::Seconds30,
        Self::Seconds45,
        Self::Minute1,
        Self::Minute1Seconds30,
        Self::Minutes2,
        Self::Minutes3,
        Self::Minutes5,
        Self::Minutes10,
        Self::Minutes15,
        Self::Minutes20,
    ];

    /// The delay of this preset.
    #[must_use]
    pub const fn delay(self) -> StreamDelay {
        StreamDelay(match self {
            Self::Off => 0,
            Self::Seconds15 => 15,
            Self::Seconds30 => 30,
            Self::Seconds45 => 45,
            Self::Minute1 => 60,
            Self::Minute1Seconds30 => 90,
            Self::Minutes2 => 120,
            Self::Minutes3 => 180,
            Self::Minutes5 => 300,
            Self::Minutes10 => 600,
            Self::Minutes15 => 900,
            Self::Minutes20 => 1200,
        })
    }

    /// The built-in preset of `delay`, if one has it.
    #[must_use]
    pub fn of(delay: StreamDelay) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.delay() == delay)
    }
}

impl fmt::Display for StreamDelay {
    /// The `MM:SS` form.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.minutes_part(), self.seconds_part())
    }
}

#[cfg(test)]
mod tests;
