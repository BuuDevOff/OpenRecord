//! The input of a camera or capture card source (ADR-0271): a
//! subscription to the device's shared session, whose latest frame is
//! drawn, and whose problem, said in words, is reported instead.

use openrecord_domain::source::{CaptureTarget, VideoModeChoice};
use openrecord_media_core::VideoFrame;

use crate::ports::video_devices::VideoDeviceId;
use crate::services::video_devices::{DeviceFeed, DeviceProblem, ModeChoice, VideoDeviceFeeds};

/// Why a video device source without a device is not drawn.
pub(crate) const CHOOSE_DEVICE: &str = "Choose a camera or capture card.";

/// Why a video device source is not drawn by a build or a view without
/// video device capture.
pub(crate) const NO_DEVICES: &str = "This build cannot capture cameras or capture cards.";

/// The running input of a video device source.
pub(super) struct DeviceInput {
    feed: DeviceFeed,
}

impl DeviceInput {
    /// Follow `target` in the mode of `choice` through `feeds`.
    pub(super) fn open(
        feeds: &VideoDeviceFeeds,
        target: &CaptureTarget,
        choice: Option<VideoModeChoice>,
    ) -> Self {
        let feed = feeds.subscribe(
            VideoDeviceId::new(target.key.clone()),
            choice.map(ModeChoice::from),
        );
        Self { feed }
    }

    /// Take what the session published; `true` when it changed.
    pub(super) fn poll(&mut self) -> bool {
        self.feed.poll()
    }

    /// The latest frame.
    pub(super) fn frame(&self) -> Option<&VideoFrame> {
        self.feed.frame()
    }

    /// Why there is no frame, in words.
    pub(super) fn problem(&self) -> Option<&'static str> {
        self.feed.problem().map(DeviceProblem::reason)
    }

    /// The format of the frame, when another source has the device open
    /// in it and this one asks for another (ADR-0296).
    pub(super) fn other_format(&self) -> Option<VideoModeChoice> {
        self.feed.other_format().map(VideoModeChoice::from)
    }
}
