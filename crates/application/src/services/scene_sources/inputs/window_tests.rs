//! A window source opens the window its saved key names, found again by
//! its identity and title once the live part changed (ADR-0140).

use std::sync::Mutex;

use async_trait::async_trait;
use openrecord_domain::source::CaptureTarget;
use openrecord_media_core::FrameRate;

use super::{start_capture, DISPLAY, WINDOW};
use crate::ports::capture::{
    CaptureError, CaptureSourceId, PermissionKind, PermissionState, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession,
    VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::services::window_keys::{window_key, WindowIdentity};
use crate::ApplicationError;

/// A session that does nothing.
#[derive(Debug)]
struct Idle(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Idle {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.0
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

/// Lists `sources` and remembers the key of each one opened.
struct Listed {
    sources: Vec<VideoCaptureSourceDescriptor>,
    opened: Mutex<Vec<String>>,
}

impl Listed {
    fn new(sources: Vec<VideoCaptureSourceDescriptor>) -> Self {
        Self {
            sources,
            opened: Mutex::new(Vec::new()),
        }
    }

    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }
}

#[async_trait]
impl VideoCapturePort for Listed {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(self.sources.clone())
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opened
            .lock()
            .unwrap()
            .push(source.id.as_str().to_owned());
        let (_, frames) = crossbeam_channel::bounded(1);
        let (_, events) = crossbeam_channel::bounded(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone())),
            frames,
            events,
        })
    }
}

fn source(key: &str, kind: VideoSourceKind, title: &str) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(key),
        kind,
        display_name: title.into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

fn config() -> VideoCaptureConfig {
    VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    }
}

fn target(key: &str, label: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.into(),
        label: label.into(),
    }
}

fn editor_key(live: &str) -> String {
    window_key(live, &WindowIdentity::new("editor.exe", "EditorWindow"))
}

#[test]
fn a_window_reopened_under_a_new_handle_is_found_by_its_identity_and_title() {
    let saved = editor_key("w:1:10");
    let now = editor_key("w:2:20");
    let capture = Listed::new(vec![
        source(&editor_key("w:3:30"), VideoSourceKind::Window, "Notes"),
        source(&now, VideoSourceKind::Window, "Report - Editor"),
    ]);
    assert!(start_capture(
        &capture,
        &WINDOW,
        &target(&saved, "Report - Editor"),
        config(),
        None
    )
    .is_ok());
    assert_eq!(capture.opened(), [now]);
}

#[test]
fn the_saved_key_wins_and_an_unlike_window_is_not_taken() {
    let saved = editor_key("w:1:10");
    let capture = Listed::new(vec![
        source(&editor_key("w:2:20"), VideoSourceKind::Window, "Report"),
        source(&saved, VideoSourceKind::Window, "Another title"),
    ]);
    assert!(start_capture(&capture, &WINDOW, &target(&saved, "Report"), config(), None).is_ok());
    assert_eq!(capture.opened(), std::slice::from_ref(&saved));

    // Two windows of the editor, neither like the saved title: none is
    // taken, the user picks again.
    let capture = Listed::new(vec![
        source(
            &editor_key("w:2:20"),
            VideoSourceKind::Window,
            "Shopping list",
        ),
        source(
            &editor_key("w:3:30"),
            VideoSourceKind::Window,
            "Holiday photos",
        ),
    ]);
    assert_eq!(
        start_capture(&capture, &WINDOW, &target(&saved, "Report"), config(), None).err(),
        Some(WINDOW.missing.to_owned())
    );
    assert_eq!(capture.opened(), Vec::<String>::new());
}

#[test]
fn a_display_is_still_found_by_its_key_alone() {
    let capture = Listed::new(vec![
        source("display:1", VideoSourceKind::Display, "Display 1"),
        source("display:2", VideoSourceKind::Display, "Display 2"),
    ]);
    assert!(start_capture(
        &capture,
        &DISPLAY,
        &target("display:2", "Display 1"),
        config(),
        None
    )
    .is_ok());
    assert_eq!(capture.opened(), ["display:2"]);
    assert_eq!(
        start_capture(
            &capture,
            &DISPLAY,
            &target("display:3", "Display 2"),
            config(),
            None
        )
        .err(),
        Some(DISPLAY.missing.to_owned())
    );
}
