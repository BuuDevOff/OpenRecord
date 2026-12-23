//! A slideshow from its folder to the program canvas (ADR-0165): PNG
//! files written to a temporary folder are listed by the folder lister,
//! decoded by the image file loader and handed to the canvas's composer
//! in turn, as the canvas's clock moves.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use image::{Rgba, RgbaImage};
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, Scene, SceneComposer,
};
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::scene::SceneService;
use openrecord_capture::{ImageFileLoader, ImageFolderLister};
use openrecord_domain::source::{SlideTransition, Slides, Slideshow, SlideshowEnd, SourceKind};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, PixelFormat, Timestamp, VideoFrame,
};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 16,
    height: 16,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

/// A fresh folder in the system's temporary directory, removed with the
/// guard.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-slideshow-folder-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The first pixel of the first source of the last compose, as RGBA.
type Seen = Arc<Mutex<Option<[u8; 4]>>>;

/// Remembers the first source frame's first pixel and returns a black
/// canvas.
#[derive(Debug)]
struct Recording {
    seen: Seen,
}

impl SceneComposer for Recording {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        _scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        if let Some(VideoFrame::Cpu { format, data, .. }) = sources.first() {
            let pixel = match format {
                PixelFormat::Bgra8 => [data[2], data[1], data[0], data[3]],
                _ => [data[0], data[1], data[2], data[3]],
            };
            *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(pixel);
        }
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![16_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

fn wait_for(seen: &Seen, rgba: [u8; 4]) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let now = *seen.lock().unwrap_or_else(PoisonError::into_inner);
        if now == Some(rgba) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waited for {rgba:?}, saw {now:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_folder_of_pngs_plays_on_the_program_canvas_by_its_clock() {
    let scratch = Scratch::new();
    let colors = [
        ("slide 2.png", [0, 200, 0, 255]),
        ("slide 10.png", [0, 0, 200, 255]),
        ("slide 1.png", [200, 0, 0, 255]),
    ];
    for (name, rgba) in colors {
        RgbaImage::from_pixel(4, 3, Rgba(rgba))
            .save(scratch.0.join(name))
            .unwrap();
    }
    fs::write(scratch.0.join("notes.txt"), b"not an image").unwrap();

    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let show = Slideshow {
        slides: Slides::Folder(scratch.0.to_str().unwrap().to_owned()),
        slide_ms: 1_000,
        transition: SlideTransition::Cut,
        end: SlideshowEnd::Loop,
        shuffle: false,
    };
    scenes
        .add_source(scene, SourceKind::Slideshow(show), Some("Slides"))
        .unwrap();

    let seen = Seen::default();
    let made = Arc::clone(&seen);
    let clock = Arc::new(ManualMediaClock::new());
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(move |_| {
                Ok(Box::new(Recording {
                    seen: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::clone(&clock) as Arc<dyn openrecord_media_core::MediaClock>,
    )
    .with_image_folders(Arc::new(ImageFolderLister::new()));
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 100, den: 1 },
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
    opened.session.start().unwrap();

    // The natural order of the names: 1, 2, 10.
    wait_for(&seen, [200, 0, 0, 255]);
    clock.advance(Duration::from_millis(1_000));
    wait_for(&seen, [0, 200, 0, 255]);
    clock.advance(Duration::from_millis(1_000));
    wait_for(&seen, [0, 0, 200, 255]);
    clock.advance(Duration::from_millis(1_000));
    wait_for(&seen, [200, 0, 0, 255]);
    assert_eq!(canvas.shown().not_drawn, []);
    opened.session.stop().unwrap();
}
