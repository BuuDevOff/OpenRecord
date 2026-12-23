//! The program preview service drawing a studio fade between two
//! Programs through `CpuPreviewRenderer` as its transition renderer
//! (ADR-0195), with and without filters on both scenes. No GPU is
//! opened.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::compositor::PreviewTransitionRenderer;
use openrecord_application::ports::program::{
    PreviewRenderer, PreviewStatus, ProgramPreview, StillImageLoader,
};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_compositor::{CpuPreviewRenderer, CpuSceneFilterer};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{ChromaKey, SourceFilter};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{FrameRate, MediaClock, Timestamp, VideoFrame};

const WIDTH: u32 = 192;
const HEIGHT: u32 = 108;

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Media time set by the test, in milliseconds.
#[derive(Debug, Default)]
struct Clock(Mutex<i64>);

impl Clock {
    fn set_ms(&self, ms: i64) {
        *self.0.lock().unwrap() = ms;
    }
}

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::new(*self.0.lock().unwrap(), 1_000)
    }
}

/// A colour source covering the 1920 × 1080 canvas.
fn color([r, g, b]: [u8; 3]) -> SourceKind {
    SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(1920, 1080),
    }
}

/// Wait up to 30 seconds for the preview's newest frame to pass `done`.
fn frame_where(preview: &ProgramPreviewService, done: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(frame) = preview.latest() {
            if done(&frame.bgra) {
                return frame.bgra.to_vec();
            }
        }
        assert!(Instant::now() < deadline, "no such frame came");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// R'G'B' of the pixel at `(x, y)` of BGRA rows.
fn pixel(bgra: &[u8], x: u32, y: u32) -> [u8; 3] {
    let at = ((y * WIDTH + x) * 4) as usize;
    [bgra[at + 2], bgra[at + 1], bgra[at]]
}

const RED: [u8; 3] = [220, 20, 20];
const BLUE: [u8; 3] = [20, 20, 220];

/// Two scenes, red and blue, the first active.
fn red_and_blue() -> (Arc<SceneService>, SceneId, SceneId) {
    let scenes = Arc::new(SceneService::in_memory());
    let first = scenes.add_scene(Some("First")).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    scenes.set_active(first).unwrap();
    scenes.add_source(first, color(RED), None).unwrap();
    scenes.add_source(second, color(BLUE), None).unwrap();
    (scenes, first, second)
}

/// Whether two colours differ by at most one on each channel.
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// A one-second studio fade from the first scene of `scenes` to
/// `second`, through a preview made by `setup`: red, mixed midway and at
/// 0.75, then blue.
fn fade_through(
    scenes: &Arc<SceneService>,
    second: SceneId,
    setup: impl FnOnce(ProgramPreviewService) -> ProgramPreviewService,
) {
    let studio = Arc::new(StudioService::new(Arc::clone(scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, Transition::fade(1_000).unwrap());
    let clock = Arc::new(Clock::default());
    let preview = ProgramPreviewService::new(
        Arc::clone(scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            renderer: Arc::new(CpuPreviewRenderer::new()) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
    .with_program(
        Arc::clone(&studio),
        StudioCanvas::Pc,
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .with_transitions(Arc::new(CpuPreviewRenderer::new()) as Arc<dyn PreviewTransitionRenderer>);
    let preview = setup(preview);
    preview.start(WIDTH, HEIGHT);
    frame_where(&preview, |bgra| near(pixel(bgra, 96, 54), RED));

    clock.set_ms(100);
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    // The fade starts on the frame drawn at 100 ms, which shows the
    // incoming scene as the one drawn; midway, both are mixed.
    let deadline = Instant::now() + Duration::from_secs(30);
    while preview.drawn().and_then(|drawn| drawn.scene) != Some(second) {
        assert!(Instant::now() < deadline, "the fade did not start");
        std::thread::sleep(Duration::from_millis(2));
    }
    clock.set_ms(600);
    frame_where(&preview, |bgra| {
        near(pixel(bgra, 0, 0), [120, 20, 120]) && near(pixel(bgra, 191, 107), [120, 20, 120])
    });
    clock.set_ms(850);
    frame_where(&preview, |bgra| near(pixel(bgra, 96, 54), [70, 20, 170]));
    // Once it has played: the incoming Program alone.
    clock.set_ms(1_100);
    frame_where(&preview, |bgra| near(pixel(bgra, 96, 54), BLUE));
    assert!(matches!(
        preview.status(),
        PreviewStatus::Running { problem: None, .. }
    ));
    preview.stop();
}

#[test]
fn a_studio_fade_is_drawn_mixed_in_the_preview_then_the_incoming_program() {
    let (scenes, _, second) = red_and_blue();
    fade_through(&scenes, second, |preview| preview);
}

#[test]
fn a_fade_between_two_filtered_scenes_mixes_both_filtered() {
    let (scenes, first, second) = red_and_blue();
    // Over each colour, a layer its chroma key takes out entirely: drawn
    // unfiltered, it would cover the colour under it.
    for (scene, over) in [(first, [40, 230, 90]), (second, [250, 210, 10])] {
        let (_, item) = scenes.add_source(scene, color(over), None).unwrap();
        scenes
            .add_item_filter(
                scene,
                item,
                SourceFilter::ChromaKey(ChromaKey {
                    key: over,
                    similarity: 0.2,
                    smoothness: 0.0,
                    spill: 0.0,
                }),
            )
            .unwrap();
    }
    fade_through(&scenes, second, |preview| {
        preview.with_filters(Arc::new(CpuSceneFilterer::new()))
    });
}
