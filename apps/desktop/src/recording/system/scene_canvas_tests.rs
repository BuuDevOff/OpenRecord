//! The program canvas the app records and streams draws the sources the
//! preview draws once [`with_scene_inputs`] gave it the app's inputs
//! (ADR-0332): a text source with the system fonts (ADR-0139), a
//! slideshow of a folder (ADR-0165) and a video file (ADR-0193). Composed
//! on the CPU reference at a small size, with no capture, GPU or encoder.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, CanvasShown, ProgramCanvas,
};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::source::{Slides, Slideshow, SourceKind, SourceKindTag, VideoFile};
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock};

use super::{scene_canvas, with_scene_inputs, DisplayBackend, SceneSource};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 320,
    height: 180,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

/// A folder under the system's temporary directory, removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A 4 × 4 24-bit BMP of one colour.
fn bmp(blue: u8, green: u8, red: u8) -> Vec<u8> {
    let (width, height) = (4_u32, 4_u32);
    let pixels = width * height * 3;
    let mut data = Vec::new();
    data.extend_from_slice(b"BM");
    data.extend_from_slice(&(54 + pixels).to_le_bytes());
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(&54_u32.to_le_bytes());
    data.extend_from_slice(&40_u32.to_le_bytes());
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&1_u16.to_le_bytes());
    data.extend_from_slice(&24_u16.to_le_bytes());
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(&pixels.to_le_bytes());
    data.extend_from_slice(&[0; 16]);
    for _ in 0..width * height {
        data.extend_from_slice(&[blue, green, red]);
    }
    data
}

/// An active scene holding a text source and a slideshow of `folder`.
fn scenes_with_text_and_slideshow(folder: &std::path::Path) -> Arc<SceneService> {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Canvas test")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, SourceKindTag::Text.default_kind(), None)
        .unwrap();
    let slideshow = Slideshow {
        slides: Slides::Folder(folder.to_string_lossy().into_owned()),
        ..Slideshow::default()
    };
    scenes
        .add_source(scene, SourceKind::Slideshow(slideshow), None)
        .unwrap();
    scenes
}

fn ports() -> CanvasPorts {
    CanvasPorts {
        capture: None,
        capture_unavailable: "No capture in this test.".into(),
        images: Arc::new(ImageFileLoader::new()),
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| error.to_string())
        }),
    }
}

const CONFIG: CanvasConfig = CanvasConfig {
    canvas: CANVAS,
    background: [0, 0, 0],
};

/// The canvas the app makes of `scenes`, on the CPU.
fn app_canvas(scenes: Arc<SceneService>, clock: &Arc<dyn MediaClock>) -> ProgramCanvas {
    let scene = SceneSource {
        scenes: Arc::clone(&scenes),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let canvas = scene_canvas(scenes, None, ports(), CONFIG, Arc::clone(clock));
    with_scene_inputs(
        canvas,
        &scene,
        DisplayBackend::of_system().region_port(clock, None),
    )
}

/// What `canvas` shows once its first frame is sent, from when on the
/// sources still opening are said not drawn, and `settled` accepts it.
fn shown_once(canvas: &ProgramCanvas, settled: impl Fn(&CanvasShown) -> bool) -> CanvasShown {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    let first = opened
        .frames
        .recv_timeout(Duration::from_secs(10))
        .expect("a first frame");
    assert_eq!(first.frame.size(), (CANVAS.width, CANVAS.height));
    // The text is rasterized and the slide decoded on threads of their own.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut shown = canvas.shown();
    while !settled(&shown) && Instant::now() < deadline {
        let _ = opened.frames.recv_timeout(Duration::from_millis(100));
        shown = canvas.shown();
    }
    opened.session.stop().unwrap();
    shown
}

#[test]
fn the_program_canvas_draws_text_and_a_slideshow_folder() {
    let scratch = Scratch(
        std::env::temp_dir().join(format!("openrecord-scene-canvas-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&scratch.0);
    std::fs::create_dir_all(&scratch.0).unwrap();
    std::fs::write(scratch.0.join("slide 1.bmp"), bmp(255, 0, 0)).unwrap();
    std::fs::write(scratch.0.join("slide 2.bmp"), bmp(0, 255, 0)).unwrap();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());

    let canvas = app_canvas(scenes_with_text_and_slideshow(&scratch.0), &clock);
    let shown = shown_once(&canvas, |shown| shown.layers == 2);
    assert_eq!(shown.not_drawn, Vec::new(), "every source is drawn");
    assert_eq!(shown.layers, 2, "{shown:?}");

    // The bare canvas, without the system fonts or the folder lister,
    // says both are not drawn: what the app's canvas adds is what draws
    // them.
    let bare = ProgramCanvas::new(
        scenes_with_text_and_slideshow(&scratch.0),
        ports(),
        CONFIG,
        clock,
    );
    let reasons = [
        "Text is not drawn yet.",
        "Slideshow folders are not read in this build.",
    ];
    let refused = |shown: &CanvasShown| {
        shown.not_drawn.len() == 2
            && reasons
                .iter()
                .all(|reason| shown.not_drawn.iter().any(|entry| entry.reason == *reason))
    };
    let shown = shown_once(&bare, refused);
    assert_eq!(shown.layers, 0, "{shown:?}");
    assert!(refused(&shown), "{shown:?}");
}

/// The reason the canvas gives for its one source once it gives one.
fn reason_given(canvas: &ProgramCanvas) -> String {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // The file is opened on a thread of its own: wait for its answer.
    let deadline = Instant::now() + Duration::from_secs(10);
    let reason = loop {
        let _ = opened.frames.recv_timeout(Duration::from_millis(100));
        let shown = canvas.shown();
        if let Some(entry) = shown.not_drawn.first() {
            break entry.reason.clone();
        }
        assert!(Instant::now() < deadline, "no reason given: {shown:?}");
    };
    opened.session.stop().unwrap();
    reason
}

#[test]
fn the_program_canvas_opens_video_files_with_the_system_reader() {
    // A file that is not there: the reader answers from the file system
    // alone, before Media Foundation is started.
    let missing = std::env::temp_dir().join(format!(
        "openrecord-scene-canvas-video-{}.mp4",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&missing);
    let scenes = || {
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Video test")).unwrap();
        scenes.set_active(scene).unwrap();
        let video = VideoFile {
            file: Some(missing.to_string_lossy().into_owned()),
            ..VideoFile::default()
        };
        scenes
            .add_source(scene, SourceKind::VideoFile(video), None)
            .unwrap();
        scenes
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());

    let canvas = app_canvas(scenes(), &clock);
    assert_eq!(reason_given(&canvas), "The video file is missing.");

    // Without the app's reader the canvas cannot play it at all.
    let bare = ProgramCanvas::new(scenes(), ports(), CONFIG, clock);
    assert_eq!(
        reason_given(&bare),
        "Video files are not played in this build."
    );
}
