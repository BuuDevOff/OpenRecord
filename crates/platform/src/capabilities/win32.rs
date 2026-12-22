//! The Windows calls of the platform capability probe. This module may use
//! `unsafe`; each block states why it is sound (ADR-0167, same policy as
//! ADR-0015).
//!
//! Sources: `RtlGetVersion`,
//! <https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-rtlgetversion>,
//! which, unlike `GetVersionExW`, reports the real version whatever the
//! executable's manifest says; `OSVERSIONINFOW`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-osversioninfow>;
//! `DwmIsCompositionEnabled`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmiscompositionenabled>.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use openrecord_application::ports::system_capabilities::{OsFamily, OsVersion};
use windows::core::{s, w, BOOL};
use windows::Win32::Graphics::Dwm::DwmIsCompositionEnabled;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

/// `NTSTATUS RtlGetVersion(PRTL_OSVERSIONINFOW)`.
type RtlGetVersionFn = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;

/// The running Windows version, `None` when `ntdll.dll` does not answer.
pub(super) fn os_version() -> Option<OsVersion> {
    // SAFETY: `ntdll.dll` is mapped into every Windows process; the handle
    // is borrowed, never freed.
    let ntdll = unsafe { GetModuleHandleW(w!("ntdll.dll")) }.ok()?;
    // SAFETY: `ntdll` is a loaded module and the name is a NUL-terminated
    // ANSI string.
    let entry = unsafe { GetProcAddress(ntdll, s!("RtlGetVersion")) }?;
    // SAFETY: `RtlGetVersion` has had this signature since Windows 2000;
    // both are `extern "system"` function pointers of the same size.
    let rtl_get_version: RtlGetVersionFn = unsafe { std::mem::transmute(entry) };
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(std::mem::size_of::<OSVERSIONINFOW>()).ok()?,
        ..OSVERSIONINFOW::default()
    };
    // SAFETY: `info` is a local `OSVERSIONINFOW` whose size field is set,
    // as the function requires; it only writes into it.
    let status = unsafe { rtl_get_version(&raw mut info) };
    (status >= 0).then_some(OsVersion {
        family: OsFamily::Windows,
        major: info.dwMajorVersion,
        minor: info.dwMinorVersion,
        build: info.dwBuildNumber,
    })
}

/// Whether the desktop window manager composes windows, `None` when it
/// cannot say. Always on from Windows 8.
pub(super) fn composition_enabled() -> Option<bool> {
    // SAFETY: no arguments; it only reads the compositor's state.
    unsafe { DwmIsCompositionEnabled() }.ok().map(BOOL::as_bool)
}
