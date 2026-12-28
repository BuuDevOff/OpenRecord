//! What the previews of Production play besides captures and images, as
//! the recorded program does and through the same
//! [`SceneInputs`](crate::scene_inputs) (ADR-0332): text drawn with the
//! system fonts (ADR-0139), video files read through Media Foundation
//! (ADR-0193), slideshow folders listed from the disk (ADR-0165), the
//! region of a display source captured through the same backend as the
//! display (ADR-0196), Reconnect on a lost source (ADR-0197), and cameras
//! and capture cards through the app's shared video device sessions
//! (ADR-0271). The chat and alert widgets draw the chat and the alerts of
//! the views (ADR-0331).
//!
//! Nothing here opens a file, a device or a capture when built: the
//! readers and the region port act only once a running preview shows
//! such a source.

use std::sync::Arc;

use openrecord_application::ports::capture::RegionCapturePort;
use openrecord_application::services::program_preview::ProgramPreviewService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::studio::shared_capture::SharedRegionPort;
use openrecord_application::services::video_devices::VideoDeviceFeeds;
use openrecord_media_core::MediaClock;

use crate::scene_inputs::SceneInputs;

use crate::widgets::Widgets;

pub(crate) mod devices;

/// What both previews are given besides their ports.
pub(crate) struct PreviewMedia {
    /// Captures the region of a display source, once for every view that
    /// shows it (ADR-0194); `None` in tests without one.
    regions: Option<Arc<dyn RegionCapturePort>>,
    /// Where Reconnect is asked.
    reconnects: Arc<SourceReconnects>,
    /// The app's camera and capture card sessions; `None` where this
    /// build has no camera capture.
    devices: Option<Arc<VideoDeviceFeeds>>,
    /// What the chat and alert widgets draw; `None`: they are reported
    /// as not drawn.
    widgets: Option<Widgets>,
}

impl PreviewMedia {
    /// The media of this system, region captures stamped on `clock`, the
    /// sources asked through `reconnects` opened again.
    pub(crate) fn new(clock: &Arc<dyn MediaClock>, reconnects: Arc<SourceReconnects>) -> Self {
        Self {
            regions: Some(Arc::new(SharedRegionPort::new(region_capture(clock)))),
            reconnects,
            devices: devices::video_device_feeds(),
            widgets: None,
        }
    }

    /// The same media, drawing the chat and alert widgets of `widgets`.
    pub(crate) fn with_widgets(mut self, widgets: Widgets) -> Self {
        self.widgets = Some(widgets);
        self
    }

    /// `preview` drawing text, playing video files and slideshow folders,
    /// capturing display regions, showing cameras and capture cards, and
    /// reopening the sources asked for.
    pub(crate) fn apply(&self, preview: ProgramPreviewService) -> ProgramPreviewService {
        SceneInputs::of_system(
            self.regions.clone(),
            self.devices.clone(),
            Some(Arc::clone(&self.reconnects)),
            self.widgets.clone(),
        )
        .apply(preview)
    }
}

/// The region capture of the display backend this Windows build captures
/// displays with: Windows.Graphics.Capture, or DXGI Desktop Duplication
/// where it lacks WGC (ADR-0140). Its displays carry the same ids as the
/// preview's capture port, which picks its backend the same way.
#[cfg(windows)]
fn region_capture(clock: &Arc<dyn MediaClock>) -> Arc<dyn RegionCapturePort> {
    use openrecord_capture::windows::duplication::DxgiDuplicationPort;
    use openrecord_capture::windows::WindowsCapturePort;
    if WindowsCapturePort::is_supported() {
        Arc::new(WindowsCapturePort::on_shared_device(
            Arc::clone(clock),
            crate::preview::CARD,
        ))
    } else {
        Arc::new(DxgiDuplicationPort::new(Arc::clone(clock)))
    }
}

/// The region capture of this system. Its displays carry the same ids as
/// the preview's capture port.
#[cfg(not(windows))]
fn region_capture(clock: &Arc<dyn MediaClock>) -> Arc<dyn RegionCapturePort> {
    crate::display_capture::regions(clock)
}

#[cfg(test)]
#[path = "preview_media_tests.rs"]
mod tests;
