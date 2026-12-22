//! The only Windows call of the high-contrast setting. This module may use
//! `unsafe`; each block states why it is sound (ADR-0157, same policy as
//! ADR-0015).
//!
//! Source: `SystemParametersInfoW` with `SPI_GETHIGHCONTRAST`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-systemparametersinfow>,
//! and `HIGHCONTRASTW`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-highcontrastw>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Whether a contrast theme is on; `false` when Windows cannot say.
pub(super) fn high_contrast_on() -> bool {
    let mut info = HIGHCONTRASTW {
        cbSize: u32::try_from(std::mem::size_of::<HIGHCONTRASTW>()).unwrap_or(u32::MAX),
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: `SPI_GETHIGHCONTRAST` writes one `HIGHCONTRASTW` through the
    // pointer, whose size is given in both `uiParam` and `cbSize`; `info`
    // is a local that outlives the call. The scheme name it may point to
    // belongs to the system and is never read or freed here.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            info.cbSize,
            Some((&raw mut info).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && info.dwFlags.contains(HCF_HIGHCONTRASTON)
}
