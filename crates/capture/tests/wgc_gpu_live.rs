//! Live zero-copy Windows.Graphics.Capture test (ADR-0017).
//!
//! Captures the primary display for a few seconds twice, on the same
//! machine and in the same run: once with GPU delivery (pooled textures of a
//! shared Direct3D 11 device, no readback) and once with the CPU readback of
//! ADR-0008, then prints the per-frame cost of each. The screen content is
//! whatever the desktop shows meanwhile; WGC only delivers a frame when it
//! changes.
//!
//! Needs an interactive Windows desktop session, so it is ignored by
//! default. Measure in release:
//!
//! ```text
//! cargo test --release -p openrecord-capture --test wgc_gpu_live -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureEvent, CapturedVideoFrame, VideoCaptureConfig, VideoCapturePort,
    VideoCaptureSourceDescriptor,
};
use openrecord_capture::windows::{TimingSummary, WgcStats, WindowsCapturePort};
use openrecord_gpu::d3d11::{read_texture, AdapterPreference, D3d11Device, PooledTexture, BACKEND};
use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, SystemMediaClock, VideoFrame};

const CAPTURE_FOR: Duration = Duration::from_secs(5);

/// What one capture pass saw.
struct Pass {
    frames: usize,
    delivered: u64,
    dropped: u64,
    stats: Arc<WgcStats>,
    last: Option<CapturedVideoFrame>,
    events: Vec<CaptureEvent>,
}

/// Capture `source` for `CAPTURE_FOR` with the default queue, checking each
/// frame with `check` and dropping it right away, like a consumer that keeps
/// up. Only the newest frame is kept, for a readback after the pass.
fn capture(
    port: &WindowsCapturePort,
    source: &VideoCaptureSourceDescriptor,
    mut check: impl FnMut(&CapturedVideoFrame),
) -> Pass {
    let config = VideoCaptureConfig::default();
    let (mut opened, stats) = port.open_with_stats(source, &config).expect("open display");
    opened.session.start().expect("start capture");
    let started = Instant::now();
    let mut frames = 0;
    let mut last: Option<CapturedVideoFrame> = None;
    while started.elapsed() < CAPTURE_FOR {
        if let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(50)) {
            check(&frame);
            if let Some(previous) = &last {
                assert!(frame.capture_pts.ticks >= previous.capture_pts.ticks);
            }
            frames += 1;
            last = Some(frame);
        }
    }
    opened.session.stop().expect("stop capture");
    // Frames still queued after stop were captured too.
    for frame in opened.frames.try_iter() {
        check(&frame);
        frames += 1;
        last = Some(frame);
    }
    let metrics = opened.session.metrics();
    Pass {
        frames,
        delivered: metrics.frames_delivered,
        dropped: metrics.frames_dropped,
        stats,
        last,
        events: opened.events.try_iter().collect(),
    }
}

fn line(label: &str, summary: Option<TimingSummary>) {
    match summary {
        Some(summary) => println!("  {label}: {summary}"),
        None => println!("  {label}: no sample"),
    }
}

#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn gpu_delivery_keeps_frames_on_the_gpu_and_costs_less_than_readback() {
    assert!(WindowsCapturePort::is_supported(), "WGC not supported");
    let device = D3d11Device::create(AdapterPreference::Default).expect("hardware device");
    let adapter = device.adapter();
    println!(
        "shared device {} on {} (vendor {:#06x}), feature level {:?}",
        device.id(),
        adapter.description,
        adapter.vendor_id,
        device.feature_level()
    );
    let clock = Arc::new(SystemMediaClock::new());
    let gpu_port = WindowsCapturePort::with_gpu(clock.clone(), Arc::clone(&device));
    assert!(gpu_port.gpu_device().is_some());
    let sources = block_on(gpu_port.enumerate()).expect("enumerate displays");
    let primary = sources.first().expect("a display").clone();
    let native = primary.native_resolution.expect("native resolution");
    println!(
        "display {} {:?} max {:?}",
        primary.display_name, native, primary.max_frame_rate
    );

    // GPU delivery.
    let gpu = capture(&gpu_port, &primary, |captured| {
        let frame = &captured.frame;
        assert_eq!(frame.storage(), FrameStorage::Gpu { backend: BACKEND });
        let VideoFrame::Gpu {
            format,
            width,
            height,
            handle,
            color_space,
            ..
        } = frame
        else {
            unreachable!("storage says GPU");
        };
        assert_eq!(*format, PixelFormat::Bgra8);
        assert_eq!(*color_space, ColorSpace::SRGB);
        assert_eq!((*width, *height), native);
        let texture = PooledTexture::from_handle(handle, &device).expect("a texture of our device");
        assert_eq!(texture.device_id(), device.id());
        assert_eq!(texture.size(), native);
    });
    assert!(gpu.frames > 0, "no frame captured in {CAPTURE_FOR:?}");
    assert_eq!(gpu.events.first(), Some(&CaptureEvent::Started));
    assert_eq!(gpu.events.last(), Some(&CaptureEvent::Stopped));
    assert!(!gpu.events.contains(&CaptureEvent::DeviceLost));
    assert_eq!(gpu.stats.frames_read(), 0, "the GPU path never reads back");
    assert!(gpu.stats.pool_exhausted() <= gpu.dropped);

    // One delivered texture, read back only to check it holds the desktop.
    let last = gpu.last.as_ref().expect("a frame");
    let VideoFrame::Gpu { handle, .. } = &last.frame else {
        unreachable!()
    };
    let texture = PooledTexture::from_handle(handle, &device).unwrap();
    let image = read_texture(&device.lock_context(), texture.texture()).expect("readback");
    assert_eq!((image.width, image.height), native);
    let sampled: HashSet<&[u8; 4]> = (0..image.height)
        .step_by(37)
        .flat_map(|y| image.row(y).as_chunks::<4>().0.iter().step_by(53))
        .collect();
    println!(
        "last GPU frame read back: {}x{}, {} distinct colors in a sparse sample",
        image.width,
        image.height,
        sampled.len()
    );
    assert!(sampled.len() > 1, "captured texture is a single flat color");

    // CPU readback, same display, same consumer.
    let cpu_port = WindowsCapturePort::new(clock);
    let cpu = capture(&cpu_port, &primary, |captured| {
        assert_eq!(captured.frame.storage(), FrameStorage::Cpu);
    });

    println!("--- over {CAPTURE_FOR:?} each, display {native:?} ---");
    for (label, pass) in [("GPU delivery", &gpu), ("CPU readback", &cpu)] {
        println!(
            "{label}: {} frames received ({} delivered, {} dropped)",
            pass.frames, pass.delivered, pass.dropped
        );
        line("callback wall time per frame", pass.stats.callback_times());
    }
    line(
        "GPU copy time per frame (timestamp queries)",
        gpu.stats.gpu_copy_times(),
    );
    println!(
        "  GPU copies untimed: {}, frames dropped for lack of a free texture: {}",
        gpu.stats.gpu_copies_untimed(),
        gpu.stats.pool_exhausted()
    );
    println!(
        "  CPU readback (copy + map + memcpy): {} frames, mean {:?}, max {:?}",
        cpu.stats.frames_read(),
        cpu.stats.mean_readback(),
        cpu.stats.max_readback()
    );
    let gpu_callback = gpu.stats.callback_times().expect("GPU callback samples");
    let cpu_callback = cpu.stats.callback_times().expect("CPU callback samples");
    assert!(
        gpu_callback.mean < cpu_callback.mean,
        "GPU delivery should cost the callback less than readback"
    );
    assert_eq!(device.removed_reason(), Ok(()));
}

/// A consumer that never releases its frames holds every pool texture: the
/// pool stops at twice its capacity and further frames are dropped and
/// counted, instead of allocating without bound.
#[test]
#[ignore = "needs an interactive Windows desktop session; run with --ignored"]
fn a_consumer_holding_every_frame_exhausts_the_pool_and_frames_are_counted_as_dropped() {
    let device = D3d11Device::create(AdapterPreference::Default).expect("hardware device");
    let port = WindowsCapturePort::with_gpu(Arc::new(SystemMediaClock::new()), device);
    let primary = block_on(port.enumerate())
        .expect("enumerate displays")
        .into_iter()
        .next()
        .expect("a display");
    let config = VideoCaptureConfig::default();
    let max_textures = 2 * (config.frame_queue_capacity + 3);
    let (mut opened, stats) = port
        .open_with_stats(&primary, &config)
        .expect("open display");
    opened.session.start().expect("start capture");
    let mut held = Vec::new();
    let started = Instant::now();
    while started.elapsed() < CAPTURE_FOR {
        if let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(50)) {
            held.push(frame);
        }
    }
    opened.session.stop().expect("stop capture");
    held.extend(opened.frames.try_iter());
    let metrics = opened.session.metrics();
    println!(
        "held {} frames (pool cap {max_textures}); delivered {}, dropped {}, of which pool exhausted {}",
        held.len(),
        metrics.frames_delivered,
        metrics.frames_dropped,
        stats.pool_exhausted()
    );
    assert!(held.len() <= max_textures);
    assert!(stats.pool_exhausted() <= metrics.frames_dropped);
    if held.len() == max_textures {
        let reported: u64 = held
            .iter()
            .map(|frame| u64::from(frame.dropped_since_last))
            .sum();
        println!("drops carried by the held frames: {reported}");
    } else {
        println!("the desktop changed too little to fill the pool; exhaustion not exercised");
    }
}

/// A display's frames are lent, not copied (ADR-0439): one held does not
/// change under its holder, and holding many never stops the capture.
#[test]
#[ignore = "needs an interactive Windows desktop session with something moving; run with --ignored"]
fn frames_held_stay_as_they_were_and_the_capture_goes_on() {
    let device = D3d11Device::create(AdapterPreference::Default).expect("hardware device");
    let port = WindowsCapturePort::with_gpu(Arc::new(SystemMediaClock::new()), Arc::clone(&device));
    let sources = block_on(port.enumerate()).expect("enumerate displays");
    let wanted = std::env::var("OPENRECORD_TEST_DISPLAY").ok();
    let source = sources
        .iter()
        .find(|source| {
            wanted
                .as_ref()
                .is_some_and(|name| source.id.to_string().contains(name))
        })
        .unwrap_or(&sources[0]);
    let config = VideoCaptureConfig::default();
    let mut opened = block_on(port.open(source, config)).expect("open the display");
    opened.session.start().expect("start");
    let pixels = |captured: &CapturedVideoFrame| {
        let VideoFrame::Gpu { handle, .. } = &captured.frame else {
            panic!("a frame of the graphics card");
        };
        let texture = PooledTexture::from_handle(handle, &device).expect("our device");
        read_texture(&device.lock_context(), texture.texture())
            .expect("read back")
            .data
    };
    let next = || opened.frames.recv_timeout(Duration::from_secs(2));
    let mut held = Vec::new();
    for _ in 0..6 {
        let frame = next().expect("a frame while others are held");
        let before = pixels(&frame);
        held.push((frame, before));
    }
    for _ in 0..30 {
        next().expect("the capture goes on");
    }
    for (frame, before) in &held {
        assert!(pixels(frame) == *before, "a held frame changed");
    }
    drop(held);
    for _ in 0..30 {
        next().expect("the capture goes on once they are given back");
    }
    // Frames outlive their session.
    let last = next().expect("a last frame");
    let before = pixels(&last);
    opened.session.stop().expect("stop");
    drop(opened);
    assert!(pixels(&last) == before);
}
