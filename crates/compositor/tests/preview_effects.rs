//! The program preview service drawing on the CPU what a scene holds:
//! blend modes and filter chains (ADR-0127) through `CpuSceneFilterer`
//! and `CpuPreviewRenderer`, and a stinger (ADR-0141) over a Program
//! change through `Stinger`. No GPU is opened.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::compositor::StingerOverlay;
use openrecord_application::ports::program::{
    PreviewRenderer, PreviewStatus, ProgramPreview, StillImageLoader,
};
use openrecord_application::services::program_preview::{
    PreviewConfig, PreviewPorts, ProgramPreviewService,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_compositor::{CpuPreviewRenderer, CpuSceneFilterer, Stinger};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{BlendMode, ChromaKey, ImageMask, MaskChannel, SourceFilter};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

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

fn preview(scenes: &Arc<SceneService>) -> ProgramPreviewService {
    preview_with(scenes, Arc::new(NoImages))
}

fn preview_with(
    scenes: &Arc<SceneService>,
    images: Arc<dyn StillImageLoader>,
) -> ProgramPreviewService {
    ProgramPreviewService::new(
        Arc::clone(scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images,
            renderer: Arc::new(CpuPreviewRenderer::new()) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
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

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
}

#[test]
fn a_multiply_layer_and_a_chroma_key_are_drawn_in_the_preview() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, color([200, 100, 50]), None)
        .unwrap();
    let (_, top) = scenes
        .add_source(scene, color([128, 255, 0]), None)
        .unwrap();
    scenes
        .set_item_blend(scene, top, BlendMode::Multiply)
        .unwrap();
    let preview = preview(&scenes).with_filters(Arc::new(CpuSceneFilterer::new()));
    preview.start(WIDTH, HEIGHT);

    // Multiply: 200 · 128 / 255, 100 · 255 / 255, 50 · 0 / 255.
    let multiplied = [100, 100, 0];
    frame_where(&preview, |bgra| near(pixel(bgra, 96, 54), multiplied));

    // A key on the top layer's own colour takes it out entirely.
    scenes
        .add_item_filter(
            scene,
            top,
            SourceFilter::ChromaKey(ChromaKey {
                key: [128, 255, 0],
                similarity: 0.2,
                smoothness: 0.0,
                spill: 0.0,
            }),
        )
        .unwrap();
    let keyed = frame_where(&preview, |bgra| !near(pixel(bgra, 96, 54), multiplied));
    assert!(
        near(pixel(&keyed, 96, 54), [200, 100, 50]),
        "{:?}",
        pixel(&keyed, 96, 54)
    );
    assert!(matches!(
        preview.status(),
        PreviewStatus::Running { problem: None, .. }
    ));
    preview.stop();
}

/// A 2 × 1 mask: transparent on the left, opaque on the right.
struct HalfMask;

impl StillImageLoader for HalfMask {
    fn load(&self, _: &std::path::Path) -> Result<VideoFrame, String> {
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 2,
            height: 1,
            stride: 8,
            data: Arc::from(vec![0, 0, 0, 0, 0, 0, 0, 255].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 1_000),
        })
    }
}

#[test]
fn an_image_mask_loaded_from_its_path_hides_part_of_a_layer() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let under = [30, 60, 90];
    let over = [240, 200, 10];
    scenes.add_source(scene, color(under), None).unwrap();
    let (_, top) = scenes.add_source(scene, color(over), None).unwrap();
    scenes
        .add_item_filter(
            scene,
            top,
            SourceFilter::ImageMask(ImageMask {
                file: Some("mask.png".into()),
                channel: MaskChannel::Alpha,
                invert: false,
            }),
        )
        .unwrap();
    let preview =
        preview_with(&scenes, Arc::new(HalfMask)).with_filters(Arc::new(CpuSceneFilterer::new()));
    preview.start(WIDTH, HEIGHT);
    frame_where(&preview, |bgra| {
        near(pixel(bgra, 20, 54), under) && near(pixel(bgra, 170, 54), over)
    });
    preview.stop();
}

/// Ten 4 × 2 frames at 10 frames per second, cutting at 500 ms: the left
/// half opaque white, the right half transparent.
fn stinger() -> Stinger {
    let row = [[255, 255, 255, 255], [255, 255, 255, 255], [0; 4], [0; 4]].concat();
    let data: Arc<[u8]> = Arc::from([row.clone(), row].concat().into_boxed_slice());
    let frames = (0..10)
        .map(|_| VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width: 4,
            height: 2,
            stride: 16,
            data: Arc::clone(&data),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 1_000),
        })
        .collect();
    Stinger::new(
        frames,
        FrameRate { num: 10, den: 1 },
        Duration::from_millis(500),
    )
    .unwrap()
}

#[test]
fn a_stinger_covers_the_cut_from_one_program_to_the_next() {
    let red = [220, 20, 20];
    let blue = [20, 20, 220];
    let scenes = Arc::new(SceneService::in_memory());
    let first: SceneId = scenes.add_scene(Some("First")).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    scenes.set_active(first).unwrap();
    scenes.add_source(first, color(red), None).unwrap();
    scenes.add_source(second, color(blue), None).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, Transition::stinger(1_000, 500).unwrap());
    let clock = Arc::new(Clock::default());
    let preview = preview(&scenes).with_program(
        Arc::clone(&studio),
        StudioCanvas::Pc,
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    preview.set_stinger(Some(Arc::new(stinger()) as Arc<dyn StingerOverlay>));
    preview.start(WIDTH, HEIGHT);
    frame_where(&preview, |bgra| near(pixel(bgra, 150, 54), red));

    clock.set_ms(100);
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    // Before the cut point: white over the left half, the outgoing red
    // on the right.
    frame_where(&preview, |bgra| {
        near(pixel(bgra, 20, 54), [255, 255, 255]) && near(pixel(bgra, 150, 54), red)
    });
    // From the cut point: the incoming blue under the stinger.
    clock.set_ms(650);
    frame_where(&preview, |bgra| {
        near(pixel(bgra, 20, 54), [255, 255, 255]) && near(pixel(bgra, 150, 54), blue)
    });
    // Once the stinger has played: blue alone.
    clock.set_ms(1_150);
    frame_where(&preview, |bgra| {
        near(pixel(bgra, 20, 54), blue) && near(pixel(bgra, 150, 54), blue)
    });
    preview.stop();
}
