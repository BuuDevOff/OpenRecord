//! The virtual camera's canvas passes each layer through its item's
//! filters, as Record and Go Live do (TASK.md 4.7, ADR-0127). On the WARP
//! software rasterizer, with no camera, capture or encoder.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, Scene};
use openrecord_application::ports::virtual_camera::CameraFeedFormat;
use openrecord_application::services::scene::SceneService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::canvas::Size;
use openrecord_domain::scene::{ChromaKey, SourceFilter};
use openrecord_domain::source::SourceKind;
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

use super::super::SceneSource;
use super::format_canvas;
use crate::recording::graphics::AdapterPreference;

const FORMAT: CameraFeedFormat = CameraFeedFormat {
    width: 64,
    height: 36,
    frame_rate: FrameRate::FPS_30,
};

const BASE: [u8; 3] = [200, 100, 50];
const KEY: [u8; 3] = [0, 255, 0];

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

/// `background` alone, composed by the CPU reference.
fn plain(background: [u8; 3]) -> Vec<u8> {
    let format = CanvasFormat {
        width: FORMAT.width,
        height: FORMAT.height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    let scene = Scene {
        background,
        layers: Vec::new(),
    };
    let frame = CpuSceneCompositor::new(format)
        .unwrap()
        .compose(&scene, &[], Timestamp::new(0, 1_000))
        .unwrap();
    samples(&frame)
}

fn close(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1)
}

#[test]
fn the_camera_canvas_filters_each_layer_on_its_device() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes.add_source(scene, color(BASE), None).unwrap();
    let (_, top) = scenes.add_source(scene, color(KEY), None).unwrap();
    let source = SceneSource {
        scenes: Arc::clone(&scenes),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: None,
        widgets: None,
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let canvas = format_canvas(AdapterPreference::Warp, &source, &clock, None, FORMAT);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        frame_queue_capacity: 4,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).expect("it opens");
    opened.session.start().unwrap();
    // Generous: WARP is slow on a loaded machine.
    let wait_for = |what: &str, want: &[u8]| {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let frame = opened
                .frames
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no frame showing {what}"));
            if close(&samples(&frame.frame), want) {
                return;
            }
        }
    };
    // The top layer covers the base.
    wait_for("the top layer", &plain(KEY));
    // A key on the top layer's own colour takes it out: the base shows.
    scenes
        .add_item_filter(
            scene,
            top,
            SourceFilter::ChromaKey(ChromaKey {
                key: KEY,
                similarity: 0.2,
                smoothness: 0.0,
                spill: 0.0,
            }),
        )
        .unwrap();
    wait_for("the top layer keyed out", &plain(BASE));
    opened.session.stop().unwrap();
}
