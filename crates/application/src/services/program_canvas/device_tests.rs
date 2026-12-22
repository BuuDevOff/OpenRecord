//! Cameras and capture cards on the program canvas (ADR-0271): drawn from
//! the session shared with the previews, over a fake catalog and capture
//! port that deliver synthetic frames. No real device is opened.

use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{SystemMediaClock, Timestamp};

use super::*;
use crate::services::program_output::fakes::CANVAS;
use crate::services::video_devices::fakes::{feeds_of, FakeCapture, FakeCatalog, CAMERA};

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

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A canvas of one scene showing the camera.
fn camera_canvas() -> ProgramCanvas {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let camera = SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: CAMERA.to_owned(),
            label: "Camera".to_owned(),
        }),
        mode: None,
    };
    scenes.add_source(scene, camera, None).unwrap();
    ProgramCanvas::new(
        scenes,
        CanvasPorts {
            capture: None,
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
}

fn run(canvas: &ProgramCanvas) -> VideoCaptureOpenResult {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 100, den: 1 },
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
}

#[test]
fn a_camera_is_drawn_on_the_program_from_the_session_the_previews_share() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = Arc::new(feeds_of(&catalog, &capture));
    // A preview already shows the camera.
    let mut preview = feeds.subscribe(
        crate::ports::video_devices::VideoDeviceId::new(CAMERA),
        None,
    );
    let canvas = camera_canvas().with_video_devices(Arc::clone(&feeds));
    let mut opened = run(&canvas);
    wait_for("the camera's layer", || canvas.shown().layers == 1);
    assert_eq!(canvas.shown().not_drawn.len(), 0);
    preview.poll();
    // One session for both: the device opened once.
    assert_eq!(capture.device().opened.len(), 1);
    assert_eq!(capture.device().most_held, 1);
    opened.session.stop().unwrap();
    drop(preview);
    wait_for("the camera closed", || capture.device().held == 0);
}

#[test]
fn without_feeds_the_program_says_this_build_lacks_them() {
    let canvas = camera_canvas();
    let mut opened = run(&canvas);
    wait_for("the reason", || !canvas.shown().not_drawn.is_empty());
    assert_eq!(
        canvas.shown().not_drawn[0].reason,
        "This build cannot capture cameras or capture cards."
    );
    opened.session.stop().unwrap();
}
