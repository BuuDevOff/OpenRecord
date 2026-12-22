//! The only Windows calls of the keep-awake adapter. This module may use
//! `unsafe`; each block states why it is sound (ADR-0065, same policy as
//! ADR-0015).
//!
//! Sources:
//! - `PowerCreateRequest`,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powercreaterequest>:
//!   takes a `REASON_CONTEXT`; with `POWER_REQUEST_CONTEXT_SIMPLE_STRING`
//!   its reason is a null-terminated wide string. The request's handle is
//!   closed with `CloseHandle`.
//! - `PowerSetRequest` and `PowerClearRequest`,
//!   <https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest>:
//!   `PowerRequestSystemRequired` keeps the system from sleeping after
//!   user inactivity; each set is cleared once.
//!
//! The reason buffer lives as long as the request, as GPUI's own power
//! request keeps it (ADR-0065).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use openrecord_application::ports::keep_awake::KeepAwakeError;
use tracing::warn;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

/// A system-required power request, set until dropped.
pub(super) struct PowerRequest {
    handle: HANDLE,
    /// The reason the request points at, kept as long as it lives.
    _reason: Vec<u16>,
}

// SAFETY: a power request handle is a kernel handle of this process, not
// bound to the thread that created it: clearing and closing it from
// another thread is allowed, and nothing else touches it.
unsafe impl Send for PowerRequest {}

impl PowerRequest {
    /// A request named `reason`, set to keep the system awake.
    pub(super) fn system_required(reason: &str) -> Result<Self, KeepAwakeError> {
        let mut text: Vec<u16> = reason.encode_utf16().chain(std::iter::once(0)).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(text.as_mut_ptr()),
            },
        };
        // SAFETY: `context` is a valid `REASON_CONTEXT` whose simple
        // string points at `text`, null-terminated, which outlives the
        // request (it moves into the returned value with the handle; a
        // `Vec`'s buffer does not move with it).
        let handle = unsafe { PowerCreateRequest(&raw const context) }.map_err(|error| {
            warn!(
                code = error.code().0,
                "the power request could not be created"
            );
            KeepAwakeError::Unavailable
        })?;
        let request = Self {
            handle,
            _reason: text,
        };
        // SAFETY: `handle` is the power request just created and still
        // open; `PowerRequestSystemRequired` is a documented request type.
        if let Err(error) = unsafe { PowerSetRequest(request.handle, PowerRequestSystemRequired) } {
            warn!(code = error.code().0, "the power request was refused");
            // Dropping `request` closes the handle; clearing a request
            // never set fails harmlessly and is only logged at debug.
            return Err(KeepAwakeError::Refused);
        }
        Ok(request)
    }
}

impl Drop for PowerRequest {
    fn drop(&mut self) {
        // SAFETY: `handle` is this value's own open power request; it is
        // cleared once here, then closed once, and never used after.
        unsafe {
            if let Err(error) = PowerClearRequest(self.handle, PowerRequestSystemRequired) {
                tracing::debug!(code = error.code().0, "the power request was not set");
            }
            if let Err(error) = CloseHandle(self.handle) {
                warn!(
                    code = error.code().0,
                    "the power request could not be closed"
                );
            }
        }
    }
}
