//! Local dates and times, as rules name them.

/// Minutes in a day.
const DAY_MINUTES: u16 = 24 * 60;

/// A date of the calendar. The fields order it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// Year, such as 2026.
    pub year: i16,
    /// Month, 1 to 12.
    pub month: u8,
    /// Day of the month, 1 to 31.
    pub day: u8,
}

/// Days of a month, or 0 for a month there is not.
const fn days_in(year: i16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    /// The date, if there is such a day from 1970 to 9999.
    #[must_use]
    pub fn new(year: i16, month: u8, day: u8) -> Option<Self> {
        ((1970..=9999).contains(&year) && (1..=days_in(year, month)).contains(&day))
            .then_some(Self { year, month, day })
    }

    /// The date written `2026-12-31`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().splitn(3, '-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        Self::new(year, month, day)
    }

    /// The day of the week, 0 for Monday to 6 for Sunday (Sakamoto).
    #[must_use]
    pub fn weekday(self) -> u8 {
        const SHIFTS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let month = usize::from(self.month.clamp(1, 12));
        let year = i32::from(self.year) - i32::from(month < 3);
        let from_sunday =
            (year + year / 4 - year / 100 + year / 400 + SHIFTS[month - 1] + i32::from(self.day))
                .rem_euclid(7);
        u8::try_from((from_sunday + 6) % 7).unwrap_or(0)
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Days of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Weekdays(u8);

impl Default for Weekdays {
    fn default() -> Self {
        Self::ALL
    }
}

impl Weekdays {
    /// Every day.
    pub const ALL: Self = Self(0b111_1111);

    /// The days from their bits, bit 0 for Monday.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & Self::ALL.0)
    }

    /// The bits, bit 0 for Monday.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether `day` is one of them, 0 for Monday.
    #[must_use]
    pub const fn has(self, day: u8) -> bool {
        self.0 & (1 << (day % 7)) != 0
    }

    /// These days with `day` taken out if it is there, put in otherwise.
    #[must_use]
    pub const fn toggled(self, day: u8) -> Self {
        Self(self.0 ^ (1 << (day % 7)))
    }

    /// Whether there is none.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// A moment on the clock on the wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// The date.
    pub date: Date,
    /// Minutes since midnight.
    pub minute: u16,
    /// Seconds past that minute.
    pub second: u8,
}

impl Moment {
    /// Whether it is between the minutes `from` and `to` of one of `days`.
    /// `to` is left out; when it is not after `from`, the span ends the
    /// next day and belongs to the day it starts. The same minute twice is
    /// a whole day.
    #[must_use]
    pub fn is_between(self, from: u16, to: u16, days: Weekdays) -> bool {
        let today = self.date.weekday();
        if from < to {
            return days.has(today) && (from..to).contains(&self.minute);
        }
        if self.minute >= from {
            days.has(today)
        } else {
            self.minute < to && days.has((today + 6) % 7)
        }
    }
}

/// `text`, such as `21:05`, in minutes since midnight.
#[must_use]
pub fn parse_minute(text: &str) -> Option<u16> {
    let (hour, minute) = text.trim().split_once(':')?;
    let (hour, minute): (u16, u16) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// `minute` of a day as `21:05`.
#[must_use]
pub fn minute_text(minute: u16) -> String {
    let minute = minute % DAY_MINUTES;
    format!("{:02}:{:02}", minute / 60, minute % 60)
}
