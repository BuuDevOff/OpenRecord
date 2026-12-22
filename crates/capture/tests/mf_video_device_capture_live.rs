//! Live check of the Media Foundation camera and capture card capture
//! (ADR-0271).
//!
//! Ignored: it opens the machine's first real video device and streams
//! from it for a moment, which turns the camera's light on and shows as
//! camera use in the system's privacy settings. Run it by hand only on a
//! machine whose owner agrees, with
//! `cargo test -p openrecord-capture --test mf_video_device_capture_live -- --ignored --nocapture`.
//! It goes through the shared session the app uses: it prints the mode
//! Automatic resolves to (size, rate and format, which tells whether the
//! Motion JPEG path ran) and checks the frames come in that size. A
//! different size means the mode set on the device's stream did not
//! survive the reader's output request. Device names and ids are not
//! printed.

#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::video_devices::capture::VideoDeviceCapture;
use openrecord_application::ports::video_devices::VideoDeviceCatalog;
use openrecord_application::services::video_devices::{resolve_mode, VideoDeviceFeeds};
use openrecord_capture::windows::device_capture::MediaFoundationVideoCapture;
use openrecord_capture::windows::video_devices::MediaFoundationVideoDevices;
use openrecord_media_core::{PixelFormat, VideoFrame};

#[test]
#[ignore = "opens the machine's first real camera or capture card and streams from it"]
fn the_first_device_streams_bgra_frames_through_its_session() {
    let catalog = MediaFoundationVideoDevices::new();
    let devices = catalog.devices().expect("listing video devices");
    let Some(device) = devices.first() else {
        println!("no video device: nothing to capture");
        return;
    };
    let modes = catalog
        .modes(&device.id)
        .expect("reading the device's modes");
    let mode = resolve_mode(&modes, None)
        .expect("a mode Automatic can use")
        .mode();
    println!(
        "Automatic: {}x{} at {}/{} fps, {}",
        mode.width, mode.height, mode.frame_rate.num, mode.frame_rate.den, mode.format
    );
    let feeds = VideoDeviceFeeds::new(
        Arc::new(MediaFoundationVideoDevices::new()) as Arc<dyn VideoDeviceCatalog>,
        Arc::new(MediaFoundationVideoCapture::new()) as Arc<dyn VideoDeviceCapture>,
    );
    let mut feed = feeds.subscribe(device.id.clone(), None);
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut frames = 0_u32;
    let mut said = None;
    let started = Instant::now();
    while Instant::now() < deadline && frames < 60 {
        if feed.poll() {
            if let Some(problem) = feed.problem() {
                println!("the session says: {}", problem.reason());
                said = Some(problem.reason());
            }
            if let Some(VideoFrame::Cpu {
                format,
                width,
                height,
                stride,
                data,
                ..
            }) = feed.frame()
            {
                assert_eq!(*format, PixelFormat::Bgra8);
                assert_eq!(*stride, width * 4);
                assert_eq!(data.len(), (stride * height) as usize);
                assert_eq!((*width, *height), (mode.width, mode.height));
                if frames == 0 {
                    println!("first frame {width}x{height} after {:?}", started.elapsed());
                }
                frames += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("{frames} frame(s) in {:?}", started.elapsed());
    drop(feed);
    assert!(frames > 0, "no frame arrived; last problem: {said:?}");
}
