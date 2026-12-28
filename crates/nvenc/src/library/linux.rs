//! The libraries of the NVIDIA driver, through the system's loader.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::CStr;

/// Where a library is looked for, in an error.
pub(super) const WHERE: &str = "on this system";

/// A library, loaded for the life of the process.
pub(crate) struct Module(&'static libloading::Library);

impl Module {
    /// Load `name`, a bare file name, or say why it cannot be.
    pub(crate) fn load(name: &str) -> Result<Self, String> {
        // SAFETY: loading a library of the installed NVIDIA driver runs no
        // more than its initializers, as linking to it would.
        let library =
            unsafe { libloading::Library::new(name) }.map_err(|error| error.to_string())?;
        // Never unloaded: its entry points stay valid for the process.
        Ok(Self(Box::leak(Box::new(library))))
    }

    /// The entry point `name`, `None` when the library has none.
    ///
    /// # Safety
    ///
    /// `F` must be the function pointer type of that entry point.
    pub(crate) unsafe fn entry<F: Copy>(&self, name: &CStr) -> Option<F> {
        // SAFETY: `F` is the entry point's type by this function's contract.
        unsafe { self.0.get::<F>(name.to_bytes_with_nul()) }
            .ok()
            .map(|entry| *entry)
    }
}
