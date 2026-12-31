//! The program canvas draws a source filtered by a plugin with its filtered
//! picture, and asks nothing of plugins without such a filter (ADR-0451).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use futures::executor::block_on;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::scene::{ChromaKey, PluginFilter, SourceFilter};
use openrecord_domain::source::SourceKindTag;
use openrecord_media_core::SystemMediaClock;

use super::*;
use crate::ports::plugin_filters::{FilterRefusal, PluginFilters, RgbaPicture};
use crate::ports::plugin_sounds::PluginSoundSource;

const CANVAS: CanvasFormat = crate::services::program_output::fakes::CANVAS;

/// The first byte of the picture of each layer of the last compose.
type Drawn = Arc<Mutex<Vec<u8>>>;

#[derive(Debug)]
struct Recorder(Drawn);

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
        let first = |layer: &Layer| match &sources[layer.source] {
            VideoFrame::Cpu { data, .. } => data[0],
            VideoFrame::Gpu { .. } => panic!("a texture"),
        };
        *self.0.lock().unwrap() = scene.layers.iter().map(first).collect();
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![128_u8; size]),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// Makes every byte 77, and counts how often it is asked anything.
#[derive(Debug, Default)]
struct Plugins(AtomicU64);

impl PluginFilters for Plugins {
    fn filters(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn filtering(&self, _: &PluginId) -> Option<u64> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Some(1)
    }

    fn filter(
        &self,
        _: &PluginId,
        _: u32,
        mut picture: RgbaPicture,
        _: Duration,
        _: Duration,
    ) -> Result<RgbaPicture, FilterRefusal> {
        picture.rgba.fill(77);
        Ok(picture)
    }

    fn end_filter(&self, _: &PluginId, _: u32) {}

    fn count_late_filter(&self, _: &PluginId) {}
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No image here.".into())
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn an_item_with_a_plugin_filter_is_drawn_filtered_and_another_is_not() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let color = SourceKindTag::Color.default_kind();
    let (_, item) = scenes.add_source(scene, color, None).unwrap();
    let (drawn, plugins) = (Drawn::default(), Arc::new(Plugins::default()));
    let made = Arc::clone(&drawn);
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            composer: Arc::new(move |_| Ok(Box::new(Recorder(Arc::clone(&made))) as _)),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::new(SystemMediaClock::new()),
    )
    .with_filtered_sources(FilteredSources::new(Arc::clone(&plugins) as _, None));
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
    opened.session.start().unwrap();
    wait_for("the source", || drawn.lock().unwrap().len() == 1);
    let plain = drawn.lock().unwrap()[0];
    assert_ne!(plain, 77);
    assert_eq!(
        plugins.0.load(Ordering::SeqCst),
        0,
        "no filter, no question"
    );

    // The same source a second time, without the filter.
    scenes.duplicate_item(scene, item).unwrap();
    let gray = PluginId::parse("org.example.gray").unwrap();
    let own = SourceFilter::ChromaKey(ChromaKey::default());
    scenes.add_item_filter(scene, item, own).unwrap();
    let filter = scenes
        .add_item_filter(scene, item, SourceFilter::Plugin(PluginFilter::new(gray)))
        .unwrap();
    wait_for("the filtered picture", || {
        *drawn.lock().unwrap() == [77, plain]
    });
    // Switched off, it is as it was.
    scenes
        .set_item_filter_enabled(scene, item, filter, false)
        .unwrap();
    wait_for("the source as it was", || {
        *drawn.lock().unwrap() == [plain, plain]
    });
    opened.session.stop().unwrap();
}
