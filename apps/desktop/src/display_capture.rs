//! Display and window capture of Linux and macOS, for the program, the
//! previews and the pickers (ADR-0382): the desktop's portal or its X
//! server on Linux (ADR-0383), ScreenCaptureKit on macOS (ADR-0385).

use std::sync::Arc;

use openrecord_application::ports::capture::{RegionCapturePort, VideoCapturePort};
use openrecord_media_core::MediaClock;

#[cfg(target_os = "linux")]
#[path = "display_capture/linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "display_capture/macos.rs"]
mod system;

/// The name logs give the capture of this system.
pub(crate) use system::NAME;

/// Captures displays and windows, stamped on `clock`.
pub(crate) fn port(clock: &Arc<dyn MediaClock>) -> Box<dyn VideoCapturePort> {
    Box::new(system::capture(clock))
}

/// Captures regions of the displays [`port`] lists.
pub(crate) fn regions(clock: &Arc<dyn MediaClock>) -> Arc<dyn RegionCapturePort> {
    Arc::new(system::capture(clock))
}
