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
//! On Linux a hold asks two sides (ADR-0397), and lasts when either says
//! yes: the desktop, through the Inhibit portal with the suspend flag, or
//! through `org.freedesktop.PowerManagement` where there is no portal, as
//! the desktop is what suspends an idle computer; and logind, through its
//! `idle` lock. Its `sleep` lock is not taken: it would refuse the user's
//! own request too. On macOS a hold is a power assertion against idle
//! system sleep, which `pmset -g assertions` lists.

use openrecord_application::ports::keep_awake::{
    AwakeHold, AwakeReason, KeepAwake, KeepAwakeError,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win32;

/// The system's idle sleep, held off per reason.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemKeepAwake;

/// What the system is told a hold is for, as the power request's reason
/// (`powercfg /requests`, `systemd-inhibit --list` and `pmset -g
/// assertions` list it).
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
        #[cfg(target_os = "linux")]
        {
            linux::hold(reason_text(reason))
        }
        #[cfg(target_os = "macos")]
        {
            let assertion = macos::Assertion::system(reason_text(reason))?;
            Ok(AwakeHold::new(move || drop(assertion)))
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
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
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_hold_is_taken_and_released() {
        let port: &dyn KeepAwake = &SystemKeepAwake;
        let recording = port
            .hold(AwakeReason::Recording)
            .expect("the system takes a power request");
        let streaming = port
            .hold(AwakeReason::Streaming)
            .expect("two requests live side by side");
        drop(recording);
        drop(streaming);
        // Taken again once released.
        drop(port.hold(AwakeReason::Recording).expect("taken again"));
    }

    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    #[test]
    fn a_hold_is_unavailable_elsewhere() {
        let port: &dyn KeepAwake = &SystemKeepAwake;
        assert_eq!(
            port.hold(AwakeReason::Recording).err(),
            Some(KeepAwakeError::Unavailable)
        );
    }
}
