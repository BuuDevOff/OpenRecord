//! The library in System32, through `LoadLibraryExW` restricted to it.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::CStr;

use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// Where a library is looked for, in an error.
pub(super) const WHERE: &str = "in System32";

/// A library, loaded for the life of the process.
pub(super) struct Module(HMODULE);

impl Module {
    /// Load `name`, a bare file name, or say why it cannot be.
    pub(super) fn load(name: &str) -> Result<Self, String> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the
        // call; the search is restricted to System32. The module is never
        // freed, so its entry points stay valid for the process.
        unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map(Self)
            .map_err(|error| error.message())
    }

    /// The entry point `name`, `None` when the library has none.
    ///
    /// # Safety
    ///
    /// `F` must be the function pointer type of that entry point.
    pub(super) unsafe fn entry<F: Copy>(&self, name: &CStr) -> Option<F> {
        const { assert!(size_of::<F>() == size_of::<unsafe extern "system" fn() -> isize>()) };
        // SAFETY: a loaded module and a NUL-terminated ANSI string.
        let entry = unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) }?;
        // SAFETY: `F` is a function pointer type of the same size (checked
        // above), the entry point's own by this function's contract, which
        // is how `GetProcAddress` results are used.
        Some(unsafe { std::mem::transmute_copy(&entry) })
    }
}
