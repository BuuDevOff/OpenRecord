//! The clock's Linux and macOS calls (ADR-0398). This module may use
//! `unsafe`; each block states why it is sound.
//!
//! Source: `localtime_r` and `tzset`,
//! <https://pubs.opengroup.org/onlinepubs/9799919799/functions/localtime.html>;
//! `tm_gmtoff`, seconds east of UTC, is in the `struct tm` of both systems.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::recorder::LocalTime;

extern "C" {
    // Not bound by `libc`.
    fn tzset();
}

/// The system's local date and time, to the second.
pub(super) fn local_time() -> Option<LocalTime> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let now = broken_down(i64::try_from(seconds).ok()?)?;
    let part = |value: libc::c_int| u8::try_from(value).unwrap_or(u8::MAX);
    Some(LocalTime {
        year: i16::try_from(i64::from(now.tm_year) + 1900).unwrap_or(i16::MAX),
        month: part(now.tm_mon + 1),
        day: part(now.tm_mday),
        hour: part(now.tm_hour),
        minute: part(now.tm_min),
        // 60 is a leap second, which no name of a file needs.
        second: part(now.tm_sec.min(59)),
    })
}

/// Minutes east of UTC of the system time zone at `unix_millis`.
pub(super) fn utc_offset_minutes(unix_millis: i64) -> Option<i32> {
    let at = broken_down(unix_millis.div_euclid(1_000))?;
    i32::try_from(at.tm_gmtoff / 60).ok()
}

/// `seconds` after the Unix epoch on the wall clock. `None` when the year
/// does not fit.
fn broken_down(seconds: i64) -> Option<libc::tm> {
    let seconds = libc::time_t::try_from(seconds).ok()?;
    // SAFETY: `tm` holds integers and a pointer, for which all zero bits
    // are valid; `localtime_r` fills it before anything reads it.
    let mut found: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: no argument. It reads the time zone again, so that a change
    // made while Open Record runs is followed; the C library guards its own
    // copy with a lock.
    unsafe { tzset() };
    // SAFETY: both pointers are to live locals of the right types, the
    // first only read, the second only written, during the call.
    let read = unsafe { libc::localtime_r(&raw const seconds, &raw mut found) };
    (!read.is_null()).then_some(found)
}
