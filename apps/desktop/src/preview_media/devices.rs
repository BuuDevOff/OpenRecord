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

#[cfg(windows)]
use openrecord_application::ports::video_devices::{NoVideoDevices, VideoDeviceCatalog};
#[cfg(all(test, windows))]
use openrecord_application::services::program_canvas::ProgramCanvas;
use openrecord_application::services::video_devices::VideoDeviceFeeds;

/// The app's video device sessions; `None` where this build has no
/// camera capture.
pub(crate) fn video_device_feeds() -> Option<Arc<VideoDeviceFeeds>> {
    static FEEDS: OnceLock<Option<Arc<VideoDeviceFeeds>>> = OnceLock::new();
    #[cfg(all(test, windows))]
    if let Some(feeds) = crate::scene_inputs::stand_ins::devices() {
        return Some(feeds);
    }
    FEEDS
        .get_or_init(|| {
            // No camera capture outside Windows yet: video device sources
            // say so.
            #[cfg(windows)]
            let feeds = Some(Arc::new(system_feeds()));
            #[cfg(not(windows))]
            let feeds = None;
            feeds
        })
        .clone()
}

/// The cameras and capture cards the settings of a source list, with
/// their modes. They come through the app's sessions, so a device that
/// runs is not opened a second time to list its modes (ADR-0296).
/// Nothing is listed or opened until a menu asks.
#[cfg(windows)]
pub(crate) fn video_device_catalog() -> Arc<dyn VideoDeviceCatalog> {
    match video_device_feeds() {
        Some(feeds) => feeds,
        None => Arc::new(NoVideoDevices),
    }
}

/// `canvas` drawing cameras and capture cards from `feeds` instead of the
/// app's, through the inputs every canvas of the app is given.
#[cfg(all(test, windows))]
pub(crate) fn on_canvas(
    canvas: ProgramCanvas,
    feeds: Option<Arc<VideoDeviceFeeds>>,
) -> ProgramCanvas {
    crate::scene_inputs::SceneInputs::of_system(None, feeds, None, None).apply(canvas)
}

/// Cameras and capture cards through Media Foundation: listed by their
/// attributes, opened with a source reader.
#[cfg(windows)]
fn system_feeds() -> VideoDeviceFeeds {
    use openrecord_application::ports::video_devices::capture::VideoDeviceCapture;
    use openrecord_capture::windows::device_capture::MediaFoundationVideoCapture;
    use openrecord_capture::windows::video_devices::MediaFoundationVideoDevices;
    VideoDeviceFeeds::new(
        Arc::new(MediaFoundationVideoDevices::new()) as Arc<dyn VideoDeviceCatalog>,
        Arc::new(MediaFoundationVideoCapture::new()) as Arc<dyn VideoDeviceCapture>,
    )
}

#[cfg(all(test, windows))]
#[path = "devices_tests.rs"]
mod tests;

#[cfg(all(test, windows))]
#[path = "on_air_camera_tests.rs"]
mod on_air_camera_tests;

#[cfg(all(test, windows))]
#[path = "one_camera_tests.rs"]
mod one_camera_tests;
