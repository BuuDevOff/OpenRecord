//! The program canvas loads the images of its layers' image masks, once,
//! and gives them to the filters, as the preview does (ADR-0127).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{ImageMask, MaskChannel, SourceFilter};
use openrecord_domain::source::SourceKindTag;
use openrecord_media_core::{ColorSpace, PixelFormat, SystemMediaClock, Timestamp};

use super::*;
use crate::ports::compositor::CanvasFormat;

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// Layers and sources of each compose.
type Composed = Arc<Mutex<Vec<(usize, usize)>>>;

/// Records what it composes and returns a grey frame of the canvas.
#[derive(Debug)]
struct Recorder {
    composed: Composed,
}

impl SceneComposer for Recorder {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        self.composed
            .lock()
            .unwrap()
            .push((scene.layers.len(), sources.len()));
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// Decodes `ok.png` as a small opaque image and refuses every other
/// path, counting each load.
#[derive(Default)]
struct Images {
    loads: AtomicUsize,
}

impl StillImageLoader for Images {
    fn load(&self, path: &Path) -> Result<VideoFrame, String> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        if path != Path::new("ok.png") {
            return Err("The image could not be read.".into());
        }
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from(vec![255_u8; 16].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(0),
        })
    }
}

/// Says what chains it was given and returns the scene as it is.
#[derive(Default)]
struct Filterer {
    chains: Mutex<Vec<Vec<Vec<LayerFilter>>>>,
}

impl SceneFilterer for Filterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.chains.lock().unwrap().push(filters.to_vec());
        Ok((scene.clone(), sources.to_vec()))
    }
}

struct Fixture {
    composed: Composed,
    images: Arc<Images>,
    canvas: ProgramCanvas,
}

/// A canvas over an active scene of one colour masked by `file`,
/// filtered through `filterer` when given.
fn fixture(file: &str, filterer: Option<Arc<Filterer>>) -> Fixture {
    let scenes = Arc::new(SceneService::in_memory());
    let scene: SceneId = scenes.add_scene(Some("Masked")).unwrap();
    scenes.set_active(scene).unwrap();
    let (_, item) = scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    scenes
        .add_item_filter(
            scene,
            item,
            SourceFilter::ImageMask(ImageMask {
                file: Some(file.to_owned()),
                channel: MaskChannel::Alpha,
                invert: false,
            }),
        )
        .unwrap();
    let composed = Composed::default();
    let made = Arc::clone(&composed);
    let images = Arc::new(Images::default());
    let canvas = ProgramCanvas::new(
        scenes,
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::clone(&images) as Arc<dyn StillImageLoader>,
            composer: Arc::new(move |_| {
                Ok(Box::new(Recorder {
                    composed: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    );
    let canvas = match filterer {
        Some(filterer) => canvas.with_filterer(filterer),
        None => canvas,
    };
    Fixture {
        composed,
        images,
        canvas,
    }
}

fn start(canvas: &ProgramCanvas) -> VideoCaptureOpenResult {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Wait until `count` more frames were composed.
fn wait_frames(composed: &Composed, count: usize) {
    let from = composed.lock().unwrap().len();
    wait_for("more frames", || {
        composed.lock().unwrap().len() >= from + count
    });
}

#[test]
fn a_mask_image_is_loaded_once_and_given_to_the_filters() {
    let filterer = Arc::new(Filterer::default());
    let f = fixture("ok.png", Some(Arc::clone(&filterer)));
    let mut opened = start(&f.canvas);
    // The layer is drawn unmasked until the image is decoded, then with
    // it: the colour frame and the mask image after it.
    let masked = vec![vec![LayerFilter::ImageMask {
        mask: 1,
        channel: MaskChannel::Alpha,
        invert: false,
    }]];
    wait_for("the masked layer", || {
        filterer.chains.lock().unwrap().contains(&masked)
    });
    wait_for("the mask among the sources", || {
        f.composed.lock().unwrap().contains(&(1, 2))
    });
    // A still scene does not load it again.
    wait_frames(&f.composed, 10);
    opened.session.stop().unwrap();
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 1);
}

#[test]
fn a_mask_image_that_cannot_be_read_leaves_the_layer_unmasked() {
    let filterer = Arc::new(Filterer::default());
    let f = fixture("broken.png", Some(Arc::clone(&filterer)));
    let mut opened = start(&f.canvas);
    wait_for("the refusal", || f.images.loads.load(Ordering::SeqCst) == 1);
    wait_frames(&f.composed, 10);
    opened.session.stop().unwrap();
    assert_eq!(f.composed.lock().unwrap().last(), Some(&(1, 1)));
    // A mask without its image filters nothing.
    assert!(filterer.chains.lock().unwrap().is_empty());
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 1);
}

#[test]
fn without_a_filterer_no_mask_image_is_loaded() {
    let f = fixture("ok.png", None);
    let mut opened = start(&f.canvas);
    wait_for("a frame", || !f.composed.lock().unwrap().is_empty());
    wait_frames(&f.composed, 10);
    opened.session.stop().unwrap();
    assert_eq!(f.composed.lock().unwrap().last(), Some(&(1, 1)));
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 0);
}
