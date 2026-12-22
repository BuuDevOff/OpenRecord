//! The program canvases the app records, streams and feeds the virtual
//! camera with draw cameras and capture cards from the sessions they are
//! given (ADR-0271). Over a device list that lists nothing and a capture
//! that opens nothing: no real device is listed or opened, and the canvas
//! composes on the CPU reference at a small size.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::ports::video_devices::capture::NoVideoDeviceCapture;
use openrecord_application::ports::video_devices::{
    VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, CanvasShown, ProgramCanvas,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::video_devices::{DeviceProblem, VideoDeviceFeeds};
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::source::{CaptureTarget, SourceKind};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock};

use super::on_canvas;

/// Lists no device.
#[derive(Debug)]
struct NoDevicesListed;

impl VideoDeviceCatalog for NoDevicesListed {
    fn backend_id(&self) -> &'static str {
        "empty"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(Vec::new())
    }

    fn modes(&self, _id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        Err(VideoDeviceError::NotFound)
    }
}

/// A CPU canvas of one scene showing a camera that is not connected.
fn camera_canvas() -> ProgramCanvas {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let camera = SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: "camera:not-connected".into(),
            label: "Not connected".into(),
        }),
        mode: None,
    };
    scenes.add_source(scene, camera, None).unwrap();
    let ports = CanvasPorts {
        capture: None,
        capture_unavailable: "No capture in this test.".into(),
        images: Arc::new(ImageFileLoader::new()),
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| error.to_string())
        }),
    };
    let config = CanvasConfig {
        canvas: CanvasFormat {
            width: 320,
            height: 180,
            pixel_format: PixelFormat::I420,
            color_space: ColorSpace::BT709_SDR,
        },
        background: [0, 0, 0],
    };
    ProgramCanvas::new(scenes, ports, config, Arc::new(SystemMediaClock::new()))
}

/// Run `canvas` until it says why a source is not drawn, for up to ten
/// seconds, then stop it.
fn run_until_said(canvas: &ProgramCanvas) -> CanvasShown {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let shown = loop {
        let _ = opened.frames.recv_timeout(Duration::from_millis(50));
        let shown = canvas.shown();
        if !shown.not_drawn.is_empty() || Instant::now() > deadline {
            break shown;
        }
    };
    opened.session.stop().unwrap();
    shown
}

#[test]
fn a_program_canvas_reads_cameras_from_the_sessions_it_is_given() {
    let feeds = Arc::new(VideoDeviceFeeds::new(
        Arc::new(NoDevicesListed),
        Arc::new(NoVideoDeviceCapture),
    ));
    let canvas = on_canvas(camera_canvas(), Some(Arc::clone(&feeds)));
    let shown = run_until_said(&canvas);
    assert_eq!(shown.not_drawn.len(), 1);
    assert_eq!(
        shown.not_drawn[0].reason,
        DeviceProblem::NotConnected.reason()
    );

    let shown = run_until_said(&on_canvas(camera_canvas(), None));
    assert_eq!(
        shown.not_drawn[0].reason,
        "This build cannot capture cameras or capture cards."
    );
}
