//! `NVENCSTATUS` codes and their mapping to the encoder port's errors
//! (ADR-0018).
//!
//! The values and names follow the `NVENCSTATUS` enum of NVIDIA's header,
//! checked against the `bindgen` output of `nvidia-video-codec-sdk` 0.4.0
//! (API 12.1; see `sys.rs` for the sources). `nvenc` 0.1.0 orders
//! `INVALID_EVENT` and `INVALID_PARAM` differently in its two enums; the
//! `bindgen` values (7 and 8) are used.

use openrecord_application::ports::encoding::{BackendId, EncoderError};

use crate::NVENC_BACKEND_ID;

/// `NVENCSTATUS` values returned by every NVENC entry point.
pub mod status {
    /// The call succeeded.
    pub const SUCCESS: i32 = 0;
    /// No encode-capable device was detected.
    pub const NO_ENCODE_DEVICE: i32 = 1;
    /// The device passed to the API is not supported.
    pub const UNSUPPORTED_DEVICE: i32 = 2;
    /// The encoder device passed to the API is invalid.
    pub const INVALID_ENCODERDEVICE: i32 = 3;
    /// The device passed to the API is invalid.
    pub const INVALID_DEVICE: i32 = 4;
    /// The device no longer exists and must be recreated.
    pub const DEVICE_NOT_EXIST: i32 = 5;
    /// A pointer passed to the API is invalid.
    pub const INVALID_PTR: i32 = 6;
    /// A completion event passed to the API is invalid.
    pub const INVALID_EVENT: i32 = 7;
    /// A parameter passed to the API is invalid.
    pub const INVALID_PARAM: i32 = 8;
    /// The call was made in the wrong sequence.
    pub const INVALID_CALL: i32 = 9;
    /// The API ran out of memory.
    pub const OUT_OF_MEMORY: i32 = 10;
    /// The encoder was not initialized or initialization failed.
    pub const ENCODER_NOT_INITIALIZED: i32 = 11;
    /// An unsupported parameter was passed.
    pub const UNSUPPORTED_PARAM: i32 = 12;
    /// A lock on a bitstream buffer could not be taken without waiting.
    pub const LOCK_BUSY: i32 = 13;
    /// A buffer passed to the API is too small.
    pub const NOT_ENOUGH_BUFFER: i32 = 14;
    /// A structure version does not match the driver's.
    pub const INVALID_VERSION: i32 = 15;
    /// Mapping an input resource failed.
    pub const MAP_FAILED: i32 = 16;
    /// The picture was queued; more input is needed before output.
    pub const NEED_MORE_INPUT: i32 = 17;
    /// The hardware encoder is busy.
    pub const ENCODER_BUSY: i32 = 18;
    /// A completion event was not registered.
    pub const EVENT_NOT_REGISTERD: i32 = 19;
    /// An unknown internal error.
    pub const GENERIC: i32 = 20;
    /// The client key is not valid for this feature.
    pub const INCOMPATIBLE_CLIENT_KEY: i32 = 21;
    /// The feature is not implemented in this driver.
    pub const UNIMPLEMENTED: i32 = 22;
    /// Registering a resource failed.
    pub const RESOURCE_REGISTER_FAILED: i32 = 23;
    /// The resource was not registered.
    pub const RESOURCE_NOT_REGISTERED: i32 = 24;
    /// The resource was not mapped.
    pub const RESOURCE_NOT_MAPPED: i32 = 25;
    /// More output buffers are needed.
    pub const NEED_MORE_OUTPUT: i32 = 26;
}

/// The name of a status code, spelled as in the NVENC header.
#[must_use]
pub fn status_name(code: i32) -> &'static str {
    const NAMES: [&str; 27] = [
        "NV_ENC_SUCCESS",
        "NV_ENC_ERR_NO_ENCODE_DEVICE",
        "NV_ENC_ERR_UNSUPPORTED_DEVICE",
        "NV_ENC_ERR_INVALID_ENCODERDEVICE",
        "NV_ENC_ERR_INVALID_DEVICE",
        "NV_ENC_ERR_DEVICE_NOT_EXIST",
        "NV_ENC_ERR_INVALID_PTR",
        "NV_ENC_ERR_INVALID_EVENT",
        "NV_ENC_ERR_INVALID_PARAM",
        "NV_ENC_ERR_INVALID_CALL",
        "NV_ENC_ERR_OUT_OF_MEMORY",
        "NV_ENC_ERR_ENCODER_NOT_INITIALIZED",
        "NV_ENC_ERR_UNSUPPORTED_PARAM",
        "NV_ENC_ERR_LOCK_BUSY",
        "NV_ENC_ERR_NOT_ENOUGH_BUFFER",
        "NV_ENC_ERR_INVALID_VERSION",
        "NV_ENC_ERR_MAP_FAILED",
        "NV_ENC_ERR_NEED_MORE_INPUT",
        "NV_ENC_ERR_ENCODER_BUSY",
        "NV_ENC_ERR_EVENT_NOT_REGISTERD",
        "NV_ENC_ERR_GENERIC",
        "NV_ENC_ERR_INCOMPATIBLE_CLIENT_KEY",
        "NV_ENC_ERR_UNIMPLEMENTED",
        "NV_ENC_ERR_RESOURCE_REGISTER_FAILED",
        "NV_ENC_ERR_RESOURCE_NOT_REGISTERED",
        "NV_ENC_ERR_RESOURCE_NOT_MAPPED",
        "NV_ENC_ERR_NEED_MORE_OUTPUT",
    ];
    usize::try_from(code)
        .ok()
        .and_then(|index| NAMES.get(index))
        .copied()
        .unwrap_or("unknown NVENCSTATUS")
}

/// When a call failed: decides how the failure is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// While loading the library or opening and configuring a session.
    Open,
    /// While encoding: feeding, draining or flushing.
    Encode,
}

/// A failed NVENC call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The entry point, such as `"nvEncEncodePicture"`.
    pub call: &'static str,
    /// Its `NVENCSTATUS`.
    pub status: i32,
    /// The driver's `nvEncGetLastErrorString` text, when there is one.
    pub detail: String,
}

impl Failure {
    /// "`call` failed: NAME (code): detail".
    #[must_use]
    pub fn describe(&self) -> String {
        let mut text = format!(
            "{} failed: {} ({})",
            self.call,
            status_name(self.status),
            self.status
        );
        let detail = self.detail.trim();
        if !detail.is_empty() {
            text.push_str(": ");
            text.push_str(detail);
        }
        text
    }
}

/// Whether `status` says the encode device is gone.
#[must_use]
pub fn is_device_status(status: i32) -> bool {
    matches!(
        status,
        status::NO_ENCODE_DEVICE
            | status::UNSUPPORTED_DEVICE
            | status::INVALID_ENCODERDEVICE
            | status::INVALID_DEVICE
            | status::DEVICE_NOT_EXIST
    )
}

/// The port error for `failure` during `phase`.
///
/// `device_removed` is whether the Direct3D 11 device reports a removal
/// (`GetDeviceRemovedReason`): a removed device is
/// [`EncoderError::DeviceLost`] whatever NVENC returned (ADR-0017).
#[must_use]
pub fn map_failure(failure: &Failure, phase: Phase, device_removed: bool) -> EncoderError {
    if device_removed {
        return EncoderError::DeviceLost;
    }
    match phase {
        Phase::Open => match failure.status {
            status::UNSUPPORTED_PARAM => EncoderError::UnsupportedConfig(failure.describe()),
            _ => EncoderError::InitializationFailed(failure.describe()),
        },
        Phase::Encode => match failure.status {
            status::ENCODER_BUSY | status::LOCK_BUSY => EncoderError::EncoderBusy,
            code if is_device_status(code) => EncoderError::DeviceLost,
            _ => EncoderError::BackendError {
                backend: BackendId::new(NVENC_BACKEND_ID),
                message: failure.describe(),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(status: i32) -> Failure {
        Failure {
            call: "nvEncEncodePicture",
            status,
            detail: String::new(),
        }
    }

    #[test]
    fn every_status_has_its_header_name() {
        assert_eq!(status_name(status::SUCCESS), "NV_ENC_SUCCESS");
        assert_eq!(
            status_name(status::NEED_MORE_INPUT),
            "NV_ENC_ERR_NEED_MORE_INPUT"
        );
        assert_eq!(
            status_name(status::NEED_MORE_OUTPUT),
            "NV_ENC_ERR_NEED_MORE_OUTPUT"
        );
        assert_eq!(status_name(-1), "unknown NVENCSTATUS");
        assert_eq!(status_name(27), "unknown NVENCSTATUS");
    }

    #[test]
    fn descriptions_name_the_call_the_status_and_the_driver_text() {
        let described = Failure {
            call: "nvEncInitializeEncoder",
            status: status::INVALID_PARAM,
            detail: " width exceeds the maximum \n".into(),
        }
        .describe();
        assert_eq!(
            described,
            "nvEncInitializeEncoder failed: NV_ENC_ERR_INVALID_PARAM (8): width exceeds the maximum"
        );
        assert_eq!(
            failure(status::GENERIC).describe(),
            "nvEncEncodePicture failed: NV_ENC_ERR_GENERIC (20)"
        );
    }

    #[test]
    fn open_failures_are_initialization_or_config_errors() {
        assert!(matches!(
            map_failure(&failure(status::OUT_OF_MEMORY), Phase::Open, false),
            EncoderError::InitializationFailed(message) if message.contains("NV_ENC_ERR_OUT_OF_MEMORY")
        ));
        assert!(matches!(
            map_failure(&failure(status::UNSUPPORTED_PARAM), Phase::Open, false),
            EncoderError::UnsupportedConfig(_)
        ));
        assert!(matches!(
            map_failure(&failure(status::NO_ENCODE_DEVICE), Phase::Open, false),
            EncoderError::InitializationFailed(_)
        ));
    }

    #[test]
    fn encode_failures_map_to_busy_device_lost_or_backend_errors() {
        for busy in [status::ENCODER_BUSY, status::LOCK_BUSY] {
            assert!(matches!(
                map_failure(&failure(busy), Phase::Encode, false),
                EncoderError::EncoderBusy
            ));
        }
        for lost in [
            status::NO_ENCODE_DEVICE,
            status::UNSUPPORTED_DEVICE,
            status::INVALID_ENCODERDEVICE,
            status::INVALID_DEVICE,
            status::DEVICE_NOT_EXIST,
        ] {
            assert!(matches!(
                map_failure(&failure(lost), Phase::Encode, false),
                EncoderError::DeviceLost
            ));
        }
        assert!(matches!(
            map_failure(&failure(status::INVALID_PARAM), Phase::Encode, false),
            EncoderError::BackendError { backend, .. } if backend.as_str() == NVENC_BACKEND_ID
        ));
    }

    #[test]
    fn a_removed_direct3d_device_is_always_device_lost() {
        for phase in [Phase::Open, Phase::Encode] {
            assert!(matches!(
                map_failure(&failure(status::GENERIC), phase, true),
                EncoderError::DeviceLost
            ));
        }
    }
}
