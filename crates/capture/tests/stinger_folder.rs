//! A stinger from its folder to the canvas (TASK.md 5.7b, ADR-0141): PNG
//! frames written to a temporary folder are decoded by the image
//! sequence loader, timed by the canvas's stinger settings and drawn by
//! the CPU reference compositor over a scene switch.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use image::{Rgba, RgbaImage};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_capture::ImageSequenceLoader;
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene, Stinger};
use openrecord_domain::studio::StingerSettings;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

const OUTGOING: [u8; 3] = [200, 40, 0];
const INCOMING: [u8; 3] = [0, 90, 230];
const WIDTH: u32 = 8;
const HEIGHT: u32 = 4;

/// A fresh folder in the system's temporary directory, removed with the
/// guard.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir =
            std::env::temp_dir().join(format!("openrecord-stinger-folder-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The opaque color of stinger frame `index`.
fn mark(index: u32) -> [u8; 3] {
    [30, u8::try_from(20 + index * 40).unwrap(), 60]
}

fn solid([r, g, b]: [u8; 3]) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([r, g, b, 255].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    }
}

#[test]
fn a_folder_of_frames_plays_over_the_switch_and_cuts_on_time() {
    // Four frames at 30 fps (133.3 ms), named so that only a natural
    // order plays them right: opaque on the left half, transparent on
    // the right.
    let scratch = Scratch::new();
    for index in 0..4_u32 {
        let [r, g, b] = mark(index);
        RgbaImage::from_fn(WIDTH, HEIGHT, |x, _| {
            if x < WIDTH / 2 {
                Rgba([r, g, b, 255])
            } else {
                Rgba([255, 255, 255, 0])
            }
        })
        .save(
            scratch
                .0
                .join(format!("sting_{}.png", [1, 2, 9, 10][index as usize])),
        )
        .unwrap();
    }
    let frames = ImageSequenceLoader::new().load(&scratch.0).unwrap();
    let settings = StingerSettings::new(&scratch.0, FrameRate::FPS_30, 50).unwrap();
    let transition = settings.transition(frames.len()).unwrap();
    assert_eq!(transition.duration_ms(), 134);
    let stinger = Stinger::new(
        frames,
        settings.frame_rate(),
        transition.cut_point().unwrap(),
    )
    .unwrap();

    let compositor = CpuSceneCompositor::new(CanvasFormat {
        width: WIDTH,
        height: HEIGHT,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    })
    .unwrap();
    let full = Rect::new(0.0, 0.0, 8.0, 4.0);
    let scene = |source| Scene {
        background: [0, 0, 0],
        layers: vec![Layer::new(source, full)],
    };
    let sources = [solid(OUTGOING), solid(INCOMING)];
    let start = FrameRate::FPS_60.pts(30);
    // At 60 fps: stinger frame k/2 on canvas frame k; the cut, 50 ms, on
    // canvas frame 3; the incoming scene alone from frame 8.
    let mut shown = Vec::new();
    for index in 0..10 {
        let drawn = compositor
            .compose_stinger_rgb(
                &stinger,
                start,
                FrameRate::FPS_60.pts(30 + index),
                &scene(0),
                &scene(1),
                &sources,
            )
            .unwrap();
        shown.push((drawn[0], drawn[WIDTH as usize - 1]));
    }
    let expected: Vec<_> = (0..10_u32)
        .map(|index| match index {
            0..3 => (mark(index / 2), OUTGOING),
            3..8 => (mark(index / 2), INCOMING),
            _ => (INCOMING, INCOMING),
        })
        .collect();
    assert_eq!(shown, expected);
}
