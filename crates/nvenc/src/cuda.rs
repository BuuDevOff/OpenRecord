//! The few CUDA driver functions a session on Linux needs (ADR-0401).
//!
//! NVENC takes a CUDA context where Windows gives it a Direct3D 11 device.
//! `libcuda.so.1` ships with the NVIDIA driver, as NVENC's library does,
//! and is loaded the same way; nothing of the CUDA toolkit is used. The
//! context holds no memory of ours: pictures go through NVENC's own input
//! buffers.
//!
//! # Sources
//!
//! The signatures, the types and the two values used come from the
//! documentation of the crate `cust_raw` 0.11.3 (MIT OR Apache-2.0), read on
//! docs.rs: <https://docs.rs/cust_raw/0.11.3/cust_raw/>. It is not a
//! dependency.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::fmt;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use openrecord_application::ports::encoding::EncoderError;

use crate::library::Module;

/// File name of the CUDA library of the NVIDIA driver.
pub const LIBRARY_NAME: &str = "libcuda.so.1";

/// `CUresult`.
type Status = c_int;
/// `CUdevice`.
type RawDevice = c_int;
/// `CUcontext`.
type RawContext = *mut c_void;

/// `CUDA_SUCCESS`.
const SUCCESS: Status = 0;
/// `CUDA_ERROR_NO_DEVICE`.
const NO_DEVICE: Status = 100;
/// `CU_CTX_SCHED_BLOCKING_SYNC`: a thread that waits for the card sleeps.
const SCHED_BLOCKING_SYNC: c_uint = 4;

/// Why CUDA, and NVENC with it, cannot be used on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CudaError {
    /// The library is not installed: no NVIDIA driver.
    NotFound {
        /// The library looked for.
        name: String,
        /// The system's message.
        reason: String,
    },
    /// The library lacks an entry point.
    MissingEntryPoint(&'static str),
    /// The driver runs and lists no such card.
    NoCard,
    /// A call failed.
    Call {
        /// The entry point.
        call: &'static str,
        /// Its `CUresult`.
        status: i32,
    },
}

impl fmt::Display for CudaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NVENC is not available: ")?;
        match self {
            Self::NotFound { name, reason } => write!(
                f,
                "{name} was not found on this system (an NVIDIA driver is required): {reason}"
            ),
            Self::MissingEntryPoint(entry) => write!(f, "{LIBRARY_NAME} has no {entry}"),
            Self::NoCard => f.write_str("the NVIDIA driver lists no such graphics card"),
            Self::Call { call, status } => write!(f, "{call} failed with CUDA error {status}"),
        }
    }
}

impl std::error::Error for CudaError {}

impl From<CudaError> for EncoderError {
    fn from(error: CudaError) -> Self {
        Self::InitializationFailed(error.to_string())
    }
}

/// Declares the entry points with their C signatures, and loads them all.
macro_rules! functions {
    ($($field:ident = $name:literal: fn($($argument:ty),*);)*) => {
        /// The entry points of the loaded library.
        #[derive(Debug)]
        pub(crate) struct Cuda {
            $($field: unsafe extern "C" fn($($argument),*) -> Status,)*
        }

        impl Cuda {
            fn load(name: &str) -> Result<Self, CudaError> {
                let module = Module::load(name).map_err(|reason| CudaError::NotFound {
                    name: name.to_owned(),
                    reason,
                })?;
                Ok(Self {
                    $($field: {
                        let symbol = const {
                            match CStr::from_bytes_with_nul(concat!($name, "\0").as_bytes()) {
                                Ok(symbol) => symbol,
                                Err(_) => panic!("a name without NUL"),
                            }
                        };
                        // SAFETY: the signature declared for this name is
                        // the one of the module's source.
                        unsafe { module.entry(symbol) }
                            .ok_or(CudaError::MissingEntryPoint($name))?
                    },)*
                })
            }
        }
    };
}

functions! {
    init = "cuInit": fn(c_uint);
    device_count = "cuDeviceGetCount": fn(*mut c_int);
    device = "cuDeviceGet": fn(*mut RawDevice, c_int);
    device_name = "cuDeviceGetName": fn(*mut c_char, c_int, RawDevice);
    context_create = "cuCtxCreate_v2": fn(*mut RawContext, c_uint, RawDevice);
    context_destroy = "cuCtxDestroy_v2": fn(RawContext);
    context_push = "cuCtxPushCurrent_v2": fn(RawContext);
    context_pop = "cuCtxPopCurrent_v2": fn(*mut RawContext);
}

fn check(call: &'static str, status: Status) -> Result<(), CudaError> {
    match status {
        SUCCESS => Ok(()),
        NO_DEVICE => Err(CudaError::NoCard),
        status => Err(CudaError::Call { call, status }),
    }
}

/// The CUDA library of this computer. A successful load is kept for the
/// process; a failed one is tried again on the next call. No card is asked
/// for.
pub(crate) fn library() -> Result<&'static Cuda, CudaError> {
    static LIBRARY: OnceLock<Cuda> = OnceLock::new();
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let loaded = Cuda::load(LIBRARY_NAME)?;
    Ok(LIBRARY.get_or_init(|| loaded))
}

/// An NVIDIA card, as the CUDA driver lists it.
///
/// Its context takes memory of the card, so it exists only while an encoder
/// or a probe uses it; those of one device share it.
#[derive(Debug)]
pub struct CudaDevice {
    cuda: &'static Cuda,
    device: RawDevice,
    name: String,
    context: Mutex<Weak<Context>>,
}

impl CudaDevice {
    /// The first card called `name`, or the first card of all without a
    /// name.
    ///
    /// # Errors
    ///
    /// Why there is none: no driver, or no such card.
    pub fn create(name: Option<&str>) -> Result<Arc<Self>, CudaError> {
        let cuda = library()?;
        // SAFETY: the flags must be 0; calling it again is allowed.
        check("cuInit", unsafe { (cuda.init)(0) })?;
        let mut count = 0;
        // SAFETY: a valid out-parameter.
        check("cuDeviceGetCount", unsafe {
            (cuda.device_count)(&raw mut count)
        })?;
        for ordinal in 0..count {
            let mut device = 0;
            // SAFETY: a valid out-parameter and an ordinal below the count.
            check("cuDeviceGet", unsafe {
                (cuda.device)(&raw mut device, ordinal)
            })?;
            let found = device_name(cuda, device)?;
            if name.is_none_or(|name| name == found) {
                return Ok(Arc::new(Self {
                    cuda,
                    device,
                    name: found,
                    context: Mutex::new(Weak::new()),
                }));
            }
        }
        Err(CudaError::NoCard)
    }

    /// Its name, such as "NVIDIA GeForce RTX 3090 Ti".
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The context in use, or a new one.
    pub(crate) fn context(&self) -> Result<Arc<Context>, CudaError> {
        let mut shared = self.context.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(context) = shared.upgrade() {
            return Ok(context);
        }
        let context = Arc::new(Context::create(self.cuda, self.device)?);
        *shared = Arc::downgrade(&context);
        Ok(context)
    }
}

fn device_name(cuda: &Cuda, device: RawDevice) -> Result<String, CudaError> {
    let mut name = [0_u8; 256];
    // SAFETY: a buffer of the length given, and a device the driver listed.
    check("cuDeviceGetName", unsafe {
        (cuda.device_name)(name.as_mut_ptr().cast(), 256, device)
    })?;
    Ok(
        CStr::from_bytes_until_nul(&name)
            .map_or_default(|name| name.to_string_lossy().into_owned()),
    )
}

/// A CUDA context, destroyed with its last user.
#[derive(Debug)]
pub(crate) struct Context {
    cuda: &'static Cuda,
    raw: RawContext,
}

// SAFETY: the handle is opaque, and the CUDA driver allows a context to be
// used and destroyed from any thread, several at once.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

impl Context {
    fn create(cuda: &'static Cuda, device: RawDevice) -> Result<Self, CudaError> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a valid out-parameter and a device the driver listed.
        check("cuCtxCreate_v2", unsafe {
            (cuda.context_create)(&raw mut raw, SCHED_BLOCKING_SYNC, device)
        })?;
        let context = Self { cuda, raw };
        let mut current = std::ptr::null_mut();
        // The new context is current on this thread, which may not be the
        // one that encodes: each section makes it current for itself.
        // SAFETY: a valid out-parameter.
        check("cuCtxPopCurrent_v2", unsafe {
            (cuda.context_pop)(&raw mut current)
        })?;
        Ok(context)
    }

    pub(crate) const fn raw(&self) -> RawContext {
        self.raw
    }

    /// Make the context current on this thread until the result is dropped.
    pub(crate) fn enter(&self) -> Entered<'_> {
        // SAFETY: a live context; the push is undone when `Entered` drops,
        // on this thread, as it is not `Send`.
        let status = unsafe { (self.cuda.context_push)(self.raw) };
        if status != SUCCESS {
            tracing::warn!(status, "cuCtxPushCurrent_v2 failed");
        }
        Entered {
            context: self,
            pushed: status == SUCCESS,
            _thread: PhantomData,
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: destroyed once, after every session on it: each holds a
        // reference to this context until its encoder is destroyed.
        let status = unsafe { (self.cuda.context_destroy)(self.raw) };
        if status != SUCCESS {
            tracing::warn!(status, "cuCtxDestroy_v2 failed");
        }
    }
}

/// A context that is current on this thread.
#[derive(Debug)]
pub(crate) struct Entered<'a> {
    context: &'a Context,
    pushed: bool,
    /// Popped on the thread that pushed: not `Send`.
    _thread: PhantomData<*const ()>,
}

impl Entered<'_> {
    /// Whether `context` was made current.
    pub(crate) fn is_of(&self, context: &Context) -> bool {
        self.pushed && self.context.raw == context.raw
    }
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        if !self.pushed {
            return;
        }
        let mut popped = std::ptr::null_mut();
        // SAFETY: a valid out-parameter; this thread pushed the context.
        let status = unsafe { (self.context.cuda.context_pop)(&raw mut popped) };
        if status != SUCCESS {
            tracing::warn!(status, "cuCtxPopCurrent_v2 failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_gives_a_clear_initialization_error() {
        let error = Cuda::load("libopenrecord-no-such-cuda.so.1").unwrap_err();
        assert!(matches!(error, CudaError::NotFound { .. }), "{error:?}");
        let message = EncoderError::from(error).to_string();
        assert!(
            message.starts_with(
                "encoder init failed: NVENC is not available: \
                 libopenrecord-no-such-cuda.so.1 was not found on this system"
            ),
            "{message}"
        );
    }

    #[test]
    fn a_driver_without_a_card_is_told_apart_from_a_failed_call() {
        assert_eq!(check("cuInit", SUCCESS), Ok(()));
        assert_eq!(check("cuInit", NO_DEVICE), Err(CudaError::NoCard));
        assert_eq!(
            check("cuInit", 999).unwrap_err().to_string(),
            "NVENC is not available: cuInit failed with CUDA error 999"
        );
    }

    /// Passes on machines without an NVIDIA driver too: it only reports
    /// what it finds.
    #[test]
    fn the_installed_library_is_loaded_or_reported_absent() {
        match library() {
            Ok(_) => println!("{LIBRARY_NAME} is installed"),
            Err(error @ CudaError::NotFound { .. }) => println!("SKIPPED: {error}"),
            Err(error) => panic!("{error}"),
        }
    }
}
