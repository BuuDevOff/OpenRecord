//! The program canvas Record and Go Live encode with NVENC, made as the
//! program makes it, mixing a studio fade or wipe on the device (TASK.md
//! 5.7b, ADR-0260, ADR-0291). On the WARP software rasterizer: no GPU, capture or
//! encoder. The frame stamped at the midpoint is the CPU
//! reference's mix of both Programs within 1 on every sample.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoFrameReceiver,
};
use openrecord_application::ports::compositor::{CanvasFormat, Scene};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::{
    CpuSceneCompositor, TransitionKind, WipeDirection, STUDIO_WIPE_SOFTNESS,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{
    CanvasTarget, StudioCanvas, Transition, WipeDirection as StudioDirection,
};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::{device_canvas, SceneShape, SceneSource};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 64,
    height: 36,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

const RED: [u8; 3] = [220, 20, 20];
const BLUE: [u8; 3] = [20, 20, 220];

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

/// A colour source larger than the canvas, so it covers all of it.
fn color([r, g, b]: [u8; 3]) -> SourceKind {
    SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(1920, 1080),
    }
}

/// The Y' and CbCr rows of an NV12 frame, CPU or of `device`.
fn samples(device: &D3d11Device, frame: &VideoFrame) -> Vec<u8> {
    let (width, height) = frame.size();
    match frame {
        VideoFrame::Cpu { data, .. } => data[..(width * height * 3 / 2) as usize].to_vec(),
        VideoFrame::Gpu { handle, .. } => {
            let texture = PooledTexture::from_handle(handle, device).expect("texture of device");
            let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
            (0..height * 3 / 2)
                .flat_map(|y| image.row(y)[..width as usize].to_vec())
                .collect()
        }
    }
}

/// Wait up to ten seconds for a frame composed at `pts`: stamped with its
/// slot, which began less than 50 ms before (ADR-0418).
fn frame_at(frames: &VideoFrameReceiver, pts: Timestamp) -> VideoFrame {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let captured = frames.recv_timeout(left).expect("a frame stamped in time");
        let early = pts.as_nanos().unwrap() - captured.capture_pts.as_nanos().unwrap();
        if (0..50_000_000).contains(&early) {
            return captured.frame;
        }
    }
}

fn max_difference(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

#[test]
fn the_device_canvas_mixes_a_studio_fade_on_the_device() {
    assert_mixed(Transition::fade(1_000).unwrap(), TransitionKind::Fade);
}

/// The direction chosen for the canvas is the one its output is wiped in.
#[test]
fn the_device_canvas_wipes_in_the_direction_chosen() {
    assert_mixed(
        Transition::wipe_toward(StudioDirection::Down, 1_000).unwrap(),
        TransitionKind::Wipe {
            direction: WipeDirection::Down,
            softness: STUDIO_WIPE_SOFTNESS,
        },
    );
}

/// The device canvas following a studio whose transition is `studio_transition`
/// draws its midpoint as the CPU reference draws `kind`.
fn assert_mixed(studio_transition: Transition, kind: TransitionKind) {
    let device = D3d11Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let scenes = Arc::new(SceneService::in_memory());
    let first = scenes.add_scene(Some("First")).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    scenes.set_active(first).unwrap();
    scenes.add_source(first, color(RED), None).unwrap();
    // Two layers, so the start of the fade shows in what the canvas
    // reports.
    for _ in 0..2 {
        scenes.add_source(second, color(BLUE), None).unwrap();
    }
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, studio_transition);
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    let source = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let shape = SceneShape {
        canvas: CANVAS,
        frame_rate: FrameRate::FPS_30,
        encoded: (CANVAS.width, CANVAS.height),
    };
    let test_clock = Arc::new(Clock::default());
    let clock: Arc<dyn MediaClock> = Arc::clone(&test_clock) as Arc<dyn MediaClock>;
    let canvas = device_canvas(&device, &source, Some(&program), None, shape, &clock);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4_096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    frame_at(&opened.frames, Timestamp::new(0, 1_000));

    test_clock.set_ms(100);
    // A frame that read the clock before would start the transition at 0.
    frame_at(&opened.frames, Timestamp::new(100, 1_000));
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    // The fade starts on the first frame drawn after the pick, at 100 ms.
    let deadline = Instant::now() + Duration::from_secs(10);
    while canvas.shown().layers != 2 {
        assert!(Instant::now() < deadline, "the fade did not start");
        std::thread::sleep(Duration::from_millis(2));
    }
    test_clock.set_ms(600);
    let midpoint = frame_at(&opened.frames, Timestamp::new(600, 1_000));
    assert!(
        matches!(midpoint, VideoFrame::Gpu { .. }),
        "mixed on the device"
    );
    let midpoint = samples(&device, &midpoint);
    opened.session.stop().unwrap();

    let reference = CpuSceneCompositor::new(CANVAS).unwrap();
    let plain = |background| Scene {
        background,
        layers: Vec::new(),
    };
    let pts = Timestamp::new(600, 1_000);
    let mixed = reference
        .compose_transition(kind, 0.5, &plain(RED), &plain(BLUE), &[], pts)
        .unwrap();
    let difference = max_difference(&midpoint, &samples(&device, &mixed));
    assert!(difference <= 1, "midway: max |Δ| {difference}");
    for alone in [plain(RED), plain(BLUE)] {
        let alone = reference.compose(&alone, &[], pts).unwrap();
        assert!(max_difference(&midpoint, &samples(&device, &alone)) > 20);
    }
}
