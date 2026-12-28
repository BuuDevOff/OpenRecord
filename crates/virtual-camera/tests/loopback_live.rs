//! The Linux camera written to a real v4l2loopback device and read back by
//! another program, `ffmpeg`, as a video call would (ADR-0016).
//!
//! It needs the kernel module, a device this user may write to, and
//! `ffmpeg`, so it waits to be asked for:
//!
//! ```text
//! sudo modprobe v4l2loopback exclusive_caps=1 card_label="Open Record"
//! cargo test -p openrecord-virtual-camera --test loopback_live -- --ignored --nocapture --test-threads 1
//! ```

#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::virtual_camera::{
    CameraName, VirtualCameraPort, VirtualCameraStatus,
};
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use openrecord_virtual_camera::linux::linux_virtual_camera;
use openrecord_virtual_camera::loopback::detect;

/// Left half red, right half blue, in BT.709 full range.
fn halves(width: u32, height: u32, index: i64) -> VideoFrame {
    let row: Vec<u8> = (0..width)
        .flat_map(|x| {
            if x < width / 2 {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            }
        })
        .collect();
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: row.repeat(height as usize).into(),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(index, 30),
    }
}

/// Write a picture of `size` thirty times a second while `ffmpeg` reads
/// the fifth it sees, as the bytes the device gave.
fn read_back(size: (u32, u32)) -> (Vec<u8>, String) {
    let camera = linux_virtual_camera();
    assert_eq!(camera.status(), VirtualCameraStatus::Ready);
    camera.start(&CameraName::default()).unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Running);
    let node = detect(Path::new("/sys")).unwrap().node;
    let over = Arc::new(AtomicBool::new(false));
    let read = {
        let over = Arc::clone(&over);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            let read = Command::new("timeout")
                .args(["20", "ffmpeg", "-hide_banner", "-f", "v4l2", "-i"])
                .arg(node)
                .args(["-vf", "select=gte(n\\,4)", "-frames:v", "1"])
                .args(["-f", "rawvideo", "-c:v", "rawvideo", "-"])
                .stdin(Stdio::null())
                .output();
            over.store(true, Ordering::Release);
            read
        })
    };
    let mut index = 0;
    while !over.load(Ordering::Acquire) {
        camera.push_frame(&halves(size.0, size.1, index)).unwrap();
        index += 1;
        thread::sleep(Duration::from_millis(33));
    }
    camera.stop().unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Ready);
    let read = read.join().unwrap().unwrap();
    let said = String::from_utf8_lossy(&read.stderr).into_owned();
    assert!(read.status.success(), "{said}");
    (read.stdout, said)
}

#[test]
#[ignore = "needs the v4l2loopback module, a device and ffmpeg"]
fn another_program_reads_the_picture_live() {
    // The second time, the same device takes another size.
    for (given, expected) in [((1280, 720), (1280, 720)), ((2560, 1440), (1920, 1080))] {
        let (bytes, said) = read_back(given);
        println!("{said}");
        let (width, height) = expected;
        assert_eq!(bytes.len(), width * height * 2, "{said}");
        let middle = height / 2 * width * 2;
        let at = |x: usize| -> [u8; 4] { bytes[middle + x * 2..][..4].try_into().unwrap() };
        // Y, Cb, Y, Cr of BT.709 limited range.
        for (x, colour) in [
            (width / 4, [63, 102, 63, 240]),
            (width * 3 / 4, [32, 240, 32, 118]),
        ] {
            let read = at(x);
            assert!(
                read.iter()
                    .zip(colour)
                    .all(|(read, wanted)| read.abs_diff(wanted) <= 1),
                "{read:?} for {colour:?}"
            );
        }
    }
}

#[test]
#[ignore = "needs the v4l2loopback module and a device"]
fn a_device_another_program_writes_to_is_refused_live() {
    let first = linux_virtual_camera();
    first.start(&CameraName::default()).unwrap();
    first.push_frame(&halves(640, 360, 0)).unwrap();
    thread::sleep(Duration::from_millis(500));
    let second = linux_virtual_camera();
    let refused = second.start(&CameraName::default());
    println!("{refused:?}");
    assert!(refused.is_err());
    first.stop().unwrap();
    second.start(&CameraName::default()).unwrap();
    second.stop().unwrap();
}
