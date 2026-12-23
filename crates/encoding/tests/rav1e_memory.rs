//! What a rav1e session holds stops growing (docs/benchmarks.md, "Memory
//! while recording with rav1e").
//!
//! rav1e gives the packet of a picture only once 13 newer ones are fed
//! (its look-ahead at the fastest preset), and keeps the pictures it still
//! predicts from. On a slow machine those fill over many seconds, which
//! reads like a leak in a short benchmark. Here the heap of the process,
//! counted by the allocator, is read after every picture: once both are
//! full it must not go above what it was, for as many keyframe intervals
//! as the test runs, and a picture costs at most a known number of bytes a
//! pixel.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_encoding::Rav1eVideoEncoder;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};

struct CountingAllocator;

static LIVE_BYTES: AtomicI64 = AtomicI64::new(0);

fn count(bytes: usize, sign: i64) {
    LIVE_BYTES.fetch_add(
        sign * i64::try_from(bytes).unwrap_or(i64::MAX),
        Ordering::Relaxed,
    );
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches an atomic, which never allocates.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size(), 1);
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size(), 1);
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(layout.size(), -1);
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(layout.size(), -1);
        count(new_size, 1);
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// Frames between keyframes: short, so that several intervals run.
const GOP: u32 = 24;

fn config(width: u32, height: u32) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        // Not a bitrate: rav1e's rate control overflows, which a debug
        // build reports, on pictures this easy.
        rate_control: RateControlMode::ConstantQuality { quality: 30 },
        gop: GopConfig {
            keyframe_interval_frames: GOP,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

/// Bars that move, so no two pictures are the same.
fn frame(width: u32, height: u32, index: i64) -> VideoFrame {
    let shift = u32::try_from(index * 3 % 4096).unwrap();
    let mut data: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| u8::try_from((x * 3 + y + shift) % 220 + 16).unwrap())
        .collect();
    data.resize((width * height * 3 / 2) as usize, 128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width,
        height,
        stride: width,
        data: Arc::from(data),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

/// Bytes the session holds after each of `frames` pictures, its packets
/// let go as they come.
fn held(width: u32, height: u32, frames: i64) -> Vec<i64> {
    let before = LIVE_BYTES.load(Ordering::Relaxed);
    let mut encoder = Rav1eVideoEncoder::new(config(width, height)).unwrap();
    let mut packets = Vec::with_capacity(4);
    let mut series = Vec::with_capacity(usize::try_from(frames).unwrap());
    let own = i64::try_from(series.capacity() * size_of::<i64>()).unwrap();
    for index in 0..frames {
        encoder.feed(&frame(width, height, index)).unwrap();
        encoder.drain(&mut packets).unwrap();
        packets.clear();
        series.push(LIVE_BYTES.load(Ordering::Relaxed) - before - own);
    }
    series
}

/// Pictures after which the look-ahead and the pictures it predicts from
/// are full, with a whole keyframe interval to spare: 19 fill them.
const WARM: usize = 2 * GOP as usize;

/// Bytes a pixel a session may hold at this size: 282 measured. The
/// padding around each picture weighs less in larger ones (178 at 640x360,
/// 144 at 1280x720).
const BYTES_PER_PIXEL: i64 = 400;

#[test]
fn a_session_holds_no_more_once_its_look_ahead_is_full() {
    let (width, height) = (320, 180);
    let pixels = i64::from(width * height);
    let series = held(width, height, 5 * i64::from(GOP));
    println!(
        "bytes a pixel after each picture: {:?}",
        series.iter().map(|b| b / pixels).collect::<Vec<_>>()
    );
    let (warm, later) = series.split_at(WARM);
    let warm = warm.iter().max().copied().unwrap();
    let most = later.iter().max().copied().unwrap();
    println!("{warm} bytes once warm, {most} at most after");
    // Less than one more picture, which is a byte and a half a pixel.
    assert!(
        most <= warm + pixels,
        "it goes on growing: {warm} bytes once warm, {most} later"
    );
    assert!(
        most <= BYTES_PER_PIXEL * pixels,
        "{} bytes a pixel",
        most / pixels
    );
}
