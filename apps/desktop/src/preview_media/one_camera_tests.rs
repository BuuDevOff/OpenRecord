//! The program and a preview that want one camera in two formats, wired
//! as the app wires them (ADR-0296). Over a fake camera that the last one
//! to open it takes from whoever had it, which is the worst a driver may
//! do: no real device is listed or opened, and everything is composed on
//! the CPU at a small size.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoFrameReceiver,
};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::ports::source_status::{SourceStatus, SourceStatusPort};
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
use openrecord_application::services::source_status::{PreviewSourceStatus, SourceReconnects};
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

const CAMERA: &str = "camera:one";

fn mode(width: u32, height: u32) -> VideoDeviceMode {
    VideoDeviceMode {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        format: DevicePixelFormat::Nv12,
    }
}

/// One camera with two modes. The stream opened last has the device; the
/// ones before it are told it is gone.
#[derive(Debug, Default)]
struct OneCamera {
    /// How many times it was opened, in which mode.
    opened: Mutex<Vec<VideoDeviceMode>>,
    holder: Arc<AtomicUsize>,
    /// How many times its modes were read from the device.
    mode_reads: AtomicUsize,
}

impl VideoDeviceCatalog for OneCamera {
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
        self.mode_reads.fetch_add(1, Ordering::SeqCst);
        Ok(vec![mode(640, 480), mode(1920, 1080)])
    }
}

impl VideoDeviceCapture for OneCamera {
    fn backend_id(&self) -> &'static str {
        "one-camera"
    }

    fn open(
        &self,
        _id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        self.opened.lock().unwrap().push(mode);
        let turn = self.holder.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(Box::new(Stream {
            turn,
            holder: Arc::clone(&self.holder),
        }))
    }
}

struct Stream {
    turn: usize,
    holder: Arc<AtomicUsize>,
}

impl VideoDeviceStream for Stream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        std::thread::sleep(Duration::from_millis(5));
        if self.holder.load(Ordering::SeqCst) != self.turn {
            return Err(VideoDeviceError::Busy);
        }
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

/// Whether the first luma of `frame` is not the black background's.
fn shows_the_camera(frame: &VideoFrame) -> bool {
    match frame {
        VideoFrame::Cpu { data, .. } => data.iter().take(320 * 180).any(|luma| *luma > 100),
        VideoFrame::Gpu { .. } => false,
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_preview_in_another_format_shows_the_programs_camera_and_never_takes_it() {
    let camera = Arc::new(OneCamera::default());
    let feeds = Arc::new(VideoDeviceFeeds::new(
        Arc::clone(&camera) as Arc<dyn VideoDeviceCatalog>,
        Arc::clone(&camera) as Arc<dyn VideoDeviceCapture>,
    ));

    // The program records the camera in Automatic.
    let (on_air, _) = scenes(None);
    let canvas = on_canvas(program_canvas(on_air), Some(Arc::clone(&feeds)));
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    let drawn = |frames: &VideoFrameReceiver| {
        frames
            .recv_timeout(Duration::from_millis(200))
            .is_ok_and(|captured| shows_the_camera(&captured.frame))
    };
    wait_for("the camera in the program", || drawn(&opened.frames));

    // A preview asks for the same camera at 640×480.
    let small = VideoModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    let (staged, source) = scenes(Some(small));
    let media = PreviewMedia {
        regions: None,
        reconnects: Arc::new(SourceReconnects::new()),
        devices: Some(Arc::clone(&feeds)),
        widgets: None,
    };
    let preview: Arc<dyn ProgramPreview> = Arc::new(media.apply(ProgramPreviewService::new(
        Arc::clone(&staged),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        },
        PreviewConfig::DEFAULT,
    )));
    preview.start(192, 108);
    let statuses = PreviewSourceStatus::new(staged, Arc::clone(&preview));
    wait_for("the preview saying which format runs", || {
        statuses.statuses().get(&source)
            == Some(&SourceStatus::OtherFormat {
                running: VideoModeChoice {
                    width: 1920,
                    height: 1080,
                    ..small
                },
            })
    });
    assert!(preview.source_sizes().contains_key(&source), "it is drawn");
    assert!(matches!(
        preview.status(),
        PreviewStatus::Running { ref not_drawn, .. } if not_drawn.is_empty()
    ));

    // Every program frame since still shows the camera, over more than
    // one round of the session that waits (one second).
    while opened.frames.try_recv().is_ok() {}
    for _ in 0..45 {
        let frame = opened
            .frames
            .recv_timeout(Duration::from_secs(20))
            .expect("the program goes on");
        assert!(
            shows_the_camera(&frame.frame),
            "the program lost its camera"
        );
    }
    assert_eq!(canvas.shown().not_drawn, []);
    assert_eq!(*camera.opened.lock().unwrap(), [mode(1920, 1080)]);

    // The settings list its formats without opening it again.
    let reads = camera.mode_reads.load(Ordering::SeqCst);
    let modes = feeds.modes(&VideoDeviceId::new(CAMERA)).unwrap();
    assert_eq!(modes, [mode(640, 480), mode(1920, 1080)]);
    assert_eq!(feeds.known_modes(&VideoDeviceId::new(CAMERA)), Some(modes));
    assert_eq!(camera.mode_reads.load(Ordering::SeqCst), reads);

    // The recording ends: the preview gets the format it asked for.
    opened.session.stop().unwrap();
    drop(opened);
    wait_for("the preview's own format", || {
        statuses.statuses().get(&source) == Some(&SourceStatus::Open)
    });
    assert_eq!(
        *camera.opened.lock().unwrap(),
        [mode(1920, 1080), mode(640, 480)]
    );
    preview.stop();
}
