//! The program composes the Program of a studio canvas rather than the
//! active scene when given one (TASK.md 5.7b, ADR-0141): what studio
//! mode puts on air is what Record and Go Live get, a real stinger played
//! over a Program change. Composed on the CPU reference, and the scene
//! check on the WARP software rasterizer: no GPU, capture or encoder.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, FollowedProgram,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::ids::SceneId;
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock};

use super::super::plan::VideoPath;
use super::prepared::SceneDevice;
use super::{scene_canvas, DisplayBackend, EncoderChoice, Prepared, SceneSource, WindowsProgram};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 320,
    height: 180,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

/// A first scene of two colours on air in studio mode, and an empty
/// second scene picked as active and as the Preview.
struct OnAir {
    scenes: Arc<SceneService>,
    second: SceneId,
    program: FollowedProgram,
    studio: Arc<StudioService>,
}

fn on_air() -> OnAir {
    let scenes = Arc::new(SceneService::in_memory());
    let first = scenes.add_scene(Some("On air")).unwrap();
    scenes.set_active(first).unwrap();
    for _ in 0..2 {
        scenes
            .add_source(first, SourceKindTag::Color.default_kind(), None)
            .unwrap();
    }
    let second = scenes.add_scene(Some("Next")).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.enter();
    scenes.set_active(second).unwrap();
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    assert_eq!(studio.program(StudioCanvas::Pc), Some(first));
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    OnAir {
        scenes,
        second,
        program,
        studio,
    }
}

#[test]
fn the_canvas_composes_the_program_and_not_the_active_scene() {
    let s = on_air();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let canvas = scene_canvas(
        Arc::clone(&s.scenes),
        Some(&s.program),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".into(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(|format| {
                CpuSceneCompositor::new(format)
                    .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                    .map_err(|error| error.to_string())
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        clock,
    );
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    opened
        .frames
        .recv_timeout(Duration::from_secs(10))
        .expect("a first frame");
    // The two colours on air, not the empty active scene.
    assert_eq!(canvas.shown().layers, 2);
    // The Transition puts the empty scene on air.
    s.studio.transition(CanvasTarget::Both).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while canvas.shown().layers != 0 {
        assert!(Instant::now() < deadline, "still {:?}", canvas.shown());
        let _ = opened.frames.recv_timeout(Duration::from_millis(100));
    }
    opened.session.stop().unwrap();
}

#[test]
fn the_scene_is_composed_once_the_program_holds_an_item() {
    let s = on_air();
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let prepared = Prepared {
        path: VideoPath::NvencH264,
        device: Some(device),
        display: DisplayBackend::Wgc,
        encoder: None,
        scene_device: SceneDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let source = SceneSource {
        scenes: Arc::clone(&s.scenes),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    // Built only: nothing is probed.
    let following = WindowsProgram::new(EncoderChoice::Auto, None, Arc::clone(&clock))
        .with_scene(source.clone())
        .with_program(s.program.clone());
    let active_only = WindowsProgram::new(EncoderChoice::Auto, None, clock).with_scene(source);
    // The Program holds two colours; the active scene nothing.
    assert!(following.scene_in_use(&prepared).is_some());
    assert!(active_only.scene_in_use(&prepared).is_none());
    s.studio.transition(CanvasTarget::Both).unwrap();
    assert_eq!(s.program.scene(), Some(s.second));
    assert!(following.scene_in_use(&prepared).is_none());
    // An item added in the Preview is not on air until the next
    // Transition, so the scene is not composed for it yet (ADR-0273).
    s.scenes
        .add_source(s.second, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    assert!(following.scene_in_use(&prepared).is_none());
    s.studio.transition(CanvasTarget::Both).unwrap();
    assert!(following.scene_in_use(&prepared).is_some());
}

/// Media time set by the test.
#[derive(Debug, Default)]
struct Clock(std::sync::Mutex<i64>);

impl Clock {
    fn set_ms(&self, ms: i64) {
        *self.0.lock().unwrap() = ms * 1_000_000;
    }
}

impl MediaClock for Clock {
    fn now(&self) -> openrecord_media_core::Timestamp {
        openrecord_media_core::Timestamp::from_nanos(*self.0.lock().unwrap())
    }
}

/// A colour over the whole canvas.
fn full_color(rgba: u32) -> openrecord_domain::source::SourceKind {
    openrecord_domain::source::SourceKind::Color {
        rgba,
        size: openrecord_domain::canvas::Size::new(CANVAS.width, CANVAS.height),
    }
}

/// The luma of the I420 `frame` at `x` on the middle row.
fn luma(frame: &openrecord_media_core::VideoFrame, x: u32) -> u8 {
    let openrecord_media_core::VideoFrame::Cpu { data, stride, .. } = frame else {
        panic!("the CPU reference composes on the CPU");
    };
    data[(CANVAS.height / 2 * stride + x) as usize]
}

#[test]
fn a_real_stinger_plays_over_the_outgoing_then_the_incoming_program() {
    use openrecord_compositor::Stinger;
    use openrecord_domain::studio::Transition;
    use openrecord_media_core::{Timestamp, VideoFrame};

    let scenes = Arc::new(SceneService::in_memory());
    let red = scenes.add_scene(Some("Red")).unwrap();
    scenes.set_active(red).unwrap();
    scenes
        .add_source(red, full_color(0xff_00_00_ff), None)
        .unwrap();
    let blue = scenes.add_scene(Some("Blue")).unwrap();
    scenes
        .add_source(blue, full_color(0x00_00_ff_ff), None)
        .unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, Transition::stinger(200, 100).unwrap());
    // Six frames at 30 fps cutting at 100 ms: white on the left half,
    // clear on the right half, stretched over the canvas.
    let half = VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 2,
        height: 1,
        stride: 8,
        data: Arc::from(vec![255, 255, 255, 255, 0, 0, 0, 0].into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    };
    let stinger = Stinger::new(vec![half; 6], FrameRate::FPS_30, Duration::from_millis(100))
        .expect("a stinger");
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    program.set_stinger(Some(Arc::new(stinger)));
    let clock = Arc::new(Clock::default());
    let canvas = scene_canvas(
        Arc::clone(&scenes),
        Some(&program),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".into(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(|format| {
                CpuSceneCompositor::new(format)
                    .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                    .map_err(|error| error.to_string())
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4_096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // The (left, right) luma of the first frame that satisfies `done`.
    let wait_for = |what: &str, done: &dyn Fn(u8, u8) -> bool| -> (u8, u8) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            let sides = (luma(&captured.frame, 40), luma(&captured.frame, 280));
            if done(sides.0, sides.1) {
                return sides;
            }
        }
    };
    let (red_y, _) = wait_for("red", &|left, right| left == right);
    clock.set_ms(10);
    studio.pick_scene(CanvasTarget::Both, blue).unwrap();
    // Before the cut point: white over the left, red on the right.
    let (white, right) = wait_for("the stinger over red", &|left, _| left > 200);
    assert_eq!(right, red_y, "the outgoing Program under the clear half");
    assert!(white > 200);
    // From the cut point on: blue on the right.
    clock.set_ms(150);
    let (white, blue_y) = wait_for("the stinger over blue", &|left, right| {
        left > 200 && right.abs_diff(red_y) > 10
    });
    assert!(white > 200);
    // Once it has played: blue alone, on both halves.
    clock.set_ms(400);
    let (left, right) = wait_for("blue alone", &|left, _| left < 200);
    assert_eq!((left, right), (blue_y, blue_y));
    opened.session.stop().unwrap();
    assert_eq!(canvas.shown().layers, 1);
}
