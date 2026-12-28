//! Power assertions of IOKit (ADR-0397). This module may use `unsafe`; each
//! block states why it is sound (same policy as ADR-0015).
//!
//! Source: `IOPMAssertionCreateWithName` and
//! `kIOPMAssertionTypePreventUserIdleSystemSleep`, `IOPMLib.h`: the system
//! does not sleep from idleness; the display may, and the user can still
//! put the computer to sleep. No permission is needed, and the assertion
//! ends with the process at the latest.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use objc2_core_foundation::CFString;
use openrecord_application::ports::keep_awake::KeepAwakeError;
use tracing::warn;

/// `kIOPMAssertionTypePreventUserIdleSystemSleep`.
const NO_IDLE_SLEEP: &str = "PreventUserIdleSystemSleep";
/// `kIOPMAssertionLevelOn`.
const LEVEL_ON: u32 = 255;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPMAssertionCreateWithName(
        kind: &CFString,
        level: u32,
        name: &CFString,
        id: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

/// An assertion of this process, released when dropped.
#[derive(Debug)]
pub(super) struct Assertion(u32);

impl Assertion {
    /// Keep the system, not the display, from idle sleep for `reason`.
    pub(super) fn system(reason: &'static str) -> Result<Self, KeepAwakeError> {
        let kind = CFString::from_static_str(NO_IDLE_SLEEP);
        let name = CFString::from_static_str(reason);
        let mut id = 0;
        // SAFETY: both strings live through the call, which copies them, and
        // `id` is a valid place for the identifier.
        let code = unsafe { IOPMAssertionCreateWithName(&kind, LEVEL_ON, &name, &raw mut id) };
        if code == 0 {
            Ok(Self(id))
        } else {
            warn!(code, "macOS did not take the power assertion");
            Err(KeepAwakeError::Refused)
        }
    }
}

impl Drop for Assertion {
    fn drop(&mut self) {
        // SAFETY: the identifier is of an assertion this value made, and it
        // is released once.
        let code = unsafe { IOPMAssertionRelease(self.0) };
        if code != 0 {
            warn!(code, "a power assertion was not released");
        }
    }
}
