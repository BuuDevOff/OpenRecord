//! A renderer under load puts frames off (ADR-0106): the preview asks
//! before it filters, asks again until the frame is drawn, and says which
//! frames changed more than a source's picture.

use openrecord_domain::scene::{ColorCorrection, SourceFilter};

use super::*;
use crate::ports::compositor::{LayerFilter, SceneFilterer};

/// Refuses the frames that only have new pictures while `busy`.
#[derive(Default)]
struct Loaded {
    busy: AtomicBool,
    asked: AtomicUsize,
    drawn: AtomicUsize,
}

impl PreviewRenderer for Loaded {
    fn admits(&self, changed: bool) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst);
        changed || !self.busy.load(Ordering::SeqCst)
    }

    fn render(
        &self,
        _scene: &Scene,
        _sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.drawn.fetch_add(1, Ordering::SeqCst);
        Ok(vec![0; (width * height * 4) as usize])
    }
}

/// Counts the scenes it is given and filters nothing.
#[derive(Default)]
struct Filterer(AtomicUsize);

impl SceneFilterer for Filterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        _filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok((scene.clone(), sources.to_vec()))
    }
}

#[test]
fn a_frame_put_off_is_not_filtered_and_is_drawn_once_the_renderer_takes_it() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let display = SourceKind::Display {
        target: Some(CaptureTarget {
            key: DISPLAY_KEY.into(),
            label: "Display one".into(),
        }),
        cursor: false,
    };
    let (_, item) = scenes.add_source(scene, display, None).unwrap();
    let warm = SourceFilter::ColorCorrection(ColorCorrection {
        brightness: 0.2,
        ..ColorCorrection::default()
    });
    scenes.add_item_filter(scene, item, warm.clone()).unwrap();
    let renderer = Arc::new(Loaded::default());
    let filterer = Arc::new(Filterer::default());
    let capture = Arc::new(Capture::default());
    let preview = ProgramPreviewService::new(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: Some(Arc::clone(&capture) as Arc<dyn VideoCapturePort>),
            capture_unavailable: String::new(),
            images: Arc::new(Images::default()),
            renderer: Arc::clone(&renderer) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
    .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let drawn = || renderer.drawn.load(Ordering::SeqCst);
    let asked = || renderer.asked.load(Ordering::SeqCst);
    let runs = || filterer.0.load(Ordering::SeqCst);

    // The first picture of the display changes the scene: drawn, busy or
    // not.
    renderer.busy.store(true, Ordering::SeqCst);
    preview.start(192, 108);
    wait_for("the capture", || capture.opened() == 1);
    capture.push(1920, 1080);
    wait_for("the display filtered and drawn", || {
        runs() == 1 && preview.source_sizes().len() == 1
    });

    // Another of the same size is put off, and asked about again and
    // again without being filtered.
    let (before, asks) = (drawn(), asked());
    let sequence = preview.latest().unwrap().sequence;
    capture.push(1920, 1080);
    wait_for("three more asks", || asked() >= asks + 3);
    assert_eq!((drawn(), runs()), (before, 1));
    assert_eq!(preview.latest().unwrap().sequence, sequence);

    // Nothing else changes, and it is drawn once there is time for it.
    renderer.busy.store(false, Ordering::SeqCst);
    wait_for("the frame put off", || drawn() == before + 1);
    assert_eq!(runs(), 2);

    // An edit that moves no layer is drawn at once under load.
    renderer.busy.store(true, Ordering::SeqCst);
    scenes.add_item_filter(scene, item, warm).unwrap();
    wait_for("the edit", || drawn() == before + 2);
    preview.stop();
}
