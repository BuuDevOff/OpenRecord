//! Capture consent and protected content with fake capture ports
//! (ADR-0132). Nothing here opens a real display, window or camera.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crossbeam_channel::bounded;
use futures::executor::block_on;
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::{open_with_consent, permission_for};
use crate::cancellation::cancellation_pair;
use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use crate::services::canvas_loop::{CanvasLoop, CanvasLoopExit, PacingConfig, PacingMode};

/// What the fake system answers when asked for a permission.
#[derive(Debug, Clone, Copy)]
enum Answer {
    State(PermissionState),
    /// The system cannot say.
    Unknown,
}

/// What the fake source does when it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnOpen {
    /// Opens and delivers `frames` frames of its picture.
    Deliver { frames: i64 },
    /// The system refuses at open time, as after a declined prompt.
    Refuse,
}

/// A capture port whose permission answer and open outcome are set by the
/// test. A window source marked protected delivers what the platform
/// renders for capture of a protected or excluded window: black pixels.
#[derive(Debug)]
struct FakeSystem {
    answer: Answer,
    on_open: OnOpen,
    protected: bool,
    asked: Mutex<Vec<PermissionKind>>,
    opens: AtomicUsize,
}

impl FakeSystem {
    fn new(answer: Answer, on_open: OnOpen) -> Self {
        Self {
            answer,
            on_open,
            protected: false,
            asked: Mutex::new(Vec::new()),
            opens: AtomicUsize::new(0),
        }
    }

    fn asked(&self) -> Vec<PermissionKind> {
        self.asked.lock().unwrap().clone()
    }

    fn opens(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }
}

/// The picture a capture of the window delivers: its own pixels, or black
/// where the platform protects or excludes it.
fn pixel(protected: bool) -> u8 {
    if protected {
        0
    } else {
        0xA7
    }
}

fn captured(index: i64, value: u8) -> CapturedVideoFrame {
    let pts = FrameRate::FPS_30.pts(30 + index);
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from(vec![value; 16].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts,
        },
        source: CaptureSourceId::new("fake:window"),
        capture_pts: pts,
        dropped_since_last: 0,
    }
}

#[derive(Debug)]
struct FakeSession {
    descriptor: VideoCaptureSourceDescriptor,
}

impl VideoCaptureSession for FakeSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for FakeSystem {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![source(VideoSourceKind::Window)])
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        self.asked.lock().unwrap().push(kind);
        match self.answer {
            Answer::State(state) => Ok(state),
            Answer::Unknown => Err(ApplicationError::Adapter("the system cannot say".into())),
        }
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let OnOpen::Deliver { frames: count } = self.on_open else {
            return Err(CaptureError::PermissionDenied(
                PermissionKind::ScreenCapture,
            ));
        };
        let (frames_tx, frames) = bounded(usize::try_from(count).unwrap().max(1));
        let (_events_tx, events) = bounded(config.event_queue_capacity);
        for index in 0..count {
            frames_tx
                .send(captured(index, pixel(self.protected)))
                .unwrap();
        }
        Ok(VideoCaptureOpenResult {
            session: Box::new(FakeSession {
                descriptor: source.clone(),
            }),
            frames,
            events,
        })
    }
}

fn source(kind: VideoSourceKind) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("fake:source"),
        kind,
        display_name: "fake".into(),
        native_resolution: Some((2, 2)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

fn open(
    system: &FakeSystem,
    kind: VideoSourceKind,
) -> Result<VideoCaptureOpenResult, CaptureError> {
    block_on(open_with_consent(
        system,
        &source(kind),
        VideoCaptureConfig::default(),
    ))
}

#[test]
fn each_source_kind_needs_its_permission() {
    for kind in [
        VideoSourceKind::Display,
        VideoSourceKind::Window,
        VideoSourceKind::Game,
    ] {
        assert_eq!(permission_for(kind), Some(PermissionKind::ScreenCapture));
    }
    for kind in [VideoSourceKind::Camera, VideoSourceKind::CaptureCard] {
        assert_eq!(permission_for(kind), Some(PermissionKind::Camera));
    }
    assert_eq!(permission_for(VideoSourceKind::SyntheticTest), None);
}

#[test]
fn a_refused_permission_opens_nothing() {
    for (kind, permission) in [
        (VideoSourceKind::Display, PermissionKind::ScreenCapture),
        (VideoSourceKind::Window, PermissionKind::ScreenCapture),
        (VideoSourceKind::Camera, PermissionKind::Camera),
    ] {
        let system = FakeSystem::new(
            Answer::State(PermissionState::Denied),
            OnOpen::Deliver { frames: 1 },
        );
        let error = open(&system, kind).unwrap_err();
        assert!(
            matches!(error, CaptureError::PermissionDenied(asked) if asked == permission),
            "{kind:?}: {error:?}"
        );
        assert_eq!(system.asked(), vec![permission]);
        assert_eq!(system.opens(), 0, "{kind:?} opened despite the refusal");
    }
}

#[test]
fn a_permission_never_asked_opens_once_so_the_system_can_ask() {
    let system = FakeSystem::new(
        Answer::State(PermissionState::NotDetermined),
        OnOpen::Deliver { frames: 1 },
    );
    assert!(open(&system, VideoSourceKind::Display).is_ok());
    assert_eq!(system.asked(), vec![PermissionKind::ScreenCapture]);
    assert_eq!(system.opens(), 1);
}

#[test]
fn a_granted_permission_opens_once() {
    let system = FakeSystem::new(
        Answer::State(PermissionState::Granted),
        OnOpen::Deliver { frames: 1 },
    );
    assert!(open(&system, VideoSourceKind::Camera).is_ok());
    assert_eq!(system.asked(), vec![PermissionKind::Camera]);
    assert_eq!(system.opens(), 1);
}

#[test]
fn a_refusal_at_open_is_returned_as_is_and_never_retried() {
    for answer in [
        Answer::State(PermissionState::NotDetermined),
        Answer::State(PermissionState::Granted),
        Answer::Unknown,
    ] {
        let system = FakeSystem::new(answer, OnOpen::Refuse);
        let error = open(&system, VideoSourceKind::Window).unwrap_err();
        assert!(
            matches!(
                error,
                CaptureError::PermissionDenied(PermissionKind::ScreenCapture)
            ),
            "{answer:?}: {error:?}"
        );
        assert_eq!(system.opens(), 1, "{answer:?}: retried after a refusal");
    }
}

#[test]
fn a_system_that_cannot_say_stays_the_gate_at_open_time() {
    let system = FakeSystem::new(Answer::Unknown, OnOpen::Deliver { frames: 1 });
    assert!(open(&system, VideoSourceKind::Display).is_ok());
    assert_eq!(system.opens(), 1);
}

#[test]
fn a_synthetic_source_asks_for_nothing() {
    let system = FakeSystem::new(
        Answer::State(PermissionState::Denied),
        OnOpen::Deliver { frames: 1 },
    );
    assert!(open(&system, VideoSourceKind::SyntheticTest).is_ok());
    assert_eq!(system.asked(), Vec::<PermissionKind>::new());
    assert_eq!(system.opens(), 1);
}

/// A canvas that hands frames on unchanged.
#[derive(Debug)]
struct PassThrough;

impl FrameConverter for PassThrough {
    fn canvas(&self) -> CanvasFormat {
        CanvasFormat {
            width: 2,
            height: 2,
            pixel_format: PixelFormat::Bgra8,
            color_space: ColorSpace::SRGB,
        }
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

/// Open a window source of `system` and run its frames through a canvas
/// loop to the end. Returns the pixel value of each frame the encoder
/// would get.
fn record_window(system: &FakeSystem) -> Vec<u8> {
    let opened = open(system, VideoSourceKind::Window).unwrap();
    let (output, output_rx) = bounded(64);
    let (_canceller, cancel) = cancellation_pair();
    let report = CanvasLoop {
        converter: Box::new(PassThrough),
        pacing: PacingConfig {
            rate: FrameRate::FPS_30,
            repeat_after: None,
            mode: PacingMode::NewestInSlot,
        },
        clock: Arc::new(ManualMediaClock::new()),
        input: opened.frames,
        output,
        cancel,
    }
    .run();
    assert!(matches!(report.exit, CanvasLoopExit::InputClosed));
    assert_eq!(report.pacing.frames_lost(), 0);
    output_rx
        .try_iter()
        .map(|frame| {
            let VideoFrame::Cpu { data, pts, .. } = &frame.frame else {
                unreachable!()
            };
            assert!(pts.ticks >= Timestamp::new(30, 30).ticks);
            assert!(data.iter().all(|value| *value == data[0]));
            data[0]
        })
        .collect()
}

#[test]
fn a_protected_window_is_recorded_as_the_platform_delivers_it() {
    let mut system = FakeSystem::new(
        Answer::State(PermissionState::Granted),
        OnOpen::Deliver { frames: 12 },
    );
    system.protected = true;
    let frames = record_window(&system);
    // Every frame the platform blacked out reaches the encoder black: not
    // dropped, not replaced by an earlier picture, and the source is not
    // reopened or read some other way to get its pixels.
    assert_eq!(frames, vec![0; 12]);
    assert_eq!(system.opens(), 1);
    assert_eq!(system.asked(), vec![PermissionKind::ScreenCapture]);

    // The same window unprotected: its own pixels, through the same path.
    let open_window = FakeSystem::new(
        Answer::State(PermissionState::Granted),
        OnOpen::Deliver { frames: 12 },
    );
    assert_eq!(record_window(&open_window), vec![0xA7; 12]);
    assert_eq!(open_window.opens(), 1);
}
