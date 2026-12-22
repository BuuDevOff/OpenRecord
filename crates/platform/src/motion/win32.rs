//! The only Windows call of the animation setting. This module may use
//! `unsafe`; each block states why it is sound (ADR-0161, same policy as
//! ADR-0015).
//!
//! Source: `SystemParametersInfoW` with `SPI_GETCLIENTAREAANIMATION`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow>:
//! `pvParam` points to a `BOOL`, set to `TRUE` while animations are on.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Whether the system's animations are on; `None` when Windows cannot
/// say.
pub(super) fn animations_on() -> Option<bool> {
    let mut on = BOOL::default();
    // SAFETY: `SPI_GETCLIENTAREAANIMATION` writes one `BOOL` through the
    // pointer and reads no `uiParam`; `on` is a local `BOOL` that outlives
    // the call.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.ok().map(|()| on.as_bool())
}
