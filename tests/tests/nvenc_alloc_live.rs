//! The NVENC hot path allocates nothing once warm (ADR-0050).
//!
//! The Direct3D 11 compositor turns small CPU images with moving noise
//! into 1080p NV12 textures, and an NVENC encoder (H.264 and HEVC, with
//! and without B-frames) encodes 60 frames to warm up, then 300 more. A
//! counting allocator counts the heap allocations of the encoding thread
//! during `feed` and `drain` only: the compositor's own allocation per
//! frame (the handle of its output texture) is not the encoder's.
//!
//! - Packets dropped after every frame: at most 0.1 allocations per frame,
//!   and none as large as a packet (the payload is copied once, into an
//!   arena, not into a fresh buffer).
//! - Packets held like the recorder's queue does (the last 64): at most
//!   0.1 allocations per frame, amortized.
//!
//! Runs only where an NVIDIA GPU with NVENC is present, and prints
//! SKIPPED elsewhere.

#![cfg(windows)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_nvenc::{NvencBackend, NVENC_BACKEND_ID};

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static LARGEST: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it.
    static COUNTING: Cell<bool> = const { Cell::new(false) };
}

fn note(size: usize) {
    if COUNTING.try_with(Cell::get).unwrap_or(false) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        LARGEST.fetch_max(u64::try_from(size).unwrap_or(u64::MAX), Ordering::Relaxed);
    }
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches atomics and a const thread-local, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// Run `f` with this thread's allocations counted.
fn counted<R>(f: impl FnOnce() -> R) -> R {
    COUNTING.set(true);
    let result = f();
    COUNTING.set(false);
    result
}

const RATE: FrameRate = FrameRate::FPS_60;
const CANVAS: (u32, u32) = (1920, 1080);
const SOURCE: (u32, u32) = (480, 270);
const SOURCES: u32 = 4;
const WARM_UP: i64 = 60;
const MEASURED: i64 = 300;
/// Packets the recorder's queue holds at most (`packet_queue_capacity`).
const HELD: usize = 64;

/// The NVIDIA device and its NVENC backend, or `None` (and a SKIPPED line).
fn nvenc() -> Option<(Arc<D3d11Device>, NvencBackend)> {
    let device = match D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) {
        Ok(device) => device,
        Err(error) => {
            println!("SKIPPED: no NVIDIA adapter: {error}");
            return None;
        }
    };
    let backend = NvencBackend::new(Arc::clone(&device));
    match backend.probe() {
        Ok(_) => Some((device, backend)),
        Err(error) => {
            println!("SKIPPED: {error}");
            None
        }
    }
}

fn hash(x: u32, y: u32) -> u32 {
    (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D)
}

/// BGRA images with gradients and blocks of noise that move from one
/// image to the next.
fn sources() -> Vec<Arc<[u8]>> {
    let (width, height) = SOURCE;
    (0..SOURCES)
        .map(|index| {
            let mut data = Vec::with_capacity(width as usize * height as usize * 4);
            for y in 0..height {
                for x in 0..width {
                    let [noise, _, _, _] = hash(x / 8 + index * 5, y / 8 + index).to_le_bytes();
                    let [red, _, _, _] = (x + index * 24).to_le_bytes();
                    let [green, _, _, _] = (y + index * 12).to_le_bytes();
                    data.extend_from_slice(&[noise, green, red, 255]);
                }
            }
            Arc::from(data.into_boxed_slice())
        })
        .collect()
}

fn frame(sources: &[Arc<[u8]>], index: i64) -> VideoFrame {
    let (width, height) = SOURCE;
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::clone(&sources[usize::try_from(index).unwrap() % sources.len()]),
        color_space: ColorSpace::SRGB,
        pts: RATE.pts(index),
    }
}

fn config(codec: VideoCodec, b_frames: u8) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width: CANVAS.0,
        height: CANVAS.1,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 12_000,
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 120,
            max_b_frames: b_frames,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: if b_frames == 0 {
            LatencyMode::LowLatency
        } else {
            LatencyMode::HighQuality
        },
    }
}

/// What the measured frames allocated.
#[derive(Debug)]
struct Measured {
    allocations: u64,
    largest: u64,
    smallest_packet: usize,
    packets: usize,
}

/// Encode `WARM_UP` and then `MEASURED` frames, counting the allocations
/// of `feed` and `drain` during the measured ones. The last `hold`
/// packets are kept alive, the others dropped after each frame.
fn run(
    device: &Arc<D3d11Device>,
    encoder: &mut Box<dyn VideoEncoder + Send>,
    sources: &[Arc<[u8]>],
    hold: usize,
) -> Measured {
    let mut compositor = D3d11Compositor::new(
        Arc::clone(device),
        CanvasFormat {
            width: CANVAS.0,
            height: CANVAS.1,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        },
    )
    .expect("compositor");
    let mut drained = Vec::with_capacity(16);
    let mut kept: VecDeque<EncodedPacket> = VecDeque::with_capacity(hold + 16);
    let mut measured = Measured {
        allocations: 0,
        largest: 0,
        smallest_packet: usize::MAX,
        packets: 0,
    };
    for index in 0..WARM_UP + MEASURED {
        let canvas = compositor.convert(&frame(sources, index)).expect("convert");
        let counting = index >= WARM_UP;
        let before = ALLOCATIONS.load(Ordering::Relaxed);
        if counting {
            LARGEST.store(0, Ordering::Relaxed);
            counted(|| encoder.feed(&canvas)).expect("feed");
            counted(|| encoder.drain(&mut drained)).expect("drain");
            measured.allocations += ALLOCATIONS.load(Ordering::Relaxed) - before;
            measured.largest = measured.largest.max(LARGEST.load(Ordering::Relaxed));
        } else {
            encoder.feed(&canvas).expect("feed");
            encoder.drain(&mut drained).expect("drain");
        }
        for packet in drained.drain(..) {
            if counting {
                measured.packets += 1;
                measured.smallest_packet = measured.smallest_packet.min(packet.data.len());
            }
            if hold > 0 {
                if kept.len() == hold {
                    kept.pop_front();
                }
                kept.push_back(packet);
            }
        }
    }
    measured
}

#[test]
fn feed_and_drain_allocate_nothing_once_warm() {
    let Some((device, backend)) = nvenc() else {
        return;
    };
    let sources = sources();
    for (codec, b_frames) in [
        (VideoCodec::H264, 0),
        (VideoCodec::H264, 2),
        (VideoCodec::Hevc, 0),
        (VideoCodec::Hevc, 2),
    ] {
        for hold in [0, HELD] {
            let opened = block_on(
                backend
                    .open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), config(codec, b_frames)),
            );
            let mut encoder = match opened {
                Ok(encoder) => encoder,
                Err(EncoderError::UnsupportedConfig(reason)) => {
                    println!("SKIPPED {codec:?} with {b_frames} B-frames: {reason}");
                    continue;
                }
                Err(error) => panic!("{codec:?} with {b_frames} B-frames: {error}"),
            };
            let measured = run(&device, &mut encoder, &sources, hold);
            let mut tail = Vec::new();
            encoder.flush(&mut tail).expect("flush");
            #[allow(clippy::cast_precision_loss)]
            let per_frame = measured.allocations as f64 / MEASURED as f64;
            println!(
                "{codec:?}, {b_frames} B-frames, {hold} packets held: {} allocations in {MEASURED} \
                 frames ({per_frame:.3} per frame), largest {} bytes; {} packets, smallest {} \
                 bytes",
                measured.allocations,
                measured.largest,
                measured.packets,
                measured.smallest_packet
            );
            let label = format!("{codec:?}, {b_frames} B-frames, {hold} held: {measured:?}");
            assert!(measured.packets >= 290, "{label}");
            assert!(
                measured.allocations * 10 <= u64::try_from(MEASURED).unwrap(),
                "{label}"
            );
            if hold == 0 {
                assert!(
                    measured.largest < u64::try_from(measured.smallest_packet).unwrap(),
                    "a payload-sized allocation: {label}"
                );
            }
        }
    }
}
