//! What the previews of Production play besides captures and images, as
//! the recorded program does: video files read through Media Foundation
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
use openrecord_application::services::video_devices::VideoDeviceFeeds;
use openrecord_capture::ImageFolderLister;
use openrecord_media_core::MediaClock;

use crate::widgets::Widgets;

pub(crate) mod devices;

/// What both previews are given besides their ports.
pub(crate) struct PreviewMedia {
    /// Captures the region of a display source; `None` where this build
    /// has no display capture.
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
        #[cfg(windows)]
        let regions = Some(region_capture(clock));
        #[cfg(not(windows))]
        let regions = {
            let _ = clock;
            None
        };
        Self {
            regions,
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

    /// `preview` playing video files and slideshow folders, capturing
    /// display regions, showing cameras and capture cards, and reopening
    /// the sources asked for.
    pub(crate) fn apply(&self, preview: ProgramPreviewService) -> ProgramPreviewService {
        let preview = match &self.widgets {
            Some(widgets) => widgets.on_preview(preview),
            None => preview,
        };
        let preview = with_video_files(preview)
            .with_image_folders(Arc::new(ImageFolderLister::new()))
            .with_reconnects(Arc::clone(&self.reconnects));
        let preview = match &self.devices {
            Some(feeds) => preview.with_video_devices(Arc::clone(feeds)),
            None => preview,
        };
        match &self.regions {
            Some(regions) => preview.with_region_capture(Arc::clone(regions)),
            None => preview,
        }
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
        Arc::new(WindowsCapturePort::new(Arc::clone(clock)))
    } else {
        Arc::new(DxgiDuplicationPort::new(Arc::clone(clock)))
    }
}

/// `preview` playing video files through Media Foundation.
#[cfg(windows)]
fn with_video_files(preview: ProgramPreviewService) -> ProgramPreviewService {
    preview.with_video_files(Arc::new(
        openrecord_capture::video_file::MediaFoundationVideoFiles::new(),
    ))
}

/// No video file reader outside Windows yet: the preview says so.
#[cfg(not(windows))]
fn with_video_files(preview: ProgramPreviewService) -> ProgramPreviewService {
    preview
}

#[cfg(test)]
#[path = "preview_media_tests.rs"]
mod tests;
