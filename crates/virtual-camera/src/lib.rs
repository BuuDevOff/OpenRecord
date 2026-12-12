//! Open Record — virtual camera adapters (ADR-0016).
//!
//! Implements [`openrecord_application::ports::virtual_camera`]: other
//! applications open the program output as a webcam.
//!
//! - [`platform_virtual_camera`] picks the backend of this OS.
//! - `windows`: a Media Foundation virtual camera (Windows 11) fed through
//!   a shared-memory frame ring.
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

use openrecord_application::ports::virtual_camera::VirtualCameraPort;

pub mod convert;
pub mod loopback;
pub mod shared;
pub mod v4l2_abi;
pub mod worker;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod windows;

/// Why macOS has no virtual camera yet.
pub const MACOS_REASON: &str = "macOS needs a Core Media I/O camera extension inside a signed \
                                Open Record app bundle installed in /Applications, which does \
                                not exist yet.";

/// Why other systems have no virtual camera.
pub const OTHER_OS_REASON: &str = "This operating system has no supported virtual camera.";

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
        Arc::new(openrecord_application::in_memory::UnavailableVirtualCamera::new(MACOS_REASON))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Arc::new(openrecord_application::in_memory::UnavailableVirtualCamera::new(OTHER_OS_REASON))
    }
}
