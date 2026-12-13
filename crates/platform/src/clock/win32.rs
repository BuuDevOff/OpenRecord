//! The clock's only Windows call. This module may use `unsafe`; the block
//! states why it is sound (ADR-0027).
//!
//! Source: `GetLocalTime`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getlocaltime>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use ::windows::Win32::System::SystemInformation::GetLocalTime;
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
