//! The NVIDIA driver's CUDA and its video decoding, loaded when a video
//! needs them (ADR-0407).
//!
//! Never linked, so the app starts on a computer without them, and never
//! unloaded. `openrecord-nvenc` loads CUDA the same way for its encoder;
//! adapters do not depend on one another, so the few functions both need
//! are declared twice.

use std::ffi::{c_int, c_uint, c_void};
use std::mem::ManuallyDrop;
use std::sync::OnceLock;

use super::sys::{self, DevicePtr, Handle, RawDevice, Status};

/// The driver's CUDA, and its decoder of videos.
const NAMES: [&str; 2] = ["libcuda.so.1", "libnvcuvid.so.1"];

macro_rules! library {
    (
        cuda { $($cuda:ident = $cuda_name:literal: fn($($cuda_type:ty),*);)* }
        cuvid { $($cuvid:ident = $cuvid_name:literal: fn($($cuvid_type:ty),*);)* }
    ) => {
        /// The functions of both libraries.
        pub(super) struct Library {
            $(pub(super) $cuda: unsafe extern "C" fn($($cuda_type),*) -> Status,)*
            $(pub(super) $cuvid: unsafe extern "C" fn($($cuvid_type),*) -> Status,)*
            // Loaded for as long as the process runs.
            _files: ManuallyDrop<[libloading::Library; 2]>,
        }

        impl Library {
            /// A driver too old to have every function is an error too.
            fn load() -> Result<Self, libloading::Error> {
                // SAFETY: loading the libraries of the installed driver
                // runs no more than their initializers. Each type is the
                // signature the sources of `sys` give for that name, and
                // the libraries are never unloaded.
                unsafe {
                    let cuda = libloading::Library::new(NAMES[0])?;
                    let cuvid = libloading::Library::new(NAMES[1])?;
                    Ok(Self {
                        $($cuda: *cuda.get($cuda_name.as_bytes())?,)*
                        $($cuvid: *cuvid.get($cuvid_name.as_bytes())?,)*
                        _files: ManuallyDrop::new([cuda, cuvid]),
                    })
                }
            }
        }
    };
}

library! {
    cuda {
        init = "cuInit": fn(c_uint);
        device_count = "cuDeviceGetCount": fn(*mut c_int);
        device = "cuDeviceGet": fn(*mut RawDevice, c_int);
        context_create = "cuCtxCreate_v2": fn(*mut Handle, c_uint, RawDevice);
        context_destroy = "cuCtxDestroy_v2": fn(Handle);
        context_push = "cuCtxPushCurrent_v2": fn(Handle);
        context_pop = "cuCtxPopCurrent_v2": fn(*mut Handle);
        copy_to_memory = "cuMemcpyDtoH_v2": fn(*mut c_void, DevicePtr, usize);
    }
    cuvid {
        decoder_caps = "cuvidGetDecoderCaps": fn(*mut sys::CUVIDDECODECAPS);
        create_decoder = "cuvidCreateDecoder": fn(*mut Handle, *mut sys::CUVIDDECODECREATEINFO);
        destroy_decoder = "cuvidDestroyDecoder": fn(Handle);
        decode_picture = "cuvidDecodePicture": fn(Handle, *mut sys::PictureStart);
        map_frame = "cuvidMapVideoFrame64":
            fn(Handle, c_int, *mut DevicePtr, *mut c_uint, *mut sys::CUVIDPROCPARAMS);
        unmap_frame = "cuvidUnmapVideoFrame64": fn(Handle, DevicePtr);
        create_parser = "cuvidCreateVideoParser": fn(*mut Handle, *mut sys::CUVIDPARSERPARAMS);
        parse = "cuvidParseVideoData": fn(Handle, *mut sys::CUVIDSOURCEDATAPACKET);
        destroy_parser = "cuvidDestroyVideoParser": fn(Handle);
    }
}

impl Library {
    /// Both libraries, loaded and started the first time they are asked
    /// for; `None` without them.
    pub(super) fn get() -> Option<&'static Self> {
        static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
        LIBRARY
            .get_or_init(|| {
                let library = Self::load()
                    .inspect_err(|error| {
                        tracing::info!(%error, "NVIDIA's video decoder cannot be loaded");
                    })
                    .ok()?;
                // SAFETY: the flags must be 0.
                check(unsafe { (library.init)(0) }, "starting CUDA").ok()?;
                Some(library)
            })
            .as_ref()
    }
}

/// `status` as a result; a failure of `doing` is logged.
pub(super) fn check(status: Status, doing: &'static str) -> Result<(), &'static str> {
    if status == sys::SUCCESS {
        return Ok(());
    }
    tracing::debug!(status, doing, "a call to NVIDIA's driver failed");
    Err(doing)
}
