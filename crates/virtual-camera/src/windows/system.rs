//! Operating system facts and Media Foundation entry points resolved at
//! run time.
//!
//! `windows` declares `MFCreateVirtualCamera` and `MFStartup` with
//! `raw-dylib` imports: calling them directly would make every binary
//! linking this crate fail to load on Windows 10 (no
//! `mfsensorgroup.dll` export) and on N editions (no `mfplat.dll`). So the
//! three functions are looked up with `LoadLibraryExW` (System32 only)
//! and `GetProcAddress`, once, behind [`MfApi`], which is also the test
//! seam: tests never reach the real `MFCreateVirtualCamera`.

use std::sync::OnceLock;

use windows::core::{s, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::MediaFoundation::{
    MFVirtualCameraAccess, MFVirtualCameraLifetime, MFVirtualCameraType,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use super::registry;
use crate::shared::ring::counter_to_100ns;

/// First Windows build with `MFCreateVirtualCamera` (Windows 11).
pub(crate) const MIN_BUILD: u32 = crate::setup::MIN_WINDOWS_BUILD;

/// The Windows build number, from the registry.
pub(crate) fn os_build_number() -> Option<u32> {
    registry::read_string(
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
        Some("CurrentBuildNumber"),
    )?
    .trim()
    .parse()
    .ok()
}

/// Now, in 100 ns units of the performance counter (the ring's clock).
pub(crate) fn now_100ns() -> u64 {
    let (mut counter, mut frequency) = (0i64, 0i64);
    // SAFETY: both are valid out-parameters; these calls cannot fail on
    // Windows XP and later.
    let ok = unsafe {
        QueryPerformanceCounter(&raw mut counter).is_ok()
            && QueryPerformanceFrequency(&raw mut frequency).is_ok()
    };
    if ok {
        counter_to_100ns(counter, frequency)
    } else {
        0
    }
}

pub(crate) type StartupFn = unsafe extern "system" fn(u32, u32) -> HRESULT;
pub(crate) type ShutdownFn = unsafe extern "system" fn() -> HRESULT;
pub(crate) type CreateVirtualCameraFn = unsafe extern "system" fn(
    MFVirtualCameraType,
    MFVirtualCameraLifetime,
    MFVirtualCameraAccess,
    PCWSTR,
    PCWSTR,
    *const windows::core::GUID,
    u32,
    *mut *mut core::ffi::c_void,
) -> HRESULT;

/// The three Media Foundation functions the camera needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MfFunctions {
    pub startup: StartupFn,
    pub shutdown: ShutdownFn,
    pub create_virtual_camera: CreateVirtualCameraFn,
}

/// Load `name` from System32 only. The module is never freed: the
/// functions resolved from it must stay valid for the process lifetime.
fn load_system_library(name: &str) -> Result<HMODULE, String> {
    // SAFETY: the name is a valid HSTRING; LOAD_LIBRARY_SEARCH_SYSTEM32
    // keeps the search inside System32, so no planted DLL is picked up.
    unsafe { LoadLibraryExW(&HSTRING::from(name), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
        .map_err(|error| format!("{name} cannot be loaded ({error})"))
}

fn find(
    module: HMODULE,
    library: &str,
    name: PCSTR,
) -> Result<unsafe extern "system" fn() -> isize, String> {
    // SAFETY: `module` is a loaded module and `name` a NUL-terminated
    // ASCII literal.
    unsafe { GetProcAddress(module, name) }.ok_or_else(|| {
        // SAFETY: `name` is a NUL-terminated ASCII literal.
        let name = unsafe { name.to_string() }.unwrap_or_default();
        format!("{library} has no {name}")
    })
}

fn resolve() -> Result<MfFunctions, String> {
    let mfplat = load_system_library("mfplat.dll")?;
    let sensor_group = load_system_library("mfsensorgroup.dll")?;
    let startup = find(mfplat, "mfplat.dll", s!("MFStartup"))?;
    let shutdown = find(mfplat, "mfplat.dll", s!("MFShutdown"))?;
    let create = find(
        sensor_group,
        "mfsensorgroup.dll",
        s!("MFCreateVirtualCamera"),
    )?;
    // SAFETY: each pointer is the export of that name, whose documented
    // signature the target type spells out (mfapi.h, mfvirtualcamera.h).
    // The modules are never unloaded, so the pointers stay valid.
    unsafe {
        Ok(MfFunctions {
            startup: std::mem::transmute::<unsafe extern "system" fn() -> isize, StartupFn>(
                startup,
            ),
            shutdown: std::mem::transmute::<unsafe extern "system" fn() -> isize, ShutdownFn>(
                shutdown,
            ),
            create_virtual_camera: std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                CreateVirtualCameraFn,
            >(create),
        })
    }
}

/// The Media Foundation functions of this machine, resolved once.
pub(crate) fn media_foundation() -> Result<MfFunctions, String> {
    static FUNCTIONS: OnceLock<Result<MfFunctions, String>> = OnceLock::new();
    FUNCTIONS.get_or_init(resolve).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_reports_a_build_number_and_a_running_clock() {
        let build = os_build_number().expect("build number");
        assert!(build > 10_000, "{build}");
        let (a, b) = (now_100ns(), now_100ns());
        assert!(a > 0 && b >= a);
    }

    #[test]
    fn resolving_media_foundation_does_not_create_anything() {
        // Only LoadLibraryExW and GetProcAddress run here. The result
        // depends on the edition: report it rather than assert it.
        match media_foundation() {
            Ok(_) => println!("Media Foundation virtual camera API: present"),
            Err(reason) => println!("Media Foundation virtual camera API: {reason}"),
        }
    }
}
