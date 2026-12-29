//! Game capture: the front full-screen window of another program, through
//! Windows.Graphics.Capture (TASK.md 4.1c, ADR-0132).
//!
//! It is one source, [`GAME_SOURCE_ID`], listed before the open windows.
//! A game changes its window when it restarts, and a streamer changes
//! games, so the source follows whatever covers a whole display instead of
//! naming one window. Leaving the game for the desktop keeps it; closing it
//! leaves the source empty until the next one.
//!
//! Nothing is loaded into the game's process and none of its memory is
//! read (ADR-0132 rules both out): the desktop compositor hands the
//! picture over, with the consent every screen capture needs. What a game
//! draws past the compositor, in exclusive full screen on systems without
//! full-screen optimizations, is not seen.

use openrecord_application::ports::capture::DesktopRect;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCaptureSourceDescriptor, VideoSourceKind, GAME_SOURCE_ID,
};

use super::{monitors, top_windows, window_descriptor, WindowsCapturePort};
use crate::follow::{follow, Front, LOOK_EVERY};

/// The game source, as it is listed.
pub(super) fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(GAME_SOURCE_ID),
        kind: VideoSourceKind::Game,
        display_name: "Full-screen game".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

/// Open the game source on `port`.
pub(super) fn open(
    port: &WindowsCapturePort,
    config: VideoCaptureConfig,
) -> Result<VideoCaptureOpenResult, CaptureError> {
    follow(
        descriptor(),
        config,
        Box::new(FullScreenWindow(port.clone())),
        LOOK_EVERY,
    )
}

/// The front full-screen window, captured by the port it holds.
struct FullScreenWindow(WindowsCapturePort);

impl Front for FullScreenWindow {
    fn find(&mut self) -> Option<VideoCaptureSourceDescriptor> {
        let displays: Vec<DesktopRect> = monitors::enumerate()
            .iter()
            .map(|monitor| monitor.bounds)
            .collect();
        top_windows::front_covering(&displays).map(window_descriptor)
    }

    fn open(
        &mut self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.0
            .open_capture(source, &config, None, false)
            .map(|(opened, _stats)| opened)
    }
}
