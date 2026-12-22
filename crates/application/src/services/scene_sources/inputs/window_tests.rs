//! A window source opens the window its saved key names, found again by
//! its identity and title once the live part changed (ADR-0140).

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use super::{start_capture, InputPorts, Inputs, DISPLAY, WINDOW};
use crate::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
    GAME_SOURCE_ID,
};
use crate::ports::program::StillImageLoader;
use crate::services::scene::SceneService;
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

#[test]
fn the_full_screen_game_opens_as_a_window_source_with_consent() {
    let capture = Listed::new(vec![
        source(GAME_SOURCE_ID, VideoSourceKind::Game, "Full-screen game"),
        source(&editor_key("w:3:30"), VideoSourceKind::Window, "Notes"),
    ]);
    assert!(start_capture(
        &capture,
        &WINDOW,
        &target(GAME_SOURCE_ID, "Full-screen game"),
        config(),
        None
    )
    .is_ok());
    assert_eq!(capture.opened(), [GAME_SOURCE_ID]);
    // A game is a screen capture: the system's refusal stops it.
    assert_eq!(
        crate::ports::capture::permission_for(VideoSourceKind::Game),
        Some(PermissionKind::ScreenCapture)
    );
}

/// One window source whose capture gives `frames` and `events`.
struct Piped {
    source: VideoCaptureSourceDescriptor,
    frames: crossbeam_channel::Receiver<CapturedVideoFrame>,
    events: crossbeam_channel::Receiver<CaptureEvent>,
}

#[async_trait]
impl VideoCapturePort for Piped {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![self.source.clone()])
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
        Ok(VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone())),
            frames: self.frames.clone(),
            events: self.events.clone(),
        })
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

#[test]
fn a_game_that_closed_leaves_nothing_on_air_until_the_next_one() {
    let (frame_tx, frames) = crossbeam_channel::bounded(4);
    let (event_tx, events) = crossbeam_channel::bounded(4);
    let capture = Piped {
        source: source(GAME_SOURCE_ID, VideoSourceKind::Game, "Full-screen game"),
        frames,
        events,
    };
    let scenes = SceneService::in_memory();
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let kind = SourceKind::Window {
        target: Some(target(GAME_SOURCE_ID, "Full-screen game")),
        cursor: true,
    };
    let (shown, _) = scenes.add_source(scene, kind, None).unwrap();
    let mut inputs = Inputs::new(InputPorts {
        capture: Some(Arc::new(capture)),
        capture_unavailable: "No capture here.".into(),
        images: Arc::new(NoImages),
        frame_rate: FrameRate::FPS_30,
    });
    inputs.reconcile(&scenes.snapshot(), &HashSet::from([shown]));
    let picture = || {
        let pts = Timestamp::from_nanos(1);
        CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 1,
                height: 1,
                stride: 4,
                data: Arc::from(vec![9_u8; 4]),
                color_space: ColorSpace::SRGB,
                pts,
            },
            source: CaptureSourceId::new(GAME_SOURCE_ID),
            capture_pts: pts,
            dropped_since_last: 0,
        }
    };
    let mut wait = |what: &str, wanted: bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while inputs.frames().1.contains_key(&shown) != wanted {
            inputs.poll();
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    frame_tx.send(picture()).unwrap();
    wait("the first picture", true);
    event_tx.send(CaptureEvent::SignalLost).unwrap();
    wait("an empty source", false);
    event_tx.send(CaptureEvent::SignalRestored).unwrap();
    frame_tx.send(picture()).unwrap();
    wait("the next game", true);
}
