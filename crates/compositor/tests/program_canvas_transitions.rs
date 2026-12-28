//! The program canvas, which Record and Go Live encode, drawing a studio
//! fade between two Programs with `CpuSceneCompositor` as its transition
//! composer (TASK.md 5.7b, ADR-0260): the frame stamped at the fade's
//! midpoint is the mix of both scenes, as the compositor's transition
//! draws it, and differs from either scene alone. No GPU is opened.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoFrameReceiver,
};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer, TransitionComposer};
use openrecord_application::ports::program::StillImageLoader;
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, FollowedProgram, ProgramCanvas,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_compositor::{CpuSceneCompositor, Scene, TransitionKind};
use openrecord_domain::canvas::Size;
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 64,
    height: 36,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

const RED: [u8; 3] = [220, 20, 20];
const BLUE: [u8; 3] = [20, 20, 220];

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

/// A colour source larger than the canvas, so it covers all of it.
fn color([r, g, b]: [u8; 3]) -> SourceKind {
    SourceKind::Color {
        rgba: u32::from_be_bytes([r, g, b, 0xFF]),
        size: Size::new(1920, 1080),
    }
}

/// The bytes of a CPU frame.
fn bytes(frame: &VideoFrame) -> Vec<u8> {
    match frame {
        VideoFrame::Cpu { data, .. } => data.to_vec(),
        VideoFrame::Gpu { .. } => panic!("a CPU frame"),
    }
}

/// A scene of nothing but `background`.
fn plain(background: [u8; 3]) -> Scene {
    Scene {
        background,
        layers: Vec::new(),
    }
}

/// The largest |Δ| between two frames of the same size.
fn max_difference(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

/// Wait up to 30 seconds for a frame composed at `pts`: stamped with its
/// slot, which began less than 50 ms before (ADR-0418).
fn frame_at(frames: &VideoFrameReceiver, pts: Timestamp) -> Vec<u8> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let frame = frames.recv_timeout(left).expect("a frame stamped in time");
        let early = pts.as_nanos().unwrap() - frame.capture_pts.as_nanos().unwrap();
        if (0..50_000_000).contains(&early) {
            return bytes(&frame.frame);
        }
    }
}

/// The output of `future`, which the program canvas's `open` completes
/// without waiting.
fn ready<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(output) => output,
        Poll::Pending => panic!("the canvas opens without waiting"),
    }
}

#[test]
fn the_midpoint_of_a_studio_fade_is_the_mix_of_both_programs() {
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
    studio.set_canvas_transition(CanvasTarget::Both, Transition::fade(1_000).unwrap());
    let clock = Arc::new(Clock::default());
    let canvas = ProgramCanvas::new(
        Arc::clone(&scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(NoImages),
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
    )
    .with_program(FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc))
    .with_transitions(Arc::new(|format| {
        CpuSceneCompositor::new(format)
            .map(|composer| Box::new(composer) as Box<dyn TransitionComposer>)
            .map_err(|error| error.to_string())
    }));
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 200, den: 1 },
        frame_queue_capacity: 4_096,
        ..VideoCaptureConfig::default()
    };
    let mut opened = ready(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();

    let reference = CpuSceneCompositor::new(CANVAS).unwrap();
    let (red, blue) = (plain(RED), plain(BLUE));
    let alone = |scene: &Scene, ms| {
        bytes(
            &reference
                .compose(scene, &[], Timestamp::new(ms, 1_000))
                .unwrap(),
        )
    };
    let on_air = frame_at(&opened.frames, Timestamp::new(0, 1_000));
    assert!(max_difference(&on_air, &alone(&red, 0)) <= 1, "red on air");

    clock.set_ms(100);
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    // The fade starts on the first frame drawn after the pick, at 100 ms.
    let deadline = Instant::now() + Duration::from_secs(30);
    while canvas.shown().layers != 2 {
        assert!(Instant::now() < deadline, "the fade did not start");
        std::thread::sleep(Duration::from_millis(2));
    }

    clock.set_ms(600);
    let midpoint = frame_at(&opened.frames, Timestamp::new(600, 1_000));
    let mixed = reference
        .compose_transition(
            TransitionKind::Fade,
            0.5,
            &red,
            &blue,
            &[],
            Timestamp::new(600, 1_000),
        )
        .unwrap();
    let difference = max_difference(&midpoint, &bytes(&mixed));
    assert!(difference <= 1, "midway: max |Δ| {difference}");
    // Neither scene alone.
    assert!(max_difference(&midpoint, &alone(&red, 600)) > 20);
    assert!(max_difference(&midpoint, &alone(&blue, 600)) > 20);

    clock.set_ms(1_100);
    let ended = frame_at(&opened.frames, Timestamp::new(1_100, 1_000));
    assert!(
        max_difference(&ended, &alone(&blue, 1_100)) <= 1,
        "blue once it ends"
    );
    opened.session.stop().unwrap();
}
