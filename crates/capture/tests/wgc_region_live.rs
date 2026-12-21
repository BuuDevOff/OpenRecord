//! Live region capture with Windows.Graphics.Capture (ADR-0107).
//!
//! Needs an interactive Windows desktop session, so it is ignored by
//! default and never run in CI. Run it with:
//!
//! ```text
//! cargo test -p openrecord-capture --test wgc_region_live -- --ignored --nocapture
//! ```
//!
//! It captures a quarter of the primary display through the CPU readback
//! path, prints the display layout (ids and rectangles only, no window
//! titles) and checks that the frames have the region's size.

#![cfg(windows)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    locate_region, CaptureRegion, CaptureRegionError, DesktopRect, RegionCapturePort,
    VideoCaptureConfig, VideoCapturePort, VideoSourceKind,
};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::{PixelFormat, SystemMediaClock, VideoFrame};

const CAPTURE_FOR: Duration = Duration::from_secs(2);

#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn captures_a_region_of_the_primary_display() {
    assert!(WindowsCapturePort::is_supported(), "WGC not supported");
    let port = WindowsCapturePort::new(Arc::new(SystemMediaClock::new()));

    let layout = block_on(RegionCapturePort::display_layout(&port)).expect("display layout");
    for display in &layout {
        println!(
            "display {:<24} bounds {:?} pixels {:?} primary {}",
            display.source.as_str(),
            display.bounds,
            display.pixel_size,
            display.primary
        );
    }
    let primary = layout
        .iter()
        .find(|display| display.primary)
        .expect("a primary display");
    let source = block_on(port.enumerate())
        .expect("enumerate")
        .into_iter()
        .find(|source| source.kind == VideoSourceKind::Display && source.id == primary.source)
        .expect("the primary display is enumerated");

    // The middle quarter of the primary display, located from desktop
    // coordinates as a region picker would.
    let bounds = primary.bounds;
    let quarter = DesktopRect::new(
        bounds.x + i32::try_from(bounds.width / 4).unwrap(),
        bounds.y + i32::try_from(bounds.height / 4).unwrap(),
        bounds.width / 2,
        bounds.height / 2,
    );
    let (found, region) = locate_region(quarter, &layout).expect("the quarter is on a display");
    assert_eq!(found.source, primary.source);
    println!("region {region:?}");

    let config = VideoCaptureConfig {
        frame_queue_capacity: 8,
        ..VideoCaptureConfig::default()
    };
    let too_big = CaptureRegion::new(1, 0, primary.pixel_size.0, 1);
    assert!(matches!(
        port.open_region_with_stats(&source, &config, too_big),
        Err(openrecord_application::ports::capture::CaptureError::UnsupportedConfig(_))
    ));
    assert!(too_big
        .validate(primary.pixel_size)
        .is_err_and(|error| matches!(error, CaptureRegionError::OutsideSource { .. })));

    let (mut opened, stats) = port
        .open_region_with_stats(&source, &config, region)
        .expect("open the region");
    opened.session.start().expect("start capture");
    let started = Instant::now();
    let mut frames = Vec::new();
    while started.elapsed() < CAPTURE_FOR {
        if let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(50)) {
            frames.push(frame);
        }
    }
    opened.session.stop().expect("stop capture");
    println!(
        "frames {}; readback mean {:?}, max {:?}",
        frames.len(),
        stats.mean_readback(),
        stats.max_readback()
    );

    assert!(!frames.is_empty(), "no frame captured in {CAPTURE_FOR:?}");
    for captured in &frames {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = &captured.frame
        else {
            panic!("the readback path produces CPU frames");
        };
        assert_eq!(*format, PixelFormat::Bgra8);
        assert_eq!((*width, *height), (region.width, region.height));
        assert!(*stride >= width * 4);
        assert_eq!(data.len(), *stride as usize * *height as usize);
    }
}
