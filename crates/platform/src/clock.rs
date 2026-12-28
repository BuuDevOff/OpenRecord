//! The date and time recordings are named after (ADR-0027), and the
//! time zone chat timestamps are drawn in (ADR-0255).
//!
//! On Windows, [`local_time`] is the system's local time (`GetLocalTime`)
//! and [`utc_offset_minutes`] the system time zone's offset at a given
//! instant (`SystemTimeToTzSpecificLocalTime`). On Linux and macOS both
//! come from `localtime_r`: the time zone is `TZ` when it is set, the
//! system's otherwise (ADR-0398).

use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::recorder::LocalTime;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod win32;

/// Seconds in a day.
const DAY: u64 = 86_400;

/// The current local date and time; in UTC on a system whose time zone
/// cannot be read.
#[must_use]
pub fn local_time() -> LocalTime {
    #[cfg(windows)]
    {
        win32::local_time()
    }
    #[cfg(unix)]
    {
        unix::local_time().unwrap_or_else(|| utc_time(SystemTime::now()))
    }
    #[cfg(not(any(windows, unix)))]
    {
        utc_time(SystemTime::now())
    }
}

/// Minutes east of UTC of the system time zone at `unix_millis`
/// milliseconds after the Unix epoch, daylight saving time included;
/// `None` when the system cannot convert that instant.
#[must_use]
pub fn utc_offset_minutes(unix_millis: i64) -> Option<i32> {
    #[cfg(windows)]
    {
        win32::utc_offset_minutes(unix_millis)
    }
    #[cfg(unix)]
    {
        unix::utc_offset_minutes(unix_millis)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = unix_millis;
        None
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

    #[cfg(any(windows, unix))]
    #[test]
    fn the_offset_is_a_real_time_zone_and_matches_the_local_time() {
        let before = SystemTime::now();
        let local = local_time();
        let millis = before.duration_since(UNIX_EPOCH).map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        });
        let offset = utc_offset_minutes(millis).expect("the system knows its time zone");
        // Real offsets run from UTC-12:00 to UTC+14:00.
        assert!((-12 * 60..=14 * 60).contains(&offset), "{offset}");
        // UTC moved by the offset is the wall clock read just after, to
        // the minute (a minute may turn between the two reads).
        let shifted = utc_time(
            before + Duration::from_secs(u64::try_from(offset.rem_euclid(24 * 60)).unwrap() * 60),
        );
        let minutes = |t: &LocalTime| i32::from(t.hour) * 60 + i32::from(t.minute);
        let gap = (minutes(&local) - minutes(&shifted)).rem_euclid(24 * 60);
        assert!(gap <= 1, "local {local:?}, shifted {shifted:?}");
    }

    /// Linux and macOS convert every instant a `time_t` holds.
    #[cfg(windows)]
    #[test]
    fn an_instant_windows_cannot_convert_has_no_offset() {
        assert_eq!(utc_offset_minutes(i64::MIN), None);
    }
    /// The time zone is a setting of the whole process: another run of
    /// this test binary has it, given as a rule so that no table of time
    /// zones is needed.
    #[cfg(unix)]
    #[test]
    fn the_time_zone_s_summer_and_winter_are_told_apart() {
        const ASKED: &str = "OPENRECORD_TEST_CLOCK";
        if std::env::var_os(ASKED).is_some() {
            // 2026-01-15 and 2026-07-15, noon UTC.
            assert_eq!(utc_offset_minutes(1_768_478_400_000), Some(60));
            assert_eq!(utc_offset_minutes(1_784_116_800_000), Some(120));
            // One second before and at the change of 2026-03-29.
            assert_eq!(utc_offset_minutes(1_774_745_999_000), Some(60));
            assert_eq!(utc_offset_minutes(1_774_746_000_000), Some(120));
            // Before 1970, and between two seconds.
            assert_eq!(utc_offset_minutes(-1), Some(60));
            return;
        }
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "clock::tests::the_time_zone_s_summer_and_winter_are_told_apart",
            ])
            .env(ASKED, "1")
            .env("TZ", "CET-1CEST,M3.5.0,M10.5.0/3")
            .output()
            .unwrap();
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stdout)
        );
        assert!(String::from_utf8_lossy(&ran.stdout).contains("1 passed"));
    }
}
