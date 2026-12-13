//! The date and time recordings are named after (ADR-0027).
//!
//! On Windows, [`local_time`] is the system's local time (`GetLocalTime`).
//! Elsewhere no time zone is read yet, so it is UTC; recording is not
//! available on those systems so far, and this path has not been run.

use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::recorder::LocalTime;

#[cfg(windows)]
mod win32;

/// Seconds in a day.
const DAY: u64 = 86_400;

/// The current date and time: local on Windows, UTC elsewhere (see the
/// module documentation).
#[must_use]
pub fn local_time() -> LocalTime {
    #[cfg(windows)]
    {
        win32::local_time()
    }
    #[cfg(not(windows))]
    {
        utc_time(SystemTime::now())
    }
}

/// `at` in UTC, to the second. Times before 1970 read as 1970-01-01.
#[must_use]
pub fn utc_time(at: SystemTime) -> LocalTime {
    let seconds = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (year, month, day) = civil_from_days(seconds / DAY);
    let of_day = seconds % DAY;
    // Each value is below its bound: hours < 24, minutes and seconds < 60.
    let part = |value: u64| u8::try_from(value).unwrap_or(u8::MAX);
    LocalTime {
        year,
        month,
        day,
        hour: part(of_day / 3_600),
        minute: part(of_day % 3_600 / 60),
        second: part(of_day % 60),
    }
}

/// Year, month and day of the `days`-th day after 1970-01-01, in the
/// proleptic Gregorian calendar (Howard Hinnant, "chrono-Compatible
/// Low-Level Date Algorithms", `civil_from_days`,
/// <https://howardhinnant.github.io/date_algorithms.html>). Years past
/// `i16::MAX` read as `i16::MAX`.
fn civil_from_days(days: u64) -> (i16, u8, u8) {
    // Shift the epoch to 0000-03-01, so leap days end each 400-year era.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (
        i16::try_from(year).unwrap_or(i16::MAX),
        // Day 1 to 31 and month 1 to 12.
        u8::try_from(month).unwrap_or(u8::MAX),
        u8::try_from(day).unwrap_or(u8::MAX),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn at(seconds: u64) -> LocalTime {
        utc_time(UNIX_EPOCH + Duration::from_secs(seconds))
    }

    fn time(year: i16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> LocalTime {
        LocalTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    #[test]
    fn utc_dates_match_known_instants() {
        // Values from .NET's DateTimeOffset.FromUnixTimeSeconds.
        assert_eq!(at(0), time(1970, 1, 1, 0, 0, 0));
        assert_eq!(at(951_782_400), time(2000, 2, 29, 0, 0, 0));
        assert_eq!(at(1_709_251_199), time(2024, 2, 29, 23, 59, 59));
        assert_eq!(at(1_796_986_799), time(2026, 12, 11, 10, 59, 59));
        assert_eq!(at(4_102_444_800), time(2100, 1, 1, 0, 0, 0));
    }

    #[test]
    fn times_before_1970_read_as_the_epoch() {
        let before = UNIX_EPOCH - Duration::from_secs(5);
        assert_eq!(utc_time(before), time(1970, 1, 1, 0, 0, 0));
    }

    #[test]
    fn the_local_time_is_a_valid_date() {
        let now = local_time();
        assert!(now.year >= 2024, "{now:?}");
        assert!((1..=12).contains(&now.month), "{now:?}");
        assert!((1..=31).contains(&now.day), "{now:?}");
        assert!(
            now.hour < 24 && now.minute < 60 && now.second < 60,
            "{now:?}"
        );
    }
}
