//! Go Live with a camera a preview already shows in another format, wired
//! as the app wires them: the format on air wins (ADR-0314). Over a fake
//! camera that is never to be open twice: no real device is listed or
//! opened, and everything is composed on the CPU at a small size.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::ports::program::ProgramPreview;
use openrecord_application::ports::video_devices::capture::{
    VideoDeviceCapture, VideoDeviceStream,
};
use openrecord_application::ports::video_devices::{
    DevicePixelFormat, VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo,
    VideoDeviceMode,
};
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::video_devices::VideoDeviceFeeds;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::{CpuPreviewRenderer, CpuSceneCompositor};
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, SourceKind, VideoModeChoice};
use openrecord_media_core::{
    ColorSpace, FrameRate, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::super::PreviewMedia;
use super::on_canvas;

const CAMERA: &str = "camera:on-air";

fn mode(width: u32, height: u32) -> VideoDeviceMode {
    VideoDeviceMode {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        format: DevicePixelFormat::Nv12,
    }
}

fn choice(width: u32, height: u32) -> VideoModeChoice {
    VideoModeChoice {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
    }
}

/// One camera with two modes, which counts its open streams.
#[derive(Debug, Default)]
struct Camera {
    opened: Mutex<Vec<VideoDeviceMode>>,
    held: Arc<AtomicUsize>,
    opened_twice: AtomicUsize,
}

impl Camera {
    fn opened(&self) -> Vec<VideoDeviceMode> {
        self.opened.lock().unwrap().clone()
    }
}

impl VideoDeviceCatalog for Camera {
    fn backend_id(&self) -> &'static str {
        "one-camera"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(vec![VideoDeviceInfo {
            id: VideoDeviceId::new(CAMERA),
            name: "Camera".into(),
        }])
    }

    fn modes(&self, _id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        Ok(vec![mode(640, 480), mode(1920, 1080)])
    }
}

impl VideoDeviceCapture for Camera {
    fn backend_id(&self) -> &'static str {
        "one-camera"
    }

    fn open(
        &self,
        _id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        self.opened.lock().unwrap().push(mode);
        if self.held.fetch_add(1, Ordering::SeqCst) > 0 {
            self.opened_twice.fetch_add(1, Ordering::SeqCst);
        }
        Ok(Box::new(Stream(Arc::clone(&self.held))))
    }
}

struct Stream(Arc<AtomicUsize>);

impl VideoDeviceStream for Stream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        std::thread::sleep(Duration::from_millis(5));
        Ok(Some(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 4,
            height: 2,
            stride: 16,
            data: Arc::from(vec![0xFF_u8; 4 * 2 * 4]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        }))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Scenes showing the camera in `mode`, and its source.
fn scenes(mode: Option<VideoModeChoice>) -> (Arc<SceneService>, SourceId) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let camera = SourceKind::VideoDevice {
        device: Some(CaptureTarget {
            key: CAMERA.into(),
            label: "Camera".into(),
        }),
        mode,
    };
    let (source, _) = scenes.add_source(scene, camera, None).unwrap();
    (scenes, source)
}

fn program_canvas(scenes: Arc<SceneService>) -> ProgramCanvas {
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

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn going_live_takes_the_programs_camera_format_from_the_preview() {
    let camera = Arc::new(Camera::default());
    let feeds = Arc::new(VideoDeviceFeeds::new(
        Arc::clone(&camera) as Arc<dyn VideoDeviceCatalog>,
        Arc::clone(&camera) as Arc<dyn VideoDeviceCapture>,
    ));

    // Production shows the camera in Automatic, its largest mode.
    let (staged, source) = scenes(None);
    let media = PreviewMedia {
        regions: None,
        reconnects: Arc::new(SourceReconnects::new()),
        devices: Some(Arc::clone(&feeds)),
        widgets: None,
    };
    let preview: Arc<dyn ProgramPreview> = Arc::new(media.apply(ProgramPreviewService::new(
        staged,
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        },
        PreviewConfig::DEFAULT,
    )));
    preview.start(192, 108);
    wait_for("the camera in the preview", || {
        preview.source_sizes().contains_key(&source)
    });
    assert_eq!(camera.opened(), [mode(1920, 1080)]);

    // The program goes on air with the camera at 640×480.
    let (on_air, _) = scenes(Some(choice(640, 480)));
    let canvas = on_canvas(program_canvas(on_air), Some(feeds));
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    wait_for("the program's format", || {
        while opened.frames.try_recv().is_ok() {}
        camera.opened() == [mode(1920, 1080), mode(640, 480)]
    });
    assert!(
        canvas.shown().not_drawn.is_empty(),
        "the program shows its camera"
    );
    assert!(preview.source_sizes().contains_key(&source));

    // Off the air: the preview gets the format it asked for back.
    opened.session.stop().unwrap();
    drop(opened);
    wait_for("the preview's own format", || {
        camera.opened() == [mode(1920, 1080), mode(640, 480), mode(1920, 1080)]
    });
    wait_for("the camera in the preview again", || {
        preview.source_sizes().contains_key(&source)
    });
    preview.stop();
    assert_eq!(camera.opened_twice.load(Ordering::SeqCst), 0);
}
