//! The capture sessions of cameras and capture cards, one table for the
//! whole app (ADR-0271).
//!
//! The Production preview, the studio's Program view, the recorded and
//! streamed program and the virtual camera each keep their own scene
//! inputs, but a camera may not open twice: they all subscribe to the
//! same [`VideoDeviceFeeds`], which runs one session per device and mode.
//! The feeds are built on first use and open nothing until a running view
//! shows a camera, so startup lists no device and opens none.

use std::sync::{Arc, OnceLock};

use openrecord_application::ports::video_devices::{NoVideoDevices, VideoDeviceCatalog};
#[cfg(test)]
use openrecord_application::services::program_canvas::ProgramCanvas;
use openrecord_application::services::video_devices::VideoDeviceFeeds;

/// The name of this system's camera capture.
#[cfg(test)]
pub(crate) const BACKEND: &str = if cfg!(windows) {
    "media-foundation"
} else if cfg!(target_os = "macos") {
    "avfoundation"
} else {
    "v4l2"
};

/// The app's video device sessions; `None` where this build has no
/// camera capture.
pub(crate) fn video_device_feeds() -> Option<Arc<VideoDeviceFeeds>> {
    static FEEDS: OnceLock<Option<Arc<VideoDeviceFeeds>>> = OnceLock::new();
    #[cfg(test)]
    if let Some(feeds) = crate::scene_inputs::stand_ins::devices() {
        return Some(feeds);
    }
    FEEDS.get_or_init(|| Some(Arc::new(system_feeds()))).clone()
}

/// The cameras and capture cards the settings of a source list, with
/// their modes. They come through the app's sessions, so a device that
/// runs is not opened a second time to list its modes (ADR-0296).
/// Nothing is listed or opened until a menu asks.
pub(crate) fn video_device_catalog() -> Arc<dyn VideoDeviceCatalog> {
    match video_device_feeds() {
        Some(feeds) => feeds,
        None => Arc::new(NoVideoDevices),
    }
}

/// `canvas` drawing cameras and capture cards from `feeds` instead of the
/// app's, through the inputs every canvas of the app is given.
#[cfg(test)]
pub(crate) fn on_canvas(
    canvas: ProgramCanvas,
    feeds: Option<Arc<VideoDeviceFeeds>>,
) -> ProgramCanvas {
    crate::scene_inputs::SceneInputs::of_system(None, feeds, None, None).apply(canvas)
}

/// The cameras and capture cards of this system: through Media Foundation
/// on Windows, Video4Linux on Linux, AVFoundation on macOS. Listing them
/// opens none.
fn system_feeds() -> VideoDeviceFeeds {
    use openrecord_application::ports::video_devices::capture::VideoDeviceCapture;
    #[cfg(target_os = "linux")]
    use openrecord_capture::linux::v4l2::{
        V4l2VideoCapture as Sessions, V4l2VideoDevices as Devices,
    };
    #[cfg(target_os = "macos")]
    use openrecord_capture::macos::{
        device_capture::AvFoundationVideoCapture as Sessions,
        video_devices::AvFoundationVideoDevices as Devices,
    };
    #[cfg(windows)]
    use openrecord_capture::windows::{
        device_capture::MediaFoundationVideoCapture as Sessions,
        video_devices::MediaFoundationVideoDevices as Devices,
    };
    VideoDeviceFeeds::new(
        Arc::new(Devices::new()) as Arc<dyn VideoDeviceCatalog>,
        Arc::new(Sessions::new()) as Arc<dyn VideoDeviceCapture>,
    )
}

#[cfg(test)]
#[path = "devices_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "on_air_camera_tests.rs"]
mod on_air_camera_tests;

#[cfg(test)]
#[path = "one_camera_tests.rs"]
mod one_camera_tests;
