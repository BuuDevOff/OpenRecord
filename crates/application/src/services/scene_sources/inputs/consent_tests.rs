//! A display or window of the scene opens only the way the system allows
//! it (ADR-0132): a refused permission opens nothing and says so, and is
//! asked once, with no other way of capturing the source tried.

use std::sync::Mutex;

use async_trait::async_trait;
use openrecord_domain::source::CaptureTarget;
use openrecord_media_core::FrameRate;

use super::{start_capture, DISPLAY, WINDOW, WINDOW_REFUSED};
use crate::ports::capture::{
    CaptureError, CaptureSourceId, PermissionKind, PermissionState, VideoCaptureConfig,
    VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession,
    VideoCaptureSourceDescriptor, VideoSourceKind,
};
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

/// Lists one display and one window, answers every permission with
/// `answer`, and counts what it was asked.
struct System {
    answer: Result<PermissionState, ()>,
    asked: Mutex<Vec<PermissionKind>>,
    opened: Mutex<Vec<String>>,
    /// What opening a source fails with.
    fails: Option<CaptureError>,
}

impl System {
    fn answering(answer: Result<PermissionState, ()>) -> Self {
        Self {
            answer,
            asked: Mutex::new(Vec::new()),
            opened: Mutex::new(Vec::new()),
            fails: None,
        }
    }

    fn asked(&self) -> Vec<PermissionKind> {
        self.asked.lock().unwrap().clone()
    }

    fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }
}

fn source(key: &str, kind: VideoSourceKind) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(key),
        kind,
        display_name: "Source".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for System {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![
            source("display-1", VideoSourceKind::Display),
            source("window-1", VideoSourceKind::Window),
        ])
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.asked.lock().unwrap().push(kind);
        self.answer
            .map_err(|()| ApplicationError::Adapter("the system cannot say".into()))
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
        if let Some(error) = &self.fails {
            return Err(error.clone());
        }
        let (_, frames) = crossbeam_channel::bounded(1);
        let (_, events) = crossbeam_channel::bounded(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Idle(source.clone())),
            frames,
            events,
        })
    }
}

fn config() -> VideoCaptureConfig {
    VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    }
}

fn target(key: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.into(),
        label: "Source".into(),
    }
}

#[test]
fn a_refused_screen_capture_opens_nothing_and_says_so() {
    let system = System::answering(Ok(PermissionState::Denied));

    let display = start_capture(&system, &DISPLAY, &target("display-1"), config(), None);
    let window = start_capture(&system, &WINDOW, &target("window-1"), config(), None);

    assert_eq!(display.err().as_deref(), Some(DISPLAY.refused));
    assert_eq!(window.err().as_deref(), Some(WINDOW.refused));
    assert!(system.opened().is_empty(), "a refused source was opened");
    // Asked once per open, never again in its place.
    assert_eq!(
        system.asked(),
        [PermissionKind::ScreenCapture, PermissionKind::ScreenCapture]
    );
}

#[test]
fn a_window_the_system_does_not_let_capture_says_so_and_another_failure_does_not() {
    let mut system = System::answering(Ok(PermissionState::Granted));
    for (error, said) in [
        (CaptureError::WindowRefused, WINDOW_REFUSED),
        (
            CaptureError::BackendError {
                backend: "test".into(),
                message: "another reason".into(),
            },
            WINDOW.failed,
        ),
    ] {
        system.fails = Some(error);
        let window = start_capture(&system, &WINDOW, &target("window-1"), config(), None);
        assert_eq!(window.err().as_deref(), Some(said));
    }
    assert_eq!(
        system.opened(),
        ["window-1", "window-1"],
        "opened once each"
    );
}

#[test]
fn a_granted_or_unanswered_permission_opens_the_source_once() {
    for answer in [
        Ok(PermissionState::Granted),
        Ok(PermissionState::NotDetermined),
        Err(()),
    ] {
        let system = System::answering(answer);
        assert!(start_capture(&system, &DISPLAY, &target("display-1"), config(), None).is_ok());
        assert!(start_capture(&system, &WINDOW, &target("window-1"), config(), None).is_ok());
        assert_eq!(system.opened(), ["display-1", "window-1"], "{answer:?}");
    }
}
