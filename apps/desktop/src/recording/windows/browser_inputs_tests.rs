//! The program canvases the app records, streams and feeds the virtual
//! camera with draw browser sources from the app's shared pages
//! (ADR-0313), once [`with_scene_inputs`] wired them. Composed on the CPU
//! reference at a small size; the page's process is a thread of the test
//! (`browser_pages_tests`): no browser, no window, no GPU and no encoder.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::canvas::Size;
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};

use super::{with_scene_inputs, DisplayBackend, SceneSource};
use crate::browser_pages::tests::page_over_green;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

/// The luma of an I420 frame in the middle of its left and right halves.
fn halves(frame: &VideoFrame) -> (u8, u8) {
    let VideoFrame::Cpu { data, stride, .. } = frame else {
        panic!("a CPU frame");
    };
    let at = |x: u32| data[(HEIGHT / 2 * stride + x) as usize];
    (at(WIDTH / 4), at(WIDTH * 3 / 4))
}

#[test]
fn the_recorded_program_shows_a_page_over_the_scene_with_its_transparency() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let scene = SceneSource {
        scenes: page_over_green(Size::new(WIDTH, HEIGHT)),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let ports = CanvasPorts {
        capture: None,
        capture_unavailable: "No capture in this test.".into(),
        images: Arc::clone(&scene.images),
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| error.to_string())
        }),
    };
    let config = CanvasConfig {
        canvas: CanvasFormat {
            width: WIDTH,
            height: HEIGHT,
            pixel_format: PixelFormat::I420,
            color_space: ColorSpace::BT709_SDR,
        },
        background: [0, 0, 0],
    };
    let canvas = with_scene_inputs(
        ProgramCanvas::new(Arc::clone(&scene.scenes), ports, config, Arc::clone(&clock)),
        &scene,
        DisplayBackend::of_system(),
        &clock,
        None,
    );
    let mut opened = block_on(canvas.open(
        &canvas.descriptor(),
        VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 4,
            ..VideoCaptureConfig::default()
        },
    ))
    .expect("it opens");
    opened.session.start().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    // BT.709 limited range: red is 63, green 173.
    let near = |luma: u8, expected: u8| luma.abs_diff(expected) <= 2;
    let shown = loop {
        assert!(Instant::now() < deadline, "no page: {:?}", canvas.shown());
        let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        let halves = halves(&frame.frame);
        if near(halves.0, 63) {
            break halves;
        }
    };
    opened.session.stop().unwrap();
    assert!(
        near(shown.1, 173),
        "the scene behind the clear half: {shown:?}"
    );
    assert_eq!(canvas.shown().not_drawn.len(), 0);
}
