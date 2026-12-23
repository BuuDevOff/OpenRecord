//! The program preview service drawing a scene's effects and a stinger on
//! Direct3D 11, against the same service on `CpuPreviewRenderer`
//! (ADR-0127, ADR-0141, ADR-0163), on WARP only.
//!
//! Tolerance, stated before measuring: that of `d3d11_preview_parity`
//! against the CPU preview for layers drawn 1:1, enlarged or uniform,
//! |Δ| ≤ 1 on every sample. The colour sources are uniform, so the
//! filtered copies sample alike whatever their scale, and the stinger
//! frame is enlarged; every sum stays below white.

#![cfg(windows)]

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
use openrecord_compositor::{CpuPreviewRenderer, CpuSceneFilterer, D3d11PreviewRenderer, Stinger};
use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{BlendMode, ChromaKey, ColorCorrection, SourceFilter};
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

const WIDTH: u32 = 192;
const HEIGHT: u32 = 108;

/// The software adapter: this test never uses a hardware GPU.
fn warp() -> Arc<dyn PreviewRenderer> {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    Arc::new(D3d11PreviewRenderer::new(device).expect("renderer"))
}

struct NoImages;

impl StillImageLoader for NoImages {
    fn load(&self, _: &std::path::Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// Media time fixed by the test, in milliseconds.
#[derive(Debug)]
struct Clock(Mutex<i64>);

impl MediaClock for Clock {
    fn now(&self) -> Timestamp {
        Timestamp::new(*self.0.lock().unwrap(), 1_000)
    }
}

fn color([r, g, b]: [u8; 3], size: (u32, u32)) -> SourceKind {
    SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(size.0, size.1),
    }
}

fn preview(
    scenes: &Arc<SceneService>,
    renderer: Arc<dyn PreviewRenderer>,
) -> ProgramPreviewService {
    ProgramPreviewService::new(
        Arc::clone(scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            renderer,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
    .with_filters(Arc::new(CpuSceneFilterer::new()))
}

/// The frame drawn once every source has one, the preview left running.
fn settled_running(preview: &ProgramPreviewService) -> Vec<u8> {
    preview.start(WIDTH, HEIGHT);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ready = matches!(
            preview.status(),
            PreviewStatus::Running { ref not_drawn, problem: None } if not_drawn.is_empty()
        ) && preview.latest().is_some();
        if ready {
            // One more frame of the same state.
            std::thread::sleep(Duration::from_millis(50));
            return preview.latest().unwrap().bgra.to_vec();
        }
        assert!(Instant::now() < deadline, "the preview did not settle");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// [`settled_running`], then the preview stopped.
fn settled(preview: &ProgramPreviewService) -> Vec<u8> {
    let frame = settled_running(preview);
    preview.stop();
    frame
}

fn worst(gpu: &[u8], cpu: &[u8]) -> u8 {
    assert_eq!(gpu.len(), cpu.len());
    gpu.iter()
        .zip(cpu)
        .enumerate()
        .filter(|(index, _)| index % 4 != 3)
        .map(|(_, (g, c))| g.abs_diff(*c))
        .max()
        .unwrap_or(0)
}

#[test]
fn blend_modes_and_filters_draw_on_warp_as_on_the_cpu() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, color([120, 60, 30], (1920, 1080)), None)
        .unwrap();
    let (_, screen) = scenes
        .add_source(scene, color([40, 90, 20], (960, 540)), None)
        .unwrap();
    scenes
        .set_item_blend(scene, screen, BlendMode::Screen)
        .unwrap();
    scenes
        .add_item_filter(
            scene,
            screen,
            SourceFilter::ColorCorrection(ColorCorrection {
                brightness: 0.05,
                contrast: 1.2,
                saturation: 1.5,
                gamma: 1.2,
                hue_shift_degrees: 30.0,
                opacity: 1.0,
            }),
        )
        .unwrap();
    let (_, keyed) = scenes
        .add_source(scene, color([0, 200, 0], (480, 270)), None)
        .unwrap();
    scenes
        .add_item_filter(
            scene,
            keyed,
            SourceFilter::ChromaKey(ChromaKey {
                key: [0, 210, 0],
                similarity: 0.1,
                smoothness: 0.3,
                spill: 0.5,
            }),
        )
        .unwrap();
    let cpu = settled(&preview(&scenes, Arc::new(CpuPreviewRenderer::new())));
    let gpu = settled(&preview(&scenes, warp()));
    let off = worst(&gpu, &cpu);
    println!("effects: max |d| {off} against the CPU preview");
    assert!(off <= 1, "off by {off}");
    // The filters were drawn: without them the frame differs.
    let unfiltered = ProgramPreviewService::new(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        },
        PreviewConfig::DEFAULT,
    );
    assert!(worst(&settled(&unfiltered), &cpu) > 8);
}

/// Ten 4 × 2 frames at 10 frames per second cutting at 500 ms: a
/// horizontal ramp of half-transparent white.
fn stinger() -> Stinger {
    let row: Vec<u8> = (0..4u8)
        .flat_map(|x| [255, 255, 255, 40 + x * 60])
        .collect();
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
fn a_stinger_frame_draws_on_warp_as_on_the_cpu() {
    let draw = |renderer: Arc<dyn PreviewRenderer>| {
        let scenes = Arc::new(SceneService::in_memory());
        let first = scenes.add_scene(Some("First")).unwrap();
        let second = scenes.add_scene(Some("Second")).unwrap();
        scenes.set_active(first).unwrap();
        scenes
            .add_source(first, color([200, 30, 30], (1920, 1080)), None)
            .unwrap();
        scenes
            .add_source(second, color([30, 30, 200], (1920, 1080)), None)
            .unwrap();
        let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
        studio.set_canvas_transition(CanvasTarget::Both, Transition::stinger(1_000, 500).unwrap());
        let clock = Arc::new(Clock(Mutex::new(0)));
        let preview = preview(&scenes, renderer).with_program(
            Arc::clone(&studio),
            StudioCanvas::Pc,
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        preview.set_stinger(Some(Arc::new(stinger()) as Arc<dyn StingerOverlay>));
        let before = settled_running(&preview);
        // The change starts on the next frame; the clock stays put, so
        // every frame after it shows the first stinger frame over the
        // outgoing scene.
        *clock.0.lock().unwrap() = 300;
        studio.pick_scene(CanvasTarget::Both, second).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let during = loop {
            let frame = preview.latest().unwrap().bgra.to_vec();
            if frame != before {
                break frame;
            }
            assert!(Instant::now() < deadline, "the stinger did not show");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(preview.drawn().unwrap().scene, Some(first));
        preview.stop();
        during
    };
    let cpu = draw(Arc::new(CpuPreviewRenderer::new()));
    let gpu = draw(warp());
    let off = worst(&gpu, &cpu);
    println!("stinger: max |d| {off} against the CPU preview");
    assert!(off <= 1, "off by {off}");
}
