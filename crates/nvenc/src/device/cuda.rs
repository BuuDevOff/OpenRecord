//! Linux: sessions on a CUDA context (ADR-0401).

use std::ffi::c_void;
use std::sync::Arc;

use openrecord_application::ports::encoding::EncoderError;

use crate::cuda::{Context, CudaDevice, Entered};
use crate::sys;

/// What an encoder is opened on.
pub(crate) type Device = CudaDevice;

/// The context, current on this thread.
pub(crate) type Guard<'a> = Entered<'a>;

/// The `NV_ENC_DEVICE_TYPE` of [`Attached::raw`].
pub(crate) const DEVICE_TYPE: u32 = sys::DEVICE_TYPE_CUDA;

/// The name of `device`, for the user.
pub(crate) fn description(device: &Device) -> &str {
    device.name()
}

/// Why NVENC is not asked about `device`: never, CUDA lists only NVIDIA's.
pub(crate) const fn refusal(_device: &Device) -> Option<String> {
    None
}

/// A device with its context, kept alive for a session.
#[derive(Debug, Clone)]
pub(crate) struct Attached {
    device: Arc<Device>,
    context: Arc<Context>,
}

impl Attached {
    pub(crate) fn new(device: &Arc<Device>) -> Result<Self, EncoderError> {
        Ok(Self {
            device: Arc::clone(device),
            context: device.context()?,
        })
    }

    pub(crate) fn device(&self) -> &Arc<Device> {
        &self.device
    }

    /// The `CUcontext`, alive as long as this.
    pub(crate) fn raw(&self) -> *mut c_void {
        self.context.raw()
    }

    /// Make the context current on this thread for calls on inputs.
    pub(crate) fn lock(&self) -> Guard<'_> {
        self.context.enter()
    }

    /// The same for the other calls.
    pub(crate) fn enter(&self) -> Entered<'_> {
        self.context.enter()
    }

    /// Why `guard` does not hold this context.
    pub(crate) fn check(&self, guard: &Guard<'_>) -> Result<(), String> {
        if guard.is_of(&self.context) {
            Ok(())
        } else {
            Err("the CUDA context of the session is not current".into())
        }
    }

    /// A lost card is told by the status of the calls, not here.
    #[allow(clippy::unused_self)] // As on Windows.
    pub(crate) const fn is_lost(&self) -> bool {
        false
    }
}
