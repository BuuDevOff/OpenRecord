//! The window backdrop's Windows call. This module may use `unsafe`; the
//! block states why it is sound (ADR-0032).
//!
//! Sources: `DwmSetWindowAttribute`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmsetwindowattribute>;
//! `DWMWA_TRANSITIONS_FORCEDISABLED` in `DWMWINDOWATTRIBUTE`, a `BOOL` that
//! turns the window's DWM transitions off when TRUE and back on when FALSE,
//! <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;

use ::windows::Win32::Foundation::HWND;
use ::windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};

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
