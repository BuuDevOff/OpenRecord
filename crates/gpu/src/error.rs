//! Errors of the GPU interop layer.

use thiserror::Error;

/// `DXGI_ERROR_DEVICE_REMOVED`: the GPU was physically removed, its driver
/// was upgraded, or the device was removed for another reason that
/// `GetDeviceRemovedReason` reports.
pub const DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887A_0005_u32.cast_signed();
/// `DXGI_ERROR_DEVICE_HUNG`: the device stopped responding to commands.
pub const DXGI_ERROR_DEVICE_HUNG: i32 = 0x887A_0006_u32.cast_signed();
/// `DXGI_ERROR_DEVICE_RESET`: the device failed because of a badly formed
/// command and was reset.
pub const DXGI_ERROR_DEVICE_RESET: i32 = 0x887A_0007_u32.cast_signed();
/// `DXGI_ERROR_DRIVER_INTERNAL_ERROR`: the driver hit an internal error.
pub const DXGI_ERROR_DRIVER_INTERNAL_ERROR: i32 = 0x887A_0020_u32.cast_signed();

/// Whether `hresult` means the device is gone and every object made from it
/// must be recreated (the codes `GetDeviceRemovedReason` reports).
#[must_use]
pub fn is_device_lost_code(hresult: i32) -> bool {
    matches!(
        hresult,
        DXGI_ERROR_DEVICE_REMOVED
            | DXGI_ERROR_DEVICE_HUNG
            | DXGI_ERROR_DEVICE_RESET
            | DXGI_ERROR_DRIVER_INTERNAL_ERROR
    )
}

/// Errors of the GPU interop layer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GpuError {
    /// No adapter matches the requested preference.
    #[error("no GPU adapter matches: {0}")]
    NoAdapter(String),
    /// The device was removed or reset. Every object made from it is lost;
    /// `hresult` is the reason `GetDeviceRemovedReason` reported, or the
    /// failing call's own code.
    #[error("GPU device removed (HRESULT {hresult:#010x}) during {call}")]
    DeviceRemoved {
        /// The call that failed or detected the removal.
        call: &'static str,
        /// The removal reason.
        hresult: i32,
    },
    /// The Vulkan or Metal device was lost, as a driver reset or a card
    /// unplugged leaves it. Every object made from it is lost.
    #[error("GPU device lost during {call}: {reason}")]
    DeviceLost {
        /// The call that failed or detected the loss.
        call: &'static str,
        /// The driver's words.
        reason: String,
    },
    /// A texture pool reached its cap: every texture is still held
    /// downstream.
    #[error("texture pool exhausted: {in_use} textures in use, cap {max}")]
    PoolExhausted {
        /// Textures of the current generation still held.
        in_use: usize,
        /// The pool's cap.
        max: usize,
    },
    /// A resource belongs to another device or backend than the one using
    /// it.
    #[error("wrong device: {0}")]
    WrongDevice(String),
    /// A request the layer cannot honour (zero size, unsupported format).
    #[error("invalid request: {0}")]
    Invalid(String),
    /// Any other Vulkan or Metal failure.
    #[error("{call} failed: {message}")]
    Backend {
        /// What was being done.
        call: &'static str,
        /// The error, as the graphics layer words it.
        message: String,
    },
    /// Any other Direct3D or DXGI failure.
    #[error("{call} failed (HRESULT {hresult:#010x}): {message}")]
    Api {
        /// The failing call.
        call: &'static str,
        /// Its result code.
        hresult: i32,
        /// The system's description of the code.
        message: String,
    },
}

impl GpuError {
    /// Whether the error means the device is lost.
    #[must_use]
    pub fn is_device_lost(&self) -> bool {
        matches!(self, Self::DeviceRemoved { .. } | Self::DeviceLost { .. })
    }

    /// The error for `call` failing with `hresult`: [`Self::DeviceRemoved`]
    /// when the code says the device is gone, [`Self::Api`] otherwise.
    #[must_use]
    pub fn from_hresult(call: &'static str, hresult: i32, message: impl Into<String>) -> Self {
        if is_device_lost_code(hresult) {
            Self::DeviceRemoved { call, hresult }
        } else {
            Self::Api {
                call,
                hresult,
                message: message.into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_loss_codes_are_classified() {
        for code in [
            DXGI_ERROR_DEVICE_REMOVED,
            DXGI_ERROR_DEVICE_HUNG,
            DXGI_ERROR_DEVICE_RESET,
            DXGI_ERROR_DRIVER_INTERNAL_ERROR,
        ] {
            assert!(is_device_lost_code(code), "{code:#x}");
            let error = GpuError::from_hresult("Map", code, "lost");
            assert!(error.is_device_lost());
            assert_eq!(
                error,
                GpuError::DeviceRemoved {
                    call: "Map",
                    hresult: code
                }
            );
        }
        // E_INVALIDARG, E_OUTOFMEMORY and DXGI_ERROR_INVALID_CALL are not.
        for code in [
            0x8007_0057_u32.cast_signed(),
            0x8007_000E_u32.cast_signed(),
            0x887A_0001_u32.cast_signed(),
        ] {
            assert!(!is_device_lost_code(code), "{code:#x}");
            assert!(!GpuError::from_hresult("CreateTexture2D", code, "x").is_device_lost());
        }
    }

    #[test]
    fn messages_name_the_call_and_the_code() {
        let error = GpuError::from_hresult(
            "CreateTexture2D",
            0x8007_000E_u32.cast_signed(),
            "out of memory",
        );
        assert_eq!(
            error.to_string(),
            "CreateTexture2D failed (HRESULT 0x8007000e): out of memory"
        );
        let removed = GpuError::from_hresult("Flush", DXGI_ERROR_DEVICE_REMOVED, "");
        assert_eq!(
            removed.to_string(),
            "GPU device removed (HRESULT 0x887a0005) during Flush"
        );
    }
}
