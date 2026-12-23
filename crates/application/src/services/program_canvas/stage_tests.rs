//! A canvas of another size than the stage's draws the layout arranged
//! there, whole.

use std::sync::Mutex;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::source::SourceKind;
use openrecord_media_core::{ColorSpace, PixelFormat, SystemMediaClock, Timestamp};

use super::*;

/// Scenes composed, newest last.
type Composed = Arc<Mutex<Vec<Scene>>>;

#[derive(Debug)]
struct Recorder {
    canvas: CanvasFormat,
    composed: Composed,
}

impl SceneComposer for Recorder {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn compose(
        &mut self,
        scene: &Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.composed.lock().unwrap().push(scene.clone());
        let CanvasFormat { width, height, .. } = self.canvas;
        Ok(VideoFrame::Cpu {
            format: self.canvas.pixel_format,
            width,
            height,
            stride: width,
            data: Arc::from(vec![128_u8; (width * height * 3 / 2) as usize].into_boxed_slice()),
            color_space: self.canvas.color_space,
            pts,
        })
    }
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _path: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Where a colour of 960 × 540 at the top left of its scene is drawn on a
/// canvas of `width` × `height`, laid out as on the stage or not.
fn drawn_on(width: u32, height: u32, as_on_the_stage: bool) -> (f32, f32, f32, f32) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("On air")).unwrap();
    scenes.set_active(scene).unwrap();
    let colour = SourceKind::Color {
        rgba: 0xffff_ffff,
        size: Size::new(960, 540),
    };
    scenes.add_source(scene, colour, None).unwrap();
    let composed = Composed::default();
    let made = Arc::clone(&composed);
    let canvas = ProgramCanvas::new(
        scenes,
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |canvas| {
                Ok(Box::new(Recorder {
                    canvas,
                    composed: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CanvasFormat {
                width,
                height,
                pixel_format: PixelFormat::I420,
                color_space: ColorSpace::BT709_SDR,
            },
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    );
    let canvas = if as_on_the_stage {
        canvas.laid_out_as_on_the_stage()
    } else {
        canvas
    };
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // The first frame waits for the sources of the scene.
    opened
        .frames
        .recv_timeout(Duration::from_secs(30))
        .expect("a frame");
    opened.session.stop().unwrap();
    let composed = composed.lock().unwrap();
    let rect = composed[0].layers[0].rect;
    (rect.x, rect.y, rect.width, rect.height)
}

#[test]
fn a_canvas_of_another_size_draws_the_layout_of_the_stage_to_its_scale() {
    // A quarter of the stage is a quarter of any canvas of its shape.
    assert_eq!(drawn_on(128, 72, true), (0.0, 0.0, 64.0, 36.0));
    assert_eq!(drawn_on(384, 216, true), (0.0, 0.0, 192.0, 108.0));
    // On a canvas taller than wide, the stage of the Mobile canvas.
    assert_eq!(drawn_on(108, 192, true), (0.0, 0.0, 96.0, 54.0));
    // Not asked, the canvas has pixels of its own.
    assert_eq!(drawn_on(128, 72, false), (0.0, 0.0, 960.0, 540.0));
}
