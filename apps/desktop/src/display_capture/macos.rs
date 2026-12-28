//! macOS: ScreenCaptureKit.

use std::sync::Arc;

use openrecord_capture::macos::MacOsCapturePort;
use openrecord_media_core::MediaClock;

pub(crate) const NAME: &str = "screen-capture-kit";

/// The capture of this Mac. Nothing is asked of the system here.
pub(super) fn capture(clock: &Arc<dyn MediaClock>) -> MacOsCapturePort {
    MacOsCapturePort::new(Arc::clone(clock))
}
