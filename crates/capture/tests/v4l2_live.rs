//! Live capture of the cameras and capture cards of this computer.
//!
//! Needs a video device; the kernel's virtual one will do:
//!
//! ```text
//! sudo modprobe vivid
//! cargo test -p openrecord-capture --test v4l2_live -- --ignored --nocapture
//! ```
//!
//! `OPENRECORD_VIVID=1` also checks the colours of its picture.
//! It prints counts, sizes and formats, never a device's name.

#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use openrecord_application::ports::video_devices::capture::VideoDeviceCapture;
use openrecord_application::ports::video_devices::{VideoDeviceCatalog, VideoDeviceError};
use openrecord_capture::linux::v4l2::{V4l2VideoCapture, V4l2VideoDevices};
use openrecord_media_core::VideoFrame;

/// The picture of vivid, below its text: eight bars, white, yellow, cyan,
/// green, magenta, red, blue and black, at three quarters.
fn assert_bars(pixels: &[[u8; 4]], width: usize, height: usize) {
    let row = &pixels[height * 7 / 8 * width..][..width];
    for (bar, lit) in [7, 3, 6, 2, 5, 1, 4, 0].into_iter().enumerate() {
        let pixel = row[(bar * 2 + 1) * width / 16];
        let expected = [4, 2, 1].map(|channel| if lit & channel == 0 { 0 } else { 191_u8 });
        for (got, expected) in pixel.iter().zip(expected) {
            assert!(got.abs_diff(expected) <= 4, "bar {bar}: {pixel:?}");
        }
    }
}

#[test]
#[ignore = "needs a camera or the vivid driver; run with --ignored"]
fn every_readable_format_of_a_device_gives_pictures_live() {
    let catalog = V4l2VideoDevices::new();
    let devices = catalog.devices().unwrap();
    println!("{} devices", devices.len());
    let device = devices.first().expect("a video device");
    let modes = catalog.modes(&device.id).unwrap();
    println!("{} modes", modes.len());
    assert_ne!(modes.len(), 0);

    let mut tried = Vec::new();
    let vivid = std::env::var_os("OPENRECORD_VIVID").is_some();
    for mode in modes {
        // Slower ones only take longer.
        if mode.frame_rate.num < mode.frame_rate.den * 25 {
            continue;
        }
        if mode.format.preference_rank().is_none() || tried.contains(&mode.format) {
            continue;
        }
        tried.push(mode.format);
        let mut stream = V4l2VideoCapture::new().open(&device.id, mode).unwrap();
        // Held by this stream, it is refused to another.
        let second = V4l2VideoCapture::new().open(&device.id, mode);
        assert_eq!(second.err(), Some(VideoDeviceError::Busy));
        let begun = Instant::now();
        let mut stamps = Vec::new();
        while stamps.len() < 5 && begun.elapsed() < Duration::from_secs(10) {
            let Some(frame) = stream.next_frame().unwrap() else {
                continue;
            };
            let VideoFrame::Cpu {
                width,
                height,
                data,
                pts,
                ..
            } = frame
            else {
                panic!("not a CPU frame");
            };
            assert_eq!((width, height), (mode.width, mode.height));
            let pixels = data.as_chunks::<4>().0;
            assert_eq!(pixels.len(), width as usize * height as usize);
            assert!(pixels.iter().all(|pixel| pixel[3] == 255));
            assert!(
                pixels.iter().any(|pixel| pixel != &pixels[0]),
                "the picture is of one colour"
            );
            if vivid {
                assert_bars(pixels, width as usize, height as usize);
            }
            stamps.push(pts.as_nanos().unwrap());
        }
        println!(
            "{} {width}x{height}: {} pictures in {:?}",
            mode.format,
            stamps.len(),
            begun.elapsed(),
            width = mode.width,
            height = mode.height,
        );
        assert_eq!(stamps.len(), 5);
        assert!(stamps.is_sorted_by(|a, b| a < b));
    }
    assert_ne!(tried.len(), 0);
}
