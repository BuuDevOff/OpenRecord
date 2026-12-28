//! libva, loaded when a video needs it (ADR-0394).
//!
//! Never linked, so the app starts on a computer without it. Never
//! unloaded either: the drivers it loads start threads and register exit
//! handlers of their own.

use std::ffi::CStr;
use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use super::sys;

/// The system's libva 2, and the part that opens a display on a node.
const NAMES: [&str; 2] = ["libva.so.2", "libva-drm.so.2"];

macro_rules! library {
    ($($field:ident: $function:ident,)*) => {
        /// libva's functions.
        pub(super) struct Library {
            pub(super) get_display_drm: sys::vaGetDisplayDRM,
            $(pub(super) $field: sys::$function,)*
            // Loaded for as long as the process runs.
            _files: ManuallyDrop<[libloading::Library; 2]>,
        }

        impl Library {
            fn load() -> Result<Self, libloading::Error> {
                // SAFETY: libva's constructors only set up its own state.
                // Each type is the prototype of the function of that name
                // in libva 2's headers, which keeps its interface under
                // this soname; the libraries are never unloaded.
                unsafe {
                    let va = libloading::Library::new(NAMES[0])?;
                    let va_drm = libloading::Library::new(NAMES[1])?;
                    Ok(Self {
                        get_display_drm: *va_drm.get(b"vaGetDisplayDRM")?,
                        $($field: *va.get(stringify!($function).as_bytes())?,)*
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
    error_text: vaErrorStr,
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
    query_image_formats: vaQueryImageFormats,
    create_image: vaCreateImage,
    derive_image: vaDeriveImage,
    destroy_image: vaDestroyImage,
    get_image: vaGetImage,
}

impl Library {
    /// libva, loaded the first time it is asked for; `None` without it.
    pub(super) fn get() -> Option<&'static Self> {
        static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
        LIBRARY
            .get_or_init(|| {
                Self::load()
                    .inspect_err(|error| tracing::info!(%error, "libva cannot be loaded"))
                    .ok()
            })
            .as_ref()
    }

    /// `status` as a result; a failure of `doing` is logged.
    pub(super) fn check(
        &self,
        status: sys::VAStatus,
        doing: &'static str,
    ) -> Result<(), &'static str> {
        if status == sys::VA_STATUS_SUCCESS {
            return Ok(());
        }
        // SAFETY: takes any status and returns a constant string of libva,
        // or null.
        let text = unsafe {
            let text = (self.error_text)(status);
            (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy())
        };
        let text = text.unwrap_or_default();
        tracing::debug!(status, %text, doing, "a VA-API call failed");
        Err(doing)
    }
}
