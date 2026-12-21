//! Live DXGI Desktop Duplication test (the WGC fallback of ADR-0008).
//!
//! Needs an interactive Windows desktop session, so it is ignored by
//! default. Run it with:
//!
//! ```text
//! cargo test -p openrecord-capture --test dxgi_dup_live -- --ignored --nocapture
//! ```
//!
//! One process may hold one duplication of an output at a time, so every
//! session of the primary display is opened, run and stopped in turn
//! inside this single test.

#![cfg(windows)]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureEvent, CapturedVideoFrame, PermissionKind, PermissionState, VideoCaptureConfig,
    VideoCapturePort, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_capture::windows::duplication::{display_capture_port, DxgiDuplicationPort};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_media_core::{MediaClock, PixelFormat, SystemMediaClock, VideoFrame};

const CAPTURE_FOR: Duration = Duration::from_secs(3);

/// Receive frames for `CAPTURE_FOR`, and at least until the first one
/// arrives or ten seconds pass.
fn collect(frames: &crossbeam_channel::Receiver<CapturedVideoFrame>) -> Vec<CapturedVideoFrame> {
    let started = Instant::now();
    let mut received = Vec::new();
    while started.elapsed() < CAPTURE_FOR
        || (received.is_empty() && started.elapsed() < Duration::from_secs(10))
    {
        if let Ok(frame) = frames.recv_timeout(Duration::from_millis(50)) {
            received.push(frame);
        }
    }
    received
}

fn check_frame(frame: &CapturedVideoFrame, source: &VideoCaptureSourceDescriptor) {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = &frame.frame
    else {
        panic!("the duplication backend produces CPU frames");
    };
    println!(
        "frame: {width}x{height} {format:?}, stride {stride} B, {} B",
        data.len()
    );
    assert_eq!(*format, PixelFormat::Bgra8);
    assert_eq!(Some((*width, *height)), source.native_resolution);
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
}

#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn duplicates_the_primary_display() {
    let clock = Arc::new(SystemMediaClock::new());
    let port = DxgiDuplicationPort::new(clock.clone());
    assert_eq!(
        block_on(port.permission_state(PermissionKind::ScreenCapture)).unwrap(),
        PermissionState::Granted
    );

    let sources = block_on(port.enumerate()).expect("enumerate displays");
    assert!(!sources.is_empty(), "no display found");
    println!("displays: {}", sources.len());
    assert!(sources.iter().all(|s| s.kind == VideoSourceKind::Display));
    // The same sources, in the same order, as the WGC port: a caller can
    // switch backends without translating ids.
    let wgc_sources = block_on(WindowsCapturePort::new(clock.clone()).enumerate()).unwrap();
    let ids = |list: &[VideoCaptureSourceDescriptor]| {
        list.iter()
            .map(|s| s.id.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&sources), ids(&wgc_sources));
    let primary = &sources[0];

    let config = VideoCaptureConfig {
        frame_queue_capacity: 16,
        ..VideoCaptureConfig::default()
    };
    let (mut opened, stats) = port
        .open_with_stats(primary, &config)
        .expect("open display");
    opened.session.start().expect("start capture");
    let frames = collect(&opened.frames);
    opened.session.stop().expect("stop capture");
    let metrics = opened.session.metrics();

    println!(
        "frames received {} in {CAPTURE_FOR:?} (delivered {}, dropped {}, signal losses {})",
        frames.len(),
        metrics.frames_delivered,
        metrics.frames_dropped,
        metrics.signal_losses
    );
    println!(
        "acquired {}, timeouts {}, pointer-only {}, access lost {}, re-created {}, failures {}",
        stats.acquired(),
        stats.timeouts(),
        stats.pointer_only(),
        stats.access_lost(),
        stats.reopened(),
        stats.failures()
    );
    println!(
        "readback: {} frames, mean {:?}, max {:?}",
        stats.frames_read(),
        stats.mean_readback(),
        stats.max_readback()
    );

    // The first acquisition returns the whole desktop even when nothing
    // moves, so there is always at least one frame.
    assert!(!frames.is_empty(), "no frame captured");
    check_frame(&frames[0], primary);
    assert_eq!(
        stats.frames_read(),
        metrics.frames_delivered + metrics.frames_dropped
    );

    // Timestamps are on the media clock and never go backwards.
    let now = clock.now().as_nanos().expect("clock");
    let first = &frames[0];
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

    // The frame stream closes with the session.
    assert!(opened.frames.recv_timeout(Duration::from_secs(1)).is_err());
    let events: Vec<CaptureEvent> = opened.events.try_iter().collect();
    println!("events: {events:?}");
    assert_eq!(events.first(), Some(&CaptureEvent::Started));
    assert_eq!(events.last(), Some(&CaptureEvent::Stopped));
    drop(opened);

    // The duplication was released: the display can be duplicated again,
    // and a session dropped without start or stop cleans up after itself.
    let (unstarted, _) = port
        .open_with_stats(primary, &config)
        .expect("reopen display");
    drop(unstarted);
    let mut again = block_on(port.open(primary, config.clone())).expect("open again");
    again.session.start().expect("start again");
    let frame = again
        .frames
        .recv_timeout(Duration::from_secs(10))
        .expect("a frame from the second session");
    check_frame(&frame, primary);
    again.session.stop().expect("stop again");

    // The port the app would get on this machine. WGC is supported here,
    // so it is the WGC port; both ports list the same displays.
    let selected = display_capture_port(clock);
    assert_eq!(ids(&block_on(selected.enumerate()).unwrap()), ids(&sources));
}
