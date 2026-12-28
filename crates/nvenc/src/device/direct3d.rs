//! Windows: sessions on the pipeline's shared Direct3D 11 device.

use std::ffi::c_void;
use std::sync::Arc;

use openrecord_application::ports::encoding::EncoderError;
use openrecord_gpu::d3d11::{ContextGuard, D3d11Device, NVIDIA_VENDOR_ID};
use windows::core::Interface;

use crate::sys;

/// What an encoder is opened on.
pub(crate) type Device = D3d11Device;

/// Proof that no other thread uses the immediate context.
pub(crate) type Guard<'a> = ContextGuard<'a>;

/// The `NV_ENC_DEVICE_TYPE` of [`Attached::raw`].
pub(crate) const DEVICE_TYPE: u32 = sys::DEVICE_TYPE_DIRECTX;

/// The name of `device`, for the user.
pub(crate) fn description(device: &Device) -> &str {
    &device.adapter().description
}

/// Why NVENC is not asked about `device`, if it is not.
pub(crate) fn refusal(device: &Device) -> Option<String> {
    (device.adapter().vendor_id != NVIDIA_VENDOR_ID).then(|| {
        format!(
            "NVENC needs an NVIDIA GPU; the device runs on {}",
            device.adapter().description
        )
    })
}

/// A device kept alive for a session.
#[derive(Debug, Clone)]
pub(crate) struct Attached {
    device: Arc<Device>,
}

/// Nothing to enter: a Direct3D 11 device belongs to no thread.
pub(crate) struct Entered;

impl Attached {
    #[allow(clippy::unnecessary_wraps)] // As on Linux, where a context is made.
    pub(crate) fn new(device: &Arc<Device>) -> Result<Self, EncoderError> {
        Ok(Self {
            device: Arc::clone(device),
        })
    }

    pub(crate) fn device(&self) -> &Arc<Device> {
        &self.device
    }

    /// The `ID3D11Device`, alive as long as this.
    pub(crate) fn raw(&self) -> *mut c_void {
        self.device.device().as_raw()
    }

    /// Take the immediate context.
    pub(crate) fn lock(&self) -> Guard<'_> {
        self.device.lock_context()
    }

    /// What calls that touch no input need on this thread.
    #[allow(clippy::unused_self)] // As on Linux.
    pub(crate) const fn enter(&self) -> Entered {
        Entered
    }

    /// Why `guard` does not hold this device.
    pub(crate) fn check(&self, guard: &Guard<'_>) -> Result<(), String> {
        if guard.device().id() == self.device.id() {
            return Ok(());
        }
        Err(format!(
            "the context guard of {} was given for a session on {}",
            guard.device().id(),
            self.device.id()
        ))
    }

    /// Whether the device reports its removal.
    pub(crate) fn is_lost(&self) -> bool {
        self.device.removed_reason().is_err()
    }
}
