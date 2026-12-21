//! Live Windows.Graphics.Capture test (ADR-0008).
//!
//! Needs an interactive Windows desktop session, so it is ignored by
//! default. Run it with:
//!
//! ```text
//! cargo test -p openrecord-capture --test wgc_live -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureEvent, VideoCaptureConfig, VideoCapturePort, VideoSourceKind,
};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::{MediaClock, PixelFormat, SystemMediaClock, VideoFrame};

const CAPTURE_FOR: Duration = Duration::from_secs(3);

#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn captures_the_primary_display() {
    assert!(WindowsCapturePort::is_supported(), "WGC not supported");
    let clock = Arc::new(SystemMediaClock::new());
    let port = WindowsCapturePort::new(clock.clone());

    // Displays come first; windows follow, and their titles are user
    // content, so only displays are printed.
    let sources: Vec<_> = block_on(port.enumerate())
        .expect("enumerate displays")
        .into_iter()
        .filter(|source| source.kind == VideoSourceKind::Display)
        .collect();
    assert!(!sources.is_empty(), "no display found");
    for source in &sources {
        println!(
            "display {:<22} {:<30} {:?} max {:?}",
            source.id.as_str(),
            source.display_name,
            source.native_resolution,
            source.max_frame_rate
        );
    }
    let primary = &sources[0];

    let config = VideoCaptureConfig {
        frame_queue_capacity: 16,
        ..VideoCaptureConfig::default()
    };
    let (mut opened, stats) = port
        .open_with_stats(primary, &config)
        .expect("open display");
    opened.session.start().expect("start capture");

    let started = Instant::now();
    let mut frames = Vec::new();
    while started.elapsed() < CAPTURE_FOR {
        if let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(50)) {
            frames.push(frame);
        }
    }
    opened.session.stop().expect("stop capture");
    let metrics = opened.session.metrics();

    println!(
        "frames received {} in {:?} (delivered {}, dropped {})",
        frames.len(),
        CAPTURE_FOR,
        metrics.frames_delivered,
        metrics.frames_dropped
    );
    println!(
        "readback: {} frames, mean {:?}, max {:?}",
        stats.frames_read(),
        stats.mean_readback(),
        stats.max_readback()
    );

    assert!(!frames.is_empty(), "no frame captured in {CAPTURE_FOR:?}");
    let first = &frames[0];
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = &first.frame
    else {
        panic!("the WGC backend produces CPU frames");
    };
    println!(
        "frame: {width}x{height} {format:?}, stride {stride} B, {} B",
        data.len()
    );
    assert_eq!(*format, PixelFormat::Bgra8);
    assert_eq!(Some((*width, *height)), primary.native_resolution);
    assert!(*stride >= width * 4);
    assert_eq!(data.len(), *stride as usize * *height as usize);

    // A real desktop is not a single flat color.
    let sampled: HashSet<[u8; 4]> = data
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(997)
        .copied()
        .collect();
    println!("distinct colors in a 1/997 pixel sample: {}", sampled.len());
    assert!(sampled.len() > 1, "captured frame is a single flat color");

    // Timestamps are on the media clock and never go backwards.
    let now = clock.now().as_nanos().expect("clock");
    for pair in frames.windows(2) {
        assert!(pair[1].capture_pts.ticks >= pair[0].capture_pts.ticks);
    }
    assert!(first.capture_pts.ticks >= 0 && first.capture_pts.ticks <= now);
    if frames.len() > 1 {
        let span = frames[frames.len() - 1].capture_pts.ticks - first.capture_pts.ticks;
        println!(
            "media-clock span of received frames: {:?}",
            Duration::from_nanos(u64::try_from(span).unwrap_or(0))
        );
    }

    let events: Vec<CaptureEvent> = opened.events.try_iter().collect();
    assert_eq!(events.first(), Some(&CaptureEvent::Started));
    assert_eq!(events.last(), Some(&CaptureEvent::Stopped));
}
