//! The window backdrop's Windows call. This module may use `unsafe`; the
//! block states why it is sound (ADR-0032).
//!
//! Sources: `DwmSetWindowAttribute`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmsetwindowattribute>;
//! `DWMWA_TRANSITIONS_FORCEDISABLED` in `DWMWINDOWATTRIBUTE`, a `BOOL` that
//! turns the window's DWM transitions off when TRUE and back on when FALSE,
//! <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute>;
//! `DWMWA_WINDOW_CORNER_PREFERENCE`, from Windows 11 on, and
//! `DWMWCP_ROUND`, which DWM leaves aside on a maximized window,
//! <https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/ui/apply-rounded-corners>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;

use ::windows::Win32::Foundation::HWND;
use ::windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};

/// Let DWM animate `hwnd` when it opens, closes, minimizes, maximizes and
/// restores, or not. `false` when DWM refuses, as for a handle that names no
/// window.
pub(super) fn set_transitions(hwnd: isize, enabled: bool) -> bool {
    let window = HWND(std::ptr::with_exposed_provenance_mut::<c_void>(
        hwnd.cast_unsigned(),
    ));
    // A Win32 BOOL: TRUE disables the transitions.
    let disabled = i32::from(!enabled);
    // SAFETY: `disabled` is a live, initialized 32-bit BOOL for the whole
    // call, which is what this attribute reads, and its size is passed with
    // it. DWM only reads the buffer. A handle that names no window makes the
    // call fail with an error, which is returned, not undefined behavior.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            std::ptr::from_ref(&disabled).cast(),
            4,
        )
    }
    .is_ok()
}

/// Ask DWM to round the corners of `hwnd`. `false` when it refuses: before
/// Windows 11, and for a handle that names no window.
pub(super) fn round_corners(hwnd: isize) -> bool {
    let window = HWND(std::ptr::with_exposed_provenance_mut::<c_void>(
        hwnd.cast_unsigned(),
    ));
    let wanted = DWMWCP_ROUND;
    // SAFETY: `wanted` is a live, initialized `DWM_WINDOW_CORNER_PREFERENCE`,
    // a 32-bit enumeration, for the whole call, which is what this attribute
    // reads, and its size is passed with it. DWM only reads the buffer. A
    // handle that names no window, or a Windows without the attribute, makes
    // the call fail with an error, which is returned.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            std::ptr::from_ref(&wanted).cast(),
            4,
        )
    }
    .is_ok()
}
