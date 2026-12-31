//! Open Record — virtual camera adapters (ADR-0016).
//!
//! Implements [`openrecord_application::ports::virtual_camera`]: other
//! applications open the program output as a webcam.
//!
//! - [`platform_virtual_camera`] picks the backend of this OS, and
//!   [`platform_camera_setup`] what the app can install for it.
//! - `windows`: a Media Foundation virtual camera (Windows 11) fed through
//!   a shared-memory frame ring, and the installation of its component
//!   from the app (ADR-0033): [`run_setup_step`] is that installation's
//!   elevated step, and [`setup`] its logic.
//! - [`loopback`] (with `linux`) writes to a v4l2loopback device;
//!   [`v4l2_abi`] mirrors the kernel structures it needs.
//! - macOS and other systems report `Unsupported`.
//! - [`shared`] is the frame ring protocol, compiled into this crate and
//!   into the Windows camera media source.
//! - [`convert`] fits program frames into the negotiated format and
//!   [`worker`] delivers them off the caller's thread.

#![deny(unsafe_code)]
#![deny(missing_docs)]

use std::sync::Arc;

use openrecord_application::in_memory::UnavailableCameraSetup;
use openrecord_application::ports::virtual_camera::{VirtualCameraPort, VirtualCameraSetup};

pub mod convert;
pub mod loopback;
pub mod setup;
pub mod shared;
pub mod v4l2_abi;
pub mod worker;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod windows;

/// Why macOS has no virtual camera yet.
pub const MACOS_REASON: &str = "Open Record has no virtual camera on macOS: macOS accepts one \
                                only from an app signed with a paid Apple developer account, \
                                which Open Record does not have.";

/// Why other systems have no virtual camera.
pub const OTHER_OS_REASON: &str = "This operating system has no supported virtual camera.";

/// Why the copy of the Microsoft Store has no virtual camera (ADR-0472).
pub const STORE_REASON: &str = "The Microsoft Store version has no virtual camera: Windows takes \
                                one only from an installer. The version from \
                                openrecord.studio has it.";

/// Why the app installs nothing on Linux.
pub const LINUX_SETUP_REASON: &str = "On Linux the camera is a v4l2loopback device, which is \
                                      loaded outside Open Record.";

/// When this process was started as the camera component's setup step
/// (`--vcam-install <SID>` or `--vcam-uninstall`, ADR-0033), do that step
/// and return the process exit code; `None` for an ordinary start. Call it
/// first in `main`, before anything else runs: the step runs elevated,
/// opens no window and writes no log. A command line that mentions
/// `--vcam-` without being exactly one of the two forms is refused, and
/// on other systems than Windows the step is not supported.
#[must_use]
pub fn run_setup_step() -> Option<i32> {
    let arguments = std::env::args_os().skip(1);
    #[cfg(windows)]
    let code = windows::setup::run_command_line(arguments);
    #[cfg(not(windows))]
    let code = match setup::parse_command_line(arguments) {
        setup::CommandLine::App => None,
        setup::CommandLine::Setup(_) => Some(setup::Outcome::Unsupported.code()),
        setup::CommandLine::Refused => Some(setup::Outcome::BadArguments.code()),
    };
    code.map(i32::from)
}

/// What the app can install for the camera of this operating system.
/// Construction is cheap and has no side effect.
#[must_use]
pub fn platform_camera_setup() -> Arc<dyn VirtualCameraSetup> {
    #[cfg(windows)]
    {
        Arc::new(windows::WindowsCameraSetup::system())
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(UnavailableCameraSetup::new(LINUX_SETUP_REASON))
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(UnavailableCameraSetup::new(MACOS_REASON))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Arc::new(UnavailableCameraSetup::new(OTHER_OS_REASON))
    }
}

/// The virtual camera of the running operating system. Construction is
/// cheap and has no side effect; the status is computed when asked.
#[must_use]
pub fn platform_virtual_camera() -> Arc<dyn VirtualCameraPort> {
    #[cfg(windows)]
    {
        Arc::new(windows::WindowsVirtualCamera::system())
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(linux::linux_virtual_camera())
    }
    #[cfg(target_os = "macos")]
    {
        unsupported_virtual_camera(MACOS_REASON)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        unsupported_virtual_camera(OTHER_OS_REASON)
    }
}

/// What a copy without the camera component can install: nothing, for
/// `reason`.
#[must_use]
pub fn unavailable_camera_setup(reason: &str) -> Arc<dyn VirtualCameraSetup> {
    Arc::new(UnavailableCameraSetup::new(reason))
}

/// A camera that always reports `Unsupported` with `reason` (macOS and
/// other systems). Compiled everywhere so that every platform checks it.
#[must_use]
pub fn unsupported_virtual_camera(reason: &str) -> Arc<dyn VirtualCameraPort> {
    Arc::new(openrecord_application::in_memory::UnavailableVirtualCamera::new(reason))
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::virtual_camera::{CameraName, VirtualCameraStatus};

    use super::*;

    #[test]
    fn macos_and_other_systems_report_unsupported_and_refuse_to_start() {
        for reason in [MACOS_REASON, STORE_REASON, OTHER_OS_REASON] {
            let camera = unsupported_virtual_camera(reason);
            assert_eq!(
                camera.status(),
                VirtualCameraStatus::Unsupported {
                    reason: reason.into()
                }
            );
            assert!(camera.start(&CameraName::default()).is_err());
            assert_eq!(
                camera.status(),
                VirtualCameraStatus::Unsupported {
                    reason: reason.into()
                }
            );
        }
    }
}
