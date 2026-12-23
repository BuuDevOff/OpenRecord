//! Reconnect on the program canvas (ADR-0197): a source asked for is
//! closed and opened again while the canvas runs, the others stay open,
//! over a fake capture port that counts what it opened.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{SystemMediaClock, Timestamp};

use super::*;
use crate::services::program_output::fakes::CANVAS;

/// Returns an empty frame of the canvas.
#[derive(Debug)]
struct Blank;

impl SceneComposer for Blank {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![0_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// Refuses every image.
struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

#[derive(Debug)]
struct Quiet(VideoCaptureSourceDescriptor);

impl VideoCaptureSession for Quiet {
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

/// Lists two displays and counts the captures opened of each.
#[derive(Default)]
struct Displays {
    first: AtomicUsize,
    second: AtomicUsize,
}

fn descriptor(key: &str) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(key),
        kind: VideoSourceKind::Display,
        display_name: "Display".into(),
        native_resolution: Some((64, 36)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for Displays {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor("d:1"), descriptor("d:2")])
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
        let count = if source.id.as_str() == "d:1" {
            &self.first
        } else {
            &self.second
        };
        count.fetch_add(1, Ordering::SeqCst);
        let (_frames_in, frames) = bounded(1);
        let (_events_in, events) = bounded(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(Quiet(source.clone())),
            frames,
            events,
        })
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn display(key: &str) -> SourceKind {
    SourceKind::Display {
        target: Some(CaptureTarget {
            key: key.to_owned(),
            label: "Display".to_owned(),
        }),
        cursor: false,
    }
}

#[test]
fn a_reconnect_reopens_the_asked_source_while_the_canvas_runs() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let (asked, _) = scenes.add_source(scene, display("d:1"), None).unwrap();
    scenes.add_source(scene, display("d:2"), None).unwrap();
    let capture = Arc::new(Displays::default());
    let reconnects = Arc::new(SourceReconnects::new());
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: Some(Arc::clone(&capture) as Arc<dyn VideoCapturePort>),
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(|_| Ok(Box::new(Blank) as Box<dyn SceneComposer>)),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .with_reconnects(Arc::clone(&reconnects));
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 100, den: 1 },
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    wait_for("both captures", || {
        capture.first.load(Ordering::SeqCst) == 1 && capture.second.load(Ordering::SeqCst) == 1
    });
    reconnects.request(asked);
    wait_for("the asked capture again", || {
        capture.first.load(Ordering::SeqCst) == 2
    });
    // Once only, and the other source was left open.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(capture.first.load(Ordering::SeqCst), 2);
    assert_eq!(capture.second.load(Ordering::SeqCst), 1);
    opened.session.stop().unwrap();
}
