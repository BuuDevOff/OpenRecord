//! The Windows calls that say how the computer is set up. This module may
//! use `unsafe`; each block states why it is sound (ADR-0369, same policy
//! as ADR-0015).
//!
//! Sources:
//! <https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getlogicalprocessorinformationex>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-system_power_status>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsystemmetrics>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaysettingsw>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getthreadtimes>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::mem::size_of;
use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, EnumDisplaySettingsW, DEVMODEW, DISPLAY_DEVICEW,
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, ENUM_CURRENT_SETTINGS,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, RelationProcessorCore,
};
use windows::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS, SM_REMOTESESSION};

/// Bytes before the size of a record: its relationship, a `u32`.
const SIZE_AT: usize = 4;
/// More display devices than any computer has.
const MOST_DEVICES: u32 = 64;

/// Physical cores: one record each. Zero when Windows does not say.
pub(super) fn physical_cores() -> u32 {
    let mut bytes = 0_u32;
    // SAFETY: with no buffer the call only writes the size it needs to the
    // local `bytes`, and fails.
    let _ =
        unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, None, &raw mut bytes) };
    // The records begin on eight bytes, as `u64` does.
    let mut buffer = vec![0_u64; (bytes as usize).div_ceil(8)];
    // SAFETY: the buffer is writable, aligned for the records and at least
    // `bytes` long, which is what `bytes` tells the call.
    let read = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(buffer.as_mut_ptr().cast()),
            &raw mut bytes,
        )
    };
    if read.is_err() {
        return 0;
    }
    let all: Vec<u8> = buffer.iter().flat_map(|part| part.to_ne_bytes()).collect();
    let mut left = &all[..all.len().min(bytes as usize)];
    let mut cores = 0;
    while let Some(size) = left.get(SIZE_AT..SIZE_AT + 4) {
        let size = u32::from_ne_bytes([size[0], size[1], size[2], size[3]]) as usize;
        if size < 8 || size > left.len() {
            break;
        }
        cores += 1;
        left = &left[size..];
    }
    cores
}

/// Whether the computer runs on the mains; `None` when it does not know.
pub(super) fn on_mains() -> Option<bool> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the call writes one structure to the local it is given.
    unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
    match status.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Whether this session is shown on another computer.
pub(super) fn is_remote() -> bool {
    // SAFETY: the call takes a number and has no other condition.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Displays on the desktop.
pub(super) fn displays() -> u32 {
    // SAFETY: the call takes a number and has no other condition.
    u32::try_from(unsafe { GetSystemMetrics(SM_CMONITORS) }).unwrap_or(0)
}

/// The highest refresh rate of the displays on the desktop, in hertz.
pub(super) fn highest_refresh() -> Option<u32> {
    let mut highest = None;
    for index in 0..MOST_DEVICES {
        #[allow(clippy::cast_possible_truncation)] // 840 bytes
        let mut device = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..DISPLAY_DEVICEW::default()
        };
        // SAFETY: the call writes one structure of the size `cb` says to
        // the local it is given.
        let found =
            unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &raw mut device, 0) }.as_bool();
        if !found {
            break;
        }
        if !device
            .StateFlags
            .contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
        {
            continue;
        }
        #[allow(clippy::cast_possible_truncation)] // 220 bytes
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..DEVMODEW::default()
        };
        // SAFETY: the name is a null-terminated string of the local
        // `device`, and the call writes one structure of the size `dmSize`
        // says to the local `mode`.
        let read = unsafe {
            EnumDisplaySettingsW(
                PCWSTR(device.DeviceName.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &raw mut mode,
            )
        }
        .as_bool();
        // 0 and 1 mean the hardware's default, not a rate.
        if read && mode.dmDisplayFrequency > 1 {
            highest = highest.max(Some(mode.dmDisplayFrequency));
        }
    }
    highest
}

/// Kernel and user time of the calling thread.
pub(super) fn thread_time() -> Option<Duration> {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // SAFETY: the pseudo handle of the calling thread is always valid, and
    // each pointer refers to a local `FILETIME`.
    unsafe { GetThreadTimes(GetCurrentThread(), created, ended, kernel, user) }.ok()?;
    let ticks =
        |time: &FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    let hundreds = ticks(&times[2]).saturating_add(ticks(&times[3]));
    Some(Duration::from_nanos(hundreds.saturating_mul(100)))
}
