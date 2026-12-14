//! Publish a moving test pattern through the virtual camera.
//!
//! For the owner's manual test, after installing the camera component
//! (Windows: click Virtual camera in Open Record once, ADR-0033; Linux:
//! `sudo modprobe v4l2loopback exclusive_caps=1 card_label="Open Record"`).
//! It exits without doing anything unless the status is Ready. Then it
//! starts the camera (on Windows a per-user camera that disappears when
//! this program ends), pushes 1280x720 BGRA frames at 30 fps for the
//! given number of seconds (default 60) and stops.
//!
//! ```text
//! cargo run --release -p openrecord-virtual-camera --example test_pattern -- 120
//! ```

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::virtual_camera::{CameraName, VirtualCameraStatus};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const FPS: u32 = 30;

/// Colour bars sliding left, with a white bar sweeping down.
fn pattern(index: u32) -> VideoFrame {
    const BARS: [[u8; 3]; 7] = [
        [192, 192, 192],
        [0, 192, 192],
        [192, 192, 0],
        [0, 192, 0],
        [192, 0, 192],
        [0, 0, 192],
        [192, 0, 0],
    ];
    let (width, height) = (WIDTH as usize, HEIGHT as usize);
    let shift = (index as usize * 8) % width;
    let sweep = (index as usize * 6) % height;
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = if y.abs_diff(sweep) < 8 {
                [255, 255, 255]
            } else {
                BARS[((x + shift) % width) * BARS.len() / width]
            };
            data.extend_from_slice(&[b, g, r, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(i64::from(index), FPS),
    }
}

fn main() {
    let seconds: u64 = std::env::args()
        .nth(1)
        .and_then(|arg| arg.parse().ok())
        .unwrap_or(60);
    let camera = openrecord_virtual_camera::platform_virtual_camera();
    match camera.status() {
        VirtualCameraStatus::Ready => {}
        other => {
            eprintln!("The virtual camera is not ready, nothing was started: {other:?}");
            std::process::exit(1);
        }
    }
    if let Err(error) = camera.start(&CameraName::default()) {
        eprintln!("{error}");
        std::process::exit(1);
    }
    println!("Publishing a test pattern for {seconds} s. Open the camera \"Open Record\".");
    let start = Instant::now();
    let interval = Duration::from_secs(1) / FPS;
    let mut index = 0u32;
    while start.elapsed() < Duration::from_secs(seconds) {
        if let Err(error) = camera.push_frame(&pattern(index)) {
            eprintln!("{error}");
            break;
        }
        index = index.wrapping_add(1);
        let next = interval * index;
        if let Some(wait) = next.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    if let Err(error) = camera.stop() {
        eprintln!("{error}");
        std::process::exit(1);
    }
    println!("Stopped after {index} frames.");
}
