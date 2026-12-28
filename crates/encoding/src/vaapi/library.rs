//! libva, loaded when an encoder is looked for (ADR-0388).
//!
//! Never linked, so the app starts on a computer without it. Never
//! unloaded either: the drivers it loads start threads and register exit
//! handlers of their own.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{CStr, OsString};
use std::mem::ManuallyDrop;

use openrecord_application::ports::encoding::{BackendId, EncoderError};

use super::choice::{VaAbsence, VAAPI_BACKEND_ID};
use super::sys;

/// The files libva is loaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryNames {
    /// `libva`.
    pub va: OsString,
    /// `libva-drm`, which opens a display on a render node.
    pub va_drm: OsString,
}

impl Default for LibraryNames {
    /// The system's libva 2.
    fn default() -> Self {
        Self {
            va: "libva.so.2".into(),
            va_drm: "libva-drm.so.2".into(),
        }
    }
}

macro_rules! library {
    ($($field:ident: $function:ident,)*) => {
        /// libva's functions.
        pub struct Library {
            pub get_display_drm: sys::vaGetDisplayDRM,
            $(pub $field: sys::$function,)*
            // Loaded for as long as the process runs.
            _files: ManuallyDrop<[libloading::Library; 2]>,
        }

        impl Library {
            /// Load libva from `names`.
            pub fn load(names: &LibraryNames) -> Result<Self, VaAbsence> {
                let va = open(&names.va)?;
                let va_drm = open(&names.va_drm)?;
                // SAFETY: each type is the prototype of the function of
                // that name in libva 2's headers, which keeps its interface
                // under this soname; the libraries are never unloaded.
                unsafe {
                    Ok(Self {
                        get_display_drm: function(&va_drm, "vaGetDisplayDRM")?,
                        $($field: function(&va, stringify!($function))?,)*
                        _files: ManuallyDrop::new([va, va_drm]),
                    })
                }
            }
        }
    };
}

library! {
    set_error_callback: vaSetErrorCallback,
    set_info_callback: vaSetInfoCallback,
    initialize: vaInitialize,
    terminate: vaTerminate,
    error_text: vaErrorStr,
    vendor: vaQueryVendorString,
    max_profiles: vaMaxNumProfiles,
    max_entrypoints: vaMaxNumEntrypoints,
    max_image_formats: vaMaxNumImageFormats,
    query_profiles: vaQueryConfigProfiles,
    query_entrypoints: vaQueryConfigEntrypoints,
    get_config_attributes: vaGetConfigAttributes,
    create_config: vaCreateConfig,
    destroy_config: vaDestroyConfig,
    create_surfaces: vaCreateSurfaces,
    destroy_surfaces: vaDestroySurfaces,
    create_context: vaCreateContext,
    destroy_context: vaDestroyContext,
    create_buffer: vaCreateBuffer,
    destroy_buffer: vaDestroyBuffer,
    map_buffer: vaMapBuffer,
    unmap_buffer: vaUnmapBuffer,
    begin_picture: vaBeginPicture,
    render_picture: vaRenderPicture,
    end_picture: vaEndPicture,
    sync_surface: vaSyncSurface,
    query_surface_status: vaQuerySurfaceStatus,
    query_image_formats: vaQueryImageFormats,
    create_image: vaCreateImage,
    derive_image: vaDeriveImage,
    destroy_image: vaDestroyImage,
    put_image: vaPutImage,
}

fn open(name: &OsString) -> Result<libloading::Library, VaAbsence> {
    // SAFETY: libva's constructors only set up its own state.
    unsafe { libloading::Library::new(name) }.map_err(|error| VaAbsence::Library {
        name: name.to_string_lossy().into_owned(),
        reason: error.to_string(),
    })
}

/// The function `name` of `library`.
///
/// # Safety
///
/// `F` is the function's pointer type, and the library is never unloaded.
unsafe fn function<F: Copy>(library: &libloading::Library, name: &str) -> Result<F, VaAbsence> {
    // SAFETY: the caller's contract.
    unsafe { library.get::<F>(name.as_bytes()) }
        .map(|symbol| *symbol)
        .map_err(|error| VaAbsence::Library {
            name: name.to_owned(),
            reason: error.to_string(),
        })
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library").finish_non_exhaustive()
    }
}

impl Library {
    /// What libva says of `status`.
    pub fn text(&self, status: sys::VAStatus) -> String {
        // SAFETY: takes any status and returns a constant string of libva,
        // or null.
        let text = unsafe {
            let text = (self.error_text)(status);
            (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
        };
        format!("{} ({status:#x})", text.unwrap_or_default())
    }

    /// `status` as the port's error, after `doing`.
    pub fn check(&self, status: sys::VAStatus, doing: &str) -> Result<(), EncoderError> {
        if status == sys::VA_STATUS_SUCCESS {
            return Ok(());
        }
        Err(backend_error(format!("{doing}: {}", self.text(status))))
    }
}

/// An error of this backend.
pub fn backend_error(message: String) -> EncoderError {
    EncoderError::BackendError {
        backend: BackendId::new(VAAPI_BACKEND_ID),
        message,
    }
}
