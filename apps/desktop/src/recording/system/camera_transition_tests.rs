//! The virtual camera's canvas mixes a studio fade of the Program it
//! shows, and plays its stinger, as Record and Go Live do (TASK.md 5.7b,
//! ADR-0260). On the WARP
//! software rasterizer, with no camera, capture or encoder: the frame
//! stamped at the fade's midpoint, read back for the camera, is the CPU
//! reference's mix of both Programs within 1 on every sample.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoFrameReceiver,
};
use openrecord_application::ports::compositor::{CanvasFormat, Scene};
use openrecord_application::ports::virtual_camera::CameraFeedFormat;
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::{CpuSceneCompositor, Stinger, TransitionKind};
use openrecord_domain::canvas::Size;
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

use super::super::SceneSource;
use super::format_canvas;
use crate::recording::graphics::AdapterPreference;

const FORMAT: CameraFeedFormat = CameraFeedFormat {
    width: 64,
    height: 36,
    frame_rate: FrameRate::FPS_30,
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

/// The Y' and CbCr rows of a CPU NV12 frame, without the row padding.
fn samples(frame: &VideoFrame) -> Vec<u8> {
    let (width, height) = frame.size();
    let VideoFrame::Cpu { stride, data, .. } = frame else {
        panic!("the camera gets frames on the CPU");
    };
    (0..(height * 3 / 2) as usize)
        .flat_map(|row| {
            let start = row * *stride as usize;
            data[start..start + width as usize].to_vec()
        })
        .collect()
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
fn the_camera_canvas_mixes_a_studio_fade() {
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
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    let source = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let test_clock = Arc::new(Clock::default());
    let clock: Arc<dyn MediaClock> = Arc::clone(&test_clock) as Arc<dyn MediaClock>;
    let canvas = format_canvas(
        AdapterPreference::Warp,
        &source,
        &clock,
        Some(&program),
        FORMAT,
    );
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
    let midpoint = samples(&frame_at(&opened.frames, Timestamp::new(600, 1_000)));
    opened.session.stop().unwrap();

    let format = CanvasFormat {
        width: FORMAT.width,
        height: FORMAT.height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let reference = CpuSceneCompositor::new(format).unwrap();
    let plain = |background| Scene {
        background,
        layers: Vec::new(),
    };
    let pts = Timestamp::new(600, 1_000);
    let mixed = reference
        .compose_transition(
            TransitionKind::Fade,
            0.5,
            &plain(RED),
            &plain(BLUE),
            &[],
            pts,
        )
        .unwrap();
    let difference = max_difference(&midpoint, &samples(&mixed));
    assert!(difference <= 1, "midway: max |Δ| {difference}");
    for alone in [plain(RED), plain(BLUE)] {
        let alone = reference.compose(&alone, &[], pts).unwrap();
        assert!(max_difference(&midpoint, &samples(&alone)) > 20);
    }
}

/// A stinger plays on the camera's canvas too: over the outgoing Program,
/// then over the incoming one, then the incoming one is alone.
#[test]
fn the_camera_canvas_plays_a_studio_stinger() {
    let scenes = Arc::new(SceneService::in_memory());
    let first = scenes.add_scene(Some("First")).unwrap();
    let second = scenes.add_scene(Some("Second")).unwrap();
    scenes.set_active(first).unwrap();
    scenes.add_source(first, color(RED), None).unwrap();
    scenes.add_source(second, color(BLUE), None).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_canvas_transition(CanvasTarget::Both, Transition::stinger(200, 100).unwrap());
    let program = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    // White on the left half, clear on the right half.
    let half = VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 2,
        height: 1,
        stride: 8,
        data: Arc::from([255, 255, 255, 255, 0, 0, 0, 0].as_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 1_000),
    };
    let stinger = Stinger::new(vec![half; 6], FrameRate::FPS_30, Duration::from_millis(100));
    program.set_stinger(Some(Arc::new(stinger.unwrap())));
    let source = SceneSource {
        scenes,
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let test_clock = Arc::new(Clock::default());
    let clock: Arc<dyn MediaClock> = Arc::clone(&test_clock) as Arc<dyn MediaClock>;
    let canvas = format_canvas(
        AdapterPreference::Warp,
        &source,
        &clock,
        Some(&program),
        FORMAT,
    );
    let config = VideoCaptureConfig::default();
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // The luma of both ends of the first frame that satisfies `done`.
    let wait_for = |what: &str, done: &dyn Fn(u8, u8) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            let Ok(captured) = opened.frames.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            let picture = samples(&captured.frame);
            let (left, right) = (picture[2], picture[FORMAT.width as usize - 3]);
            if done(left, right) {
                return right;
            }
        }
    };
    let red = wait_for("red", &|left, right| left == right);
    // At 0 ms still: a frame reads the clock, then the Program.
    studio.pick_scene(CanvasTarget::Both, second).unwrap();
    let outgoing = wait_for("the stinger over red", &|left, _| left > 230);
    assert_eq!(outgoing, red);
    test_clock.set_ms(150);
    let blue = wait_for("the stinger over blue", &|left, right| {
        left > 230 && right != red
    });
    test_clock.set_ms(400);
    assert_eq!(wait_for("blue alone", &|left, right| left == right), blue);
    opened.session.stop().unwrap();
}
