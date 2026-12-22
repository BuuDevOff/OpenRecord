//! The clock's Windows calls. This module may use `unsafe`; each block
//! states why it is sound (ADR-0027, ADR-0255).
//!
//! Sources: `GetLocalTime`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getlocaltime>;
//! `FileTimeToSystemTime`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/nf-timezoneapi-filetimetosystemtime>;
//! `SystemTimeToTzSpecificLocalTime`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetotzspecificlocaltime>;
//! `SystemTimeToFileTime`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetofiletime>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use ::windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use ::windows::Win32::System::SystemInformation::GetLocalTime;
use ::windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use openrecord_application::ports::recorder::LocalTime;

/// The system's local date and time, to the second.
pub(super) fn local_time() -> LocalTime {
    // SAFETY: GetLocalTime takes no argument and cannot fail; the binding
    // passes it a pointer to its own zeroed SYSTEMTIME and returns it.
    let now = unsafe { GetLocalTime() };
    // Windows keeps the year in 1601..=30827 and the other fields within
    // their calendar bounds.
    let part = |value: u16| u8::try_from(value).unwrap_or(u8::MAX);
    LocalTime {
        year: i16::try_from(now.wYear).unwrap_or(i16::MAX),
        month: part(now.wMonth),
        day: part(now.wDay),
        hour: part(now.wHour),
        minute: part(now.wMinute),
        second: part(now.wSecond),
    }
}

/// 100-nanosecond intervals from 1601-01-01 (the `FILETIME` epoch) to
/// 1970-01-01.
const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// 100-nanosecond intervals in a millisecond.
const TICKS_PER_MILLI: i64 = 10_000;

/// 100-nanosecond intervals in a minute.
const TICKS_PER_MINUTE: i64 = 600_000_000;

/// Minutes east of UTC of the system time zone at `unix_millis`, as the
/// difference between that instant on the wall clock and in UTC.
pub(super) fn utc_offset_minutes(unix_millis: i64) -> Option<i32> {
    let ticks = unix_millis
        .checked_mul(TICKS_PER_MILLI)?
        .checked_add(UNIX_EPOCH_TICKS)?;
    let utc_file = file_time(u64::try_from(ticks).ok()?);
    let mut utc = SYSTEMTIME::default();
    // SAFETY: both pointers are to live locals of the right types for
    // the duration of the call; the function only reads the first and
    // writes the second.
    unsafe { FileTimeToSystemTime(&raw const utc_file, &raw mut utc) }.ok()?;
    let mut local = SYSTEMTIME::default();
    // SAFETY: `None` asks for the current time zone; the two pointers are
    // to live locals, the first only read, the second only written.
    unsafe { SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local) }.ok()?;
    let mut local_file = FILETIME::default();
    // SAFETY: as above, a live SYSTEMTIME read and a live FILETIME written.
    unsafe { SystemTimeToFileTime(&raw const local, &raw mut local_file) }.ok()?;
    // Both values went through SYSTEMTIME, which drops the ticks below a
    // millisecond equally from each.
    let mut utc_back = FILETIME::default();
    // SAFETY: as above.
    unsafe { SystemTimeToFileTime(&raw const utc, &raw mut utc_back) }.ok()?;
    let difference = i128::from(ticks_of(local_file)) - i128::from(ticks_of(utc_back));
    i32::try_from(difference / i128::from(TICKS_PER_MINUTE)).ok()
}

fn file_time(ticks: u64) -> FILETIME {
    FILETIME {
        // The low and high halves of the 64-bit count.
        dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    }
}

fn ticks_of(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}
