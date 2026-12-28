//! The program canvas the app records, streams and feeds the virtual
//! camera with keeps a source on air while it is edited (ADR-0295): the
//! canvas made by [`scene_canvas`] and [`with_scene_inputs`], as each of
//! them makes its own, composed on the CPU reference at a small size.
//! Images and the display are fakes that take a few frames to come; no
//! display is captured and no GPU or encoder is used.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crossbeam_channel::Sender;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::ports::program::StillImageLoader;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts};
use openrecord_application::services::scene::SceneService;
use openrecord_application::ApplicationError;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{CaptureTarget, Slides, Slideshow, SourceKind, SourceKindTag};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::{scene_canvas, with_scene_inputs, DisplayBackend, SceneSource};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 320,
    height: 180,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

/// The frames read so far, which the fakes wait on.
#[derive(Default)]
struct Slow(AtomicUsize);

impl Slow {
    /// Wait until some frames more were composed.
    fn meanwhile(&self) {
        let enough = self.0.load(Ordering::SeqCst) + 4;
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.0.load(Ordering::SeqCst) < enough && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// A white picture of the canvas's size.
fn white() -> VideoFrame {
    let (width, height) = (CANVAS.width, CANVAS.height);
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(vec![0xFF_u8; (width * height * 4) as usize].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

impl StillImageLoader for Slow {
    fn load(&self, _: &Path) -> Result<VideoFrame, String> {
        self.meanwhile();
        Ok(white())
    }
}

/// A session that sent its one picture.
#[derive(Debug)]
struct Still {
    source: VideoCaptureSourceDescriptor,
    _frames: Sender<CapturedVideoFrame>,
}

impl VideoCaptureSession for Still {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.source
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for Slow {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("fake-display"),
            kind: VideoSourceKind::Display,
            display_name: "Display".into(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }])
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
        self.meanwhile();
        let (sender, frames) = crossbeam_channel::bounded(1);
        let (_, events) = crossbeam_channel::bounded(1);
        let _ = sender.send(CapturedVideoFrame {
            frame: white(),
            source: source.id.clone(),
            capture_pts: Timestamp::from_nanos(0),
            dropped_since_last: 0,
        });
        Ok(VideoCaptureOpenResult {
            session: Box::new(Still {
                source: source.clone(),
                _frames: sender,
            }),
            frames,
            events,
        })
    }
}

/// Whether something bright is in a frame of the canvas.
fn lit(frame: &VideoFrame) -> bool {
    let VideoFrame::Cpu { data, .. } = frame else {
        panic!("the CPU reference composes on the CPU");
    };
    let luma = (CANVAS.width * CANVAS.height) as usize;
    data[..luma].iter().any(|&sample| sample >= 180)
}

/// Show a source of `kind` on the app's canvas, then make each of `edits`
/// in turn, and count the frames without it from the first that shows it.
fn frames_without(kind: SourceKind, edits: Vec<SourceKind>) -> usize {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Edit test")).unwrap();
    scenes.set_active(scene).unwrap();
    let (source, _): (SourceId, _) = scenes.add_source(scene, kind, None).unwrap();
    let slow = Arc::new(Slow::default());
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let from = SceneSource {
        scenes: Arc::clone(&scenes),
        images: Arc::clone(&slow) as _,
        reconnects: None,
        widgets: None,
    };
    let ports = CanvasPorts {
        capture: Some(Arc::clone(&slow) as _),
        capture_unavailable: "No capture in this test.".into(),
        images: Arc::clone(&slow) as _,
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| error.to_string())
        }),
    };
    let config = CanvasConfig {
        canvas: CANVAS,
        background: [0, 0, 0],
    };
    let canvas = scene_canvas(Arc::clone(&scenes), None, ports, config, Arc::clone(&clock));
    let canvas = with_scene_inputs(
        canvas,
        &from,
        DisplayBackend::of_system().region_port(&clock, None),
    );
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_60,
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    let next = || {
        // A fake waits for frames while the first one waits for it.
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            slow.0.fetch_add(1, Ordering::SeqCst);
            if let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(50)) {
                return lit(&captured.frame);
            }
            assert!(Instant::now() < deadline, "no frame came");
        }
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    while !next() {
        assert!(Instant::now() < deadline, "the source never showed");
    }
    let mut missing = 0;
    for edit in edits {
        scenes.set_source_kind(source, edit, None).unwrap();
        // Well past the frames each fake waits for.
        missing += (0..30).filter(|_| !next()).count();
    }
    opened.session.stop().unwrap();
    missing
}

#[test]
fn an_edited_source_never_leaves_the_canvases_of_the_app() {
    let show = |files: &[&str], slide_ms| {
        SourceKind::Slideshow(Slideshow {
            slides: Slides::Files(files.iter().map(|&file| file.to_owned()).collect()),
            slide_ms,
            ..Slideshow::default()
        })
    };
    let missing = frames_without(
        show(&["a.png", "b.png"], 5_000),
        vec![
            show(&["a.png", "b.png"], 9_000),
            show(&["c.png", "d.png"], 9_000),
        ],
    );
    assert_eq!(missing, 0, "frames without the slideshow");

    let display = |cursor| SourceKind::Display {
        target: Some(CaptureTarget {
            key: "fake-display".into(),
            label: "Display".into(),
        }),
        cursor,
    };
    let missing = frames_without(display(true), vec![display(false), display(true)]);
    assert_eq!(missing, 0, "frames without the display");

    // Drawn with the system fonts.
    let text = |said: &str| match SourceKindTag::Text.default_kind() {
        SourceKind::Text {
            size_px,
            align,
            outline,
            ..
        } => SourceKind::Text {
            text: said.to_owned(),
            size_px,
            rgba: 0xFFFF_FFFF,
            align,
            outline,
        },
        _ => unreachable!("a text kind"),
    };
    let missing = frames_without(text("Score 1"), vec![text("Score 2"), text("Score 3")]);
    assert_eq!(missing, 0, "frames without the text");
}
