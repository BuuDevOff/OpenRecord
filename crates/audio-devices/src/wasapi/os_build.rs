//! The running Windows build, read with `RtlGetVersion`, which reports
//! the real version whatever the executable's manifest says (unlike
//! `GetVersionExW`). Per-application audio is offered only from the
//! build Microsoft documents process loopback for (ADR-0201).
//!
//! The platform crate reads the same version for the capability probe;
//! adapters do not depend on each other (ADR-0002), so this backend reads
//! it itself.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-rtlgetversion>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-osversioninfow>.

use ::windows::core::{s, w};
use ::windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use ::windows::Win32::System::SystemInformation::OSVERSIONINFOW;

/// `NTSTATUS RtlGetVersion(PRTL_OSVERSIONINFOW)`.
type RtlGetVersionFn = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;

/// The running Windows build number, `None` when `ntdll.dll` does not
/// answer.
pub(crate) fn windows_build() -> Option<u32> {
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
    (status >= 0 && info.dwMajorVersion >= 10).then_some(info.dwBuildNumber)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a version number only: no device, no stream.
    #[test]
    fn the_build_of_a_supported_windows_is_read() {
        // Windows 10 1703 (build 15063) is the oldest this backend runs on.
        assert!(windows_build().is_some_and(|build| build >= 15_063));
    }
}
