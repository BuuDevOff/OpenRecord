//! Keeping the system out of idle sleep while a recording or a stream
//! runs (ADR-0065).
//!
//! On Windows, [`SystemKeepAwake`] takes one power request per hold:
//! `PowerCreateRequest` with the reason as a simple string, then
//! `PowerSetRequest(PowerRequestSystemRequired)`; dropping the hold clears
//! and closes the request. The display is never kept on, and the user can
//! still put the computer to sleep. Nothing is asked of the system until
//! the first hold: building the adapter costs nothing at launch.
//!
//! macOS (`IOPMAssertionCreateWithName`) and Linux (the Inhibit portal)
//! are not reached yet: there every hold is refused as unavailable, which
//! [`StayAwake`](openrecord_application::services::stay_awake::StayAwake)
//! logs once and goes on.

use openrecord_application::ports::keep_awake::{
    AwakeHold, AwakeReason, KeepAwake, KeepAwakeError,
};

#[cfg(windows)]
mod win32;

/// The system's idle sleep, held off per reason.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemKeepAwake;

/// What the system is told a hold is for, as the power request's reason
/// (`powercfg /requests` lists it).
#[must_use]
pub fn reason_text(reason: AwakeReason) -> &'static str {
    match reason {
        AwakeReason::Recording => "Open Record is recording",
        AwakeReason::Streaming => "Open Record is live",
    }
}

impl KeepAwake for SystemKeepAwake {
    fn hold(&self, reason: AwakeReason) -> Result<AwakeHold, KeepAwakeError> {
        #[cfg(windows)]
        {
            let request = win32::PowerRequest::system_required(reason_text(reason))?;
            Ok(AwakeHold::new(move || drop(request)))
        }
        #[cfg(not(windows))]
        {
            let _ = reason;
            Err(KeepAwakeError::Unavailable)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_is_named_for_the_system() {
        assert_ne!(
            reason_text(AwakeReason::Recording),
            reason_text(AwakeReason::Streaming)
        );
        for reason in [AwakeReason::Recording, AwakeReason::Streaming] {
            assert!(reason_text(reason).starts_with("Open Record "));
        }
    }

    /// A hold is a power request of this process only: taking one and
    /// dropping it changes no setting, and it ends with the test at the
    /// latest.
    #[cfg(windows)]
    #[test]
    fn a_hold_is_taken_and_released_on_windows() {
        let port: &dyn KeepAwake = &SystemKeepAwake;
        let recording = port
            .hold(AwakeReason::Recording)
            .expect("Windows takes a power request");
        let streaming = port
            .hold(AwakeReason::Streaming)
            .expect("two requests live side by side");
        drop(recording);
        drop(streaming);
        // Taken again once released.
        drop(port.hold(AwakeReason::Recording).expect("taken again"));
    }

    #[cfg(not(windows))]
    #[test]
    fn a_hold_is_unavailable_elsewhere() {
        let port: &dyn KeepAwake = &SystemKeepAwake;
        assert_eq!(
            port.hold(AwakeReason::Recording).err(),
            Some(KeepAwakeError::Unavailable)
        );
    }
}
