//! Hot-path benchmark of the GPU recording path: the Direct3D 11
//! compositor, NVENC and the fragmented MP4 writer, alone and through
//! `Recording` (ADR-0017, ADR-0018, ADR-0050).
//!
//! The sources are synthetic: 8 BGRA textures with gradients and moving
//! 16×16 blocks of noise, so every frame differs from the one before. A
//! counting allocator reports heap allocations.
//!
//! - `a_direct_encode`: per-frame convert, `feed` and `drain` times at a
//!   paced 60 fps (p50/p95/p99), then back-to-back throughput, thread CPU
//!   time and allocations per frame, for H.264 and HEVC at 1080p, 1440p
//!   and 2160p (`LowLatency` CBR and `HighQuality` constant quality with
//!   two B-frames).
//! - `b_mux_throughput`: 1200 real NVENC packets written by `Fmp4Writer`
//!   to memory, to a file, to a file synced after every fragment, and
//!   through `run_mux_loop` into a recording file and journal synced at
//!   every checkpoint, on the durability thread (the mux thread's time per
//!   packet, and `write` calls of 1 ms or more, during a sync or not); also
//!   the NVENC readout's copy of those packets with and without its
//!   conversion to 4-byte lengths. CPU is counted in thread cycles.
//! - `c_e2e`: a synthetic 60 fps GPU capture through `Recording::start`
//!   (canvas, compositor, NVENC, muxer, recording file and journal synced
//!   at every checkpoint) for 10 s: capture to packet in the muxer,
//!   capture to fragment synced, encode latency, frame counters, process
//!   CPU and steady-state allocations of the whole process.
//! - `d_depth`: throughput when up to 1, 2, 3 or 5 frames are fed before
//!   draining.
//! - `e_e2e_short`: `c_e2e` for 1080p and 1440p only.
//! - `f_fragment_cadence`: `c_e2e` at 1080p H.264 and 2160p HEVC with
//!   fragments of 2 s, 1 s and 500 ms (ADR-0051).
//! - `g_sync_while_writing`: how long writes take while another handle
//!   of the same file syncs it, for a cloned handle and for one opened
//!   again by path (no GPU needed).
//! - `h_aq_cost`: back-to-back throughput with the mapping's adaptive
//!   quantization and with it off (ADR-0052), in alternation, for the
//!   1080p H.264 and 2160p cases, so that both see the same GPU load.
//!
//! Needs an NVIDIA GPU with NVENC (prints SKIPPED otherwise). Run
//! optimized, one test at a time; `OPENRECORD_BENCH_RUNS` repeats each
//! test (default 1). `OPENRECORD_BENCH_GRID_EXACT=1` stamps the synthetic
//! capture on an exact 60 fps grid instead of the media clock.
//!
//! ```text
//! cargo test --release -p openrecord-tests --test encode_hot_path_bench a_direct_encode -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Files are written to the Cargo target temporary directory and deleted
//! after each run.

#![cfg(windows)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, DataSync, MuxError, MuxSink, MuxSummary, MuxingPort,
    SyncWrite, TrackConfig, TrackIndex, VideoTrackConfig,
};
use openrecord_application::services::mux_loop::{
    run_mux_loop, Durability, MuxLoopExit, SyncPolicy,
};
use openrecord_application::services::recording::{
    Recording, RecordingOutput, RecordingPlan, DEFAULT_REPEAT_AFTER,
};
use openrecord_application::ApplicationError;
use openrecord_compositor::D3d11Compositor;
use openrecord_domain::ids::RecordingSessionId;
use openrecord_gpu::d3d11::{upload_image, AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, FrameStorage, GpuTextureHandle, MediaClock, PixelFormat,
    SystemMediaClock, Timestamp, VideoFrame,
};
use openrecord_muxing::{scan_fragmented_mp4, Fmp4Writer, Muxer};
use openrecord_nvenc::config::Aq;
use openrecord_nvenc::{bitstream, NvencBackend, NvencEncoder, NVENC_BACKEND_ID};
use openrecord_recovery::{
    create_durable_file, create_journal_file, create_recording_file, journal_path_for,
    JournalHeader, RecordingFile,
};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetProcessTimes, GetThreadTimes,
};
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;

// ---------------------------------------------------------------------------
// Counting allocator
// ---------------------------------------------------------------------------

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED_BYTES: AtomicU64 = AtomicU64::new(0);
static LARGEST: AtomicU64 = AtomicU64::new(0);
static PROCESS_WIDE: AtomicBool = AtomicBool::new(false);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it. Only the measuring
    // thread's allocations count, unless `PROCESS_WIDE` is set.
    static THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}

fn note(size: usize) {
    if PROCESS_WIDE.load(Ordering::Relaxed) || THIS_THREAD.try_with(Cell::get).unwrap_or(false) {
        let size = u64::try_from(size).unwrap_or(u64::MAX);
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED_BYTES.fetch_add(size, Ordering::Relaxed);
        LARGEST.fetch_max(size, Ordering::Relaxed);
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

/// Allocations counted so far: `(count, bytes)`.
fn heap() -> (u64, u64) {
    (
        ALLOCATIONS.load(Ordering::Relaxed),
        ALLOCATED_BYTES.load(Ordering::Relaxed),
    )
}

/// Run `f` with this thread's allocations counted.
fn counted<R>(f: impl FnOnce() -> R) -> R {
    THIS_THREAD.set(true);
    let result = f();
    THIS_THREAD.set(false);
    result
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// `value` as a float, for rates and averages. Counts and byte totals stay
/// far below 2^52, where the conversion is exact.
#[allow(clippy::cast_precision_loss)]
fn float(value: u64) -> f64 {
    value as f64
}

fn float_len(len: usize) -> f64 {
    float(u64::try_from(len).unwrap_or(u64::MAX))
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn runs() -> u64 {
    std::env::var("OPENRECORD_BENCH_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1)
}

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// CPU time (kernel and user) of the calling thread so far.
fn thread_cpu() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: the pseudo-handle of the current thread and four valid
    // out-parameters.
    unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &raw mut *creation,
            &raw mut *exit,
            &raw mut *kernel,
            &raw mut *user,
        )
    }
    .expect("GetThreadTimes");
    Duration::from_nanos((filetime(times[2]) + filetime(times[3])) * 100)
}

/// CPU cycles charged to the calling thread so far. Precise, unlike
/// `GetThreadTimes`, which advances by whole clock ticks (15.6 ms by
/// default).
fn thread_cycles() -> u64 {
    let mut cycles = 0;
    // SAFETY: the pseudo-handle of the current thread and a valid
    // out-parameter.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &raw mut cycles) }
        .expect("QueryThreadCycleTime");
    cycles
}

/// CPU time (kernel and user) of this process so far.
fn process_cpu() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: the pseudo-handle of the current process and four valid
    // out-parameters.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut *creation,
            &raw mut *exit,
            &raw mut *kernel,
            &raw mut *user,
        )
    }
    .expect("GetProcessTimes");
    Duration::from_nanos((filetime(times[2]) + filetime(times[3])) * 100)
}

/// The NVENC sessions and load of the GPU right now, as `nvidia-smi`
/// reports them for every process: another application's encoder
/// competes for the GPU's encoder engine.
fn print_gpu_load() {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=encoder.stats.sessionCount,encoder.stats.averageFps,utilization.gpu,utilization.encoder",
            "--format=csv,noheader",
        ])
        .output();
    match output {
        Ok(output) => println!(
            "nvidia-smi (every process): encoder sessions, their fps, GPU %, encoder %: {}",
            String::from_utf8_lossy(&output.stdout).trim()
        ),
        Err(error) => println!("nvidia-smi: not run ({error})"),
    }
}

#[derive(Debug, Clone, Copy)]
struct Stats {
    count: usize,
    mean: f64,
    p50: f64,
    p95: f64,
    p99: f64,
    max: f64,
}

/// Mean, nearest-rank percentiles and maximum of `samples`, in ms.
fn stats(samples: &[Duration]) -> Option<Stats> {
    let mut sorted: Vec<f64> = samples.iter().copied().map(ms).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len();
    // Nearest rank: the smallest value with at least `per_mille` of the
    // values at or below it.
    let at = |per_mille: usize| sorted[(count * per_mille).div_ceil(1000).clamp(1, count) - 1];
    Some(Stats {
        count,
        mean: sorted.iter().sum::<f64>() / float_len(count),
        p50: at(500),
        p95: at(950),
        p99: at(990),
        max: sorted[count - 1],
    })
}

fn show(samples: &[Duration]) -> String {
    stats(samples).map_or_else(
        || "no samples".into(),
        |s| {
            format!(
                "mean {:.3} p50 {:.3} p95 {:.3} p99 {:.3} max {:.3} ms (n={})",
                s.mean, s.p50, s.p95, s.p99, s.max, s.count
            )
        },
    )
}

/// A scratch file in the Cargo target temporary directory.
fn scratch(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_file(&path);
    path
}

fn hash(x: u32, y: u32) -> u32 {
    (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D)
}

fn low_byte(value: u32) -> u8 {
    value.to_le_bytes()[0]
}

/// `count` BGRA images with moving gradients and moving 16×16 blocks of
/// noise, as textures of `device`.
fn sources(device: &Arc<D3d11Device>, (width, height): (u32, u32)) -> Vec<GpuTextureHandle> {
    (0..SOURCES)
        .map(|index| {
            let mut data = Vec::with_capacity(width as usize * height as usize * 4);
            for y in 0..height {
                for x in 0..width {
                    let in_band = ((x + index * 40) / 64 + y / 64) % 3 == 0;
                    let (red, green, blue) = if in_band {
                        let [a, b, c, _] = hash(x / 16 + index * 3, y / 16 + index).to_le_bytes();
                        (a, b, c)
                    } else {
                        (
                            low_byte(x + index * 24),
                            low_byte(y + index * 12),
                            low_byte((x + y) / 4 + index * 8),
                        )
                    };
                    data.extend_from_slice(&[blue, green, red, 255]);
                }
            }
            let guard = device.lock_context();
            upload_image(&guard, width, height, PixelFormat::Bgra8, &data, width * 4)
                .expect("upload")
                .into_handle()
        })
        .collect()
}

fn gpu_frame(handle: &GpuTextureHandle, (width, height): (u32, u32), pts: Timestamp) -> VideoFrame {
    VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        handle: handle.clone(),
        color_space: ColorSpace::SRGB,
        pts,
    }
}

fn canvas((width, height): (u32, u32)) -> CanvasFormat {
    CanvasFormat {
        width,
        height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    }
}

#[derive(Debug, Clone, Copy)]
struct Case {
    label: &'static str,
    canvas: (u32, u32),
    source: (u32, u32),
    codec: VideoCodec,
    rate_control: RateControlMode,
    preset: QualityPreset,
    latency: LatencyMode,
    b_frames: u8,
}

fn config(case: &Case) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: case.codec,
        input_pixel_format: PixelFormat::Nv12,
        width: case.canvas.0,
        height: case.canvas.1,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control: case.rate_control,
        gop: GopConfig {
            keyframe_interval_frames: 120,
            max_b_frames: case.b_frames,
            scene_cut_detection: false,
        },
        preset: case.preset,
        latency: case.latency,
    }
}

/// The NVIDIA device and its NVENC backend, or `None` (and a SKIPPED line).
fn nvidia() -> Option<(Arc<D3d11Device>, NvencBackend)> {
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

fn open(backend: &NvencBackend, case: &Case) -> Box<dyn VideoEncoder + Send> {
    block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), config(case)))
        .unwrap_or_else(|error| panic!("{}: {error}", case.label))
}

fn cbr(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 1_000,
    }
}

const RATE: FrameRate = FrameRate::FPS_60;
const PERIOD: Duration = Duration::from_nanos(16_666_667);
const WARM_UP: i64 = 60;
const FRAMES: i64 = 600;
const SOURCES: u32 = 8;
const P1080: (u32, u32) = (1920, 1080);
const P1440: (u32, u32) = (2560, 1440);
const P2160: (u32, u32) = (3840, 2160);
const ULTRAWIDE: (u32, u32) = (3440, 1440);

fn low_latency(
    label: &'static str,
    canvas: (u32, u32),
    source: (u32, u32),
    codec: VideoCodec,
    kbps: u32,
) -> Case {
    Case {
        label,
        canvas,
        source,
        codec,
        rate_control: cbr(kbps),
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
        b_frames: 0,
    }
}

fn high_quality(label: &'static str, canvas: (u32, u32), source: (u32, u32)) -> Case {
    Case {
        label,
        canvas,
        source,
        codec: VideoCodec::Hevc,
        rate_control: RateControlMode::ConstantQuality { quality: 23 },
        preset: QualityPreset::HighQuality,
        latency: LatencyMode::HighQuality,
        b_frames: 2,
    }
}

/// The nine cases of `a_direct_encode`.
fn cases() -> [Case; 9] {
    use VideoCodec::{Hevc, H264};
    [
        low_latency("1080p60 H264 P4 LL CBR12M", P1080, ULTRAWIDE, H264, 12_000),
        low_latency("1080p60 HEVC P4 LL CBR12M", P1080, ULTRAWIDE, Hevc, 12_000),
        high_quality("1080p60 HEVC P6 HQ CQ23 B2", P1080, ULTRAWIDE),
        low_latency("1440p60 H264 P4 LL CBR24M", P1440, ULTRAWIDE, H264, 24_000),
        low_latency("1440p60 HEVC P4 LL CBR24M", P1440, ULTRAWIDE, Hevc, 24_000),
        high_quality("1440p60 HEVC P6 HQ CQ23 B2", P1440, ULTRAWIDE),
        low_latency("2160p60 H264 P4 LL CBR40M", P2160, P2160, H264, 40_000),
        low_latency("2160p60 HEVC P4 LL CBR40M", P2160, P2160, Hevc, 40_000),
        high_quality("2160p60 HEVC P6 HQ CQ23 B2", P2160, P2160),
    ]
}

/// Synthetic sources per size, made once per test.
#[derive(Default)]
struct SourceCache {
    entries: Vec<((u32, u32), Vec<GpuTextureHandle>)>,
}

impl SourceCache {
    fn get(&mut self, device: &Arc<D3d11Device>, size: (u32, u32)) -> Vec<GpuTextureHandle> {
        if let Some((_, handles)) = self.entries.iter().find(|(known, _)| *known == size) {
            return handles.clone();
        }
        let handles = sources(device, size);
        self.entries.push((size, handles.clone()));
        handles
    }
}

// ---------------------------------------------------------------------------
// a. Direct encode loop: per-frame latency, throughput, CPU, allocations
// ---------------------------------------------------------------------------

/// What one compose-encode step took.
#[derive(Debug, Clone, Copy, Default)]
struct Step {
    convert: Duration,
    feed: Duration,
    drain: Duration,
    convert_allocations: u64,
    encoder_allocations: u64,
    encoder_bytes: u64,
    packet_bytes: usize,
}

struct Direct<'a> {
    sources: &'a [GpuTextureHandle],
    case: &'a Case,
    compositor: D3d11Compositor,
    encoder: Box<dyn VideoEncoder + Send>,
    packets: Vec<EncodedPacket>,
    index: i64,
}

impl Direct<'_> {
    /// Compose frame `index`, feed it and drain what is ready. The
    /// packets of the previous step are dropped first.
    fn step(&mut self) -> Step {
        let source = &self.sources[usize::try_from(self.index).unwrap() % self.sources.len()];
        let frame = gpu_frame(source, self.case.source, RATE.pts(self.index));
        self.index += 1;
        self.packets.clear();
        let (start_count, _) = heap();
        let started = Instant::now();
        let canvas = counted(|| self.compositor.convert(&frame)).expect("convert");
        let converted = Instant::now();
        let (convert_count, convert_bytes) = heap();
        counted(|| self.encoder.feed(&canvas)).expect("feed");
        let fed = Instant::now();
        counted(|| self.encoder.drain(&mut self.packets)).expect("drain");
        let drained = Instant::now();
        let (end_count, end_bytes) = heap();
        Step {
            convert: converted - started,
            feed: fed - converted,
            drain: drained - fed,
            convert_allocations: convert_count - start_count,
            encoder_allocations: end_count - convert_count,
            encoder_bytes: end_bytes - convert_bytes,
            packet_bytes: self.packets.iter().map(|packet| packet.data.len()).sum(),
        }
    }
}

#[allow(clippy::too_many_lines)]
fn direct_case(
    device: &Arc<D3d11Device>,
    backend: &NvencBackend,
    case: &Case,
    sources: &[GpuTextureHandle],
) {
    let mut run = Direct {
        sources,
        case,
        compositor: D3d11Compositor::new(Arc::clone(device), canvas(case.canvas))
            .expect("compositor"),
        encoder: open(backend, case),
        packets: Vec::with_capacity(16),
        index: 0,
    };
    for _ in 0..WARM_UP {
        run.step();
    }

    // Paced at 60 fps (busy-waiting, so the thread CPU is not reported).
    let mut steps = Vec::with_capacity(usize::try_from(FRAMES).unwrap());
    LARGEST.store(0, Ordering::Relaxed);
    let started = Instant::now();
    let mut next = Instant::now();
    for _ in 0..FRAMES {
        while Instant::now() < next {
            std::hint::spin_loop();
        }
        next += PERIOD;
        steps.push(run.step());
    }
    let wall = started.elapsed();
    let largest = LARGEST.load(Ordering::Relaxed);
    let frames = float_len(steps.len());
    let pick = |f: fn(&Step) -> Duration| steps.iter().map(f).collect::<Vec<_>>();
    let sum = |f: fn(&Step) -> u64| steps.iter().map(f).sum::<u64>();
    let bytes: usize = steps.iter().map(|step| step.packet_bytes).sum();
    let work: Duration = steps
        .iter()
        .map(|step| step.convert + step.feed + step.drain)
        .sum();
    println!(
        "\n== {} (paced 60 fps, {FRAMES} frames, wall {:.2} s)",
        case.label,
        wall.as_secs_f64()
    );
    println!("  convert submit : {}", show(&pick(|s| s.convert)));
    println!("  feed           : {}", show(&pick(|s| s.feed)));
    println!("  drain (wait)   : {}", show(&pick(|s| s.drain)));
    println!("  feed+drain     : {}", show(&pick(|s| s.feed + s.drain)));
    println!(
        "  work wall {:.3} ms/frame; allocations per frame: convert {:.2}, feed+drain {:.2} \
         ({:.0} bytes/frame), largest single allocation {largest} bytes; packets {:.0} \
         bytes/frame ({:.0} kb/s)",
        ms(work) / frames,
        float(sum(|s| s.convert_allocations)) / frames,
        float(sum(|s| s.encoder_allocations)) / frames,
        float(sum(|s| s.encoder_bytes)) / frames,
        float_len(bytes) / frames,
        float_len(bytes) * 8.0 / (frames / 60.0) / 1000.0
    );

    // Sustained back to back.
    let mut steps = Vec::with_capacity(usize::try_from(FRAMES).unwrap());
    let cpu_before = thread_cpu();
    let started = Instant::now();
    for _ in 0..FRAMES {
        steps.push(run.step());
    }
    let wall = started.elapsed();
    let cpu = thread_cpu().saturating_sub(cpu_before);
    let frames = float_len(steps.len());
    println!(
        "  sustained back-to-back: {:.1} fps ({:.3} ms/frame wall), thread CPU {:.3} ms/frame \
         ({:.0} % of one core), allocations per frame: convert {:.2}, feed+drain {:.2}",
        frames / wall.as_secs_f64(),
        ms(wall) / frames,
        ms(cpu) / frames,
        cpu.as_secs_f64() / wall.as_secs_f64() * 100.0,
        float(steps.iter().map(|s| s.convert_allocations).sum()) / frames,
        float(steps.iter().map(|s| s.encoder_allocations).sum()) / frames,
    );
    run.packets.clear();
    run.encoder.flush(&mut run.packets).expect("flush");
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn a_direct_encode() {
    let Some((device, backend)) = nvidia() else {
        return;
    };
    let mut cache = SourceCache::default();
    for run in 1..=runs() {
        println!("\n#### a_direct_encode run {run}");
        print_gpu_load();
        for case in cases() {
            let sources = cache.get(&device, case.source);
            direct_case(&device, &backend, &case, &sources);
        }
    }
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn h_aq_cost() {
    const ROUNDS: usize = 6;
    const TIMED: u32 = 300;
    let Some((device, _backend)) = nvidia() else {
        return;
    };
    print_gpu_load();
    let mut cache = SourceCache::default();
    let chosen = cases()
        .into_iter()
        .filter(|case| case.canvas == P2160 || case.label.starts_with("1080p60 H264"));
    for case in chosen {
        let sources = cache.get(&device, case.source);
        let mut rates = [Vec::new(), Vec::new()];
        for round in 0..ROUNDS {
            let aq_on = round % 2 == 0;
            let encoder = NvencEncoder::open_adjusted(&device, config(&case), 0, |settings| {
                if !aq_on {
                    settings.aq = Aq {
                        spatial: false,
                        temporal: false,
                    };
                }
            })
            .unwrap_or_else(|error| panic!("{}: {error}", case.label));
            let mut run = Direct {
                sources: &sources,
                case: &case,
                compositor: D3d11Compositor::new(Arc::clone(&device), canvas(case.canvas))
                    .expect("compositor"),
                encoder: Box::new(encoder),
                packets: Vec::with_capacity(16),
                index: 0,
            };
            for _ in 0..WARM_UP {
                run.step();
            }
            let started = Instant::now();
            for _ in 0..TIMED {
                run.step();
            }
            rates[usize::from(!aq_on)].push(f64::from(TIMED) / started.elapsed().as_secs_f64());
            run.packets.clear();
            run.encoder.flush(&mut run.packets).expect("flush");
        }
        let show = |rates: &[f64]| {
            rates
                .iter()
                .map(|rate| format!("{rate:.1}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        println!(
            "{}: back-to-back fps with AQ [{}], without [{}]",
            case.label,
            show(&rates[0]),
            show(&rates[1])
        );
    }
    print_gpu_load();
}

// ---------------------------------------------------------------------------
// b. Muxer throughput
// ---------------------------------------------------------------------------

/// A `write` call at least this long is noted with its time span.
const SLOW_WRITE: Duration = Duration::from_millis(1);

#[derive(Debug, Default)]
struct SinkLog {
    writes: u64,
    syncs: Vec<Duration>,
    /// When each sync started and ended.
    sync_spans: Vec<(Instant, Instant)>,
    /// When each `write` call of [`SLOW_WRITE`] or more started and ended.
    slow_writes: Vec<(Instant, Instant)>,
}

impl SinkLog {
    fn synced(&mut self, started: Instant) {
        let ended = Instant::now();
        self.syncs.push(ended - started);
        self.sync_spans.push((started, ended));
    }

    /// The slow `write` calls: how many, the longest, and how many ran
    /// while a sync did.
    fn slow_writes(&self) -> String {
        let longest = self
            .slow_writes
            .iter()
            .map(|(started, ended)| *ended - *started)
            .max()
            .unwrap_or_default();
        let during_sync = self
            .slow_writes
            .iter()
            .filter(|(started, ended)| {
                self.sync_spans
                    .iter()
                    .any(|(from, to)| started < to && from < ended)
            })
            .count();
        format!(
            "write() calls of {} ms or more {} (longest {:.3} ms, {during_sync} during a sync)",
            SLOW_WRITE.as_millis(),
            self.slow_writes.len(),
            ms(longest),
        )
    }
}

/// A sink that counts and times `write` calls and times `sync_data`.
struct CountingSink<W> {
    inner: W,
    log: Arc<Mutex<SinkLog>>,
    sync: bool,
}

impl<W: Write> Write for CountingSink<W> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let started = Instant::now();
        let written = self.inner.write(buffer)?;
        let ended = Instant::now();
        let mut log = self.log.lock().unwrap();
        log.writes += 1;
        if ended - started >= SLOW_WRITE {
            log.slow_writes.push((started, ended));
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl SyncWrite for CountingSink<std::fs::File> {
    fn sync_data(&mut self) -> std::io::Result<()> {
        if self.sync {
            let started = Instant::now();
            self.inner.sync_data()?;
            self.log.lock().unwrap().synced(started);
        }
        Ok(())
    }
}

impl SyncWrite for CountingSink<Vec<u8>> {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for CountingSink<RecordingFile> {
    fn sync_data(&mut self) -> std::io::Result<()> {
        let started = Instant::now();
        SyncWrite::sync_data(&mut self.inner)?;
        self.log.lock().unwrap().synced(started);
        Ok(())
    }

    fn sync_handle(&self) -> std::io::Result<Option<Box<dyn DataSync>>> {
        Ok(self.inner.sync_handle()?.map(|inner| {
            Box::new(CountingSync {
                inner,
                log: Arc::clone(&self.log),
            }) as Box<dyn DataSync>
        }))
    }
}

/// The sync handle of a [`CountingSink`]: times each sync.
#[derive(Debug)]
struct CountingSync {
    inner: Box<dyn DataSync>,
    log: Arc<Mutex<SinkLog>>,
}

impl DataSync for CountingSync {
    fn sync_data(&mut self) -> std::io::Result<()> {
        let started = Instant::now();
        self.inner.sync_data()?;
        self.log.lock().unwrap().synced(started);
        Ok(())
    }
}

/// `frames` packets of `case` and the encoder's codec configuration.
fn encode_packets(
    device: &Arc<D3d11Device>,
    backend: &NvencBackend,
    case: &Case,
    frames: i64,
) -> (Vec<EncodedPacket>, Option<Bytes>) {
    let sources = sources(device, case.source);
    let mut compositor =
        D3d11Compositor::new(Arc::clone(device), canvas(case.canvas)).expect("compositor");
    let mut encoder = open(backend, case);
    let mut packets = Vec::new();
    for index in 0..frames {
        let source = &sources[usize::try_from(index).unwrap() % sources.len()];
        let frame = gpu_frame(source, case.source, RATE.pts(index));
        let canvas = compositor.convert(&frame).expect("convert");
        encoder.feed(&canvas).expect("feed");
        encoder.drain(&mut packets).expect("drain");
    }
    encoder.flush(&mut packets).expect("flush");
    (packets, encoder.codec_config())
}

fn track(case: &Case, codec_config: Option<Bytes>) -> VideoTrackConfig {
    VideoTrackConfig {
        codec: case.codec,
        width: case.canvas.0,
        height: case.canvas.1,
        frame_rate: RATE,
        timescale: 90_000,
        codec_config,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn mux_run<S: SyncWrite + 'static>(
    label: &str,
    sink: S,
    log: &Arc<Mutex<SinkLog>>,
    packets: &[EncodedPacket],
    track: VideoTrackConfig,
    sync_each_fragment: bool,
) -> MuxSummary {
    let mut writer = Fmp4Writer::new(sink, track, Duration::from_secs(2)).expect("writer");
    let mut times = Vec::with_capacity(packets.len());
    let (count_before, bytes_before) = heap();
    let cpu_before = thread_cpu();
    let cycles_before = thread_cycles();
    let started = Instant::now();
    let mut committed = 0;
    for packet in packets {
        let at = Instant::now();
        counted(|| writer.write_packet(0, packet)).expect("write");
        if sync_each_fragment {
            let now = writer.checkpoint().committed.bytes_written;
            if now > committed {
                writer.sync().expect("sync");
                committed = now;
            }
        }
        times.push(at.elapsed());
    }
    let summary = counted(|| writer.finish()).expect("finish");
    if sync_each_fragment {
        writer.sync().expect("sync");
    }
    let wall = started.elapsed();
    let cycles = thread_cycles().saturating_sub(cycles_before);
    let cpu = thread_cpu().saturating_sub(cpu_before);
    let (count_after, bytes_after) = heap();
    let log = log.lock().unwrap();
    let megabytes = float(summary.bytes_written) / 1e6;
    let count = float_len(packets.len());
    let syncs = if log.syncs.is_empty() {
        String::new()
    } else {
        format!("; syncs {} {}", log.syncs.len(), show(&log.syncs))
    };
    println!(
        "  {label}: {} packets, {megabytes:.2} MB, {} fragments in {:.3} ms = {:.0} MB/s; CPU \
         {:.3} ms, {:.1} kcycles/packet; write_packet {}; write() calls {} ({:.2}/packet); \
         allocations {:.2}/packet ({:.0} B/packet){syncs}; {}",
        packets.len(),
        summary.fragments,
        ms(wall),
        megabytes / wall.as_secs_f64(),
        ms(cpu),
        float(cycles) / count / 1e3,
        show(&times),
        log.writes,
        float(log.writes) / count,
        float(count_after - count_before) / count,
        float(bytes_after - bytes_before) / count,
        log.slow_writes(),
    );
    summary
}

/// The writer of a mux loop, noting when each `write_packet` starts: with
/// every packet queued up front, the gap between two starts is the mux
/// thread's whole time for a packet (writing, checkpoint, sync, journal).
struct LoopTimer {
    inner: Box<dyn ContainerWriter>,
    starts: Arc<Mutex<Vec<Instant>>>,
}

impl std::fmt::Debug for LoopTimer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoopTimer")
    }
}

impl ContainerWriter for LoopTimer {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.starts.lock().unwrap().push(Instant::now());
        self.inner.write_packet(track, packet)
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        self.starts.lock().unwrap().push(Instant::now());
        self.inner.finish()
    }

    fn checkpoint(&self) -> Checkpoint {
        self.inner.checkpoint()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        self.inner.sync()
    }

    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        self.inner.sync_handle()
    }
}

/// `packets` through `run_mux_loop` into a recording file with its
/// journal, synced at every checkpoint, as a recording does.
fn mux_loop_run(label: &str, path: &Path, packets: &[EncodedPacket], track: VideoTrackConfig) {
    let _ = std::fs::remove_file(journal_path_for(path));
    let log = Arc::new(Mutex::new(SinkLog::default()));
    let sink = CountingSink {
        inner: create_recording_file(path).expect("create"),
        log: Arc::clone(&log),
        sync: true,
    };
    let journal = create_journal_file(
        path,
        &JournalHeader {
            session: 1,
            media: "bench_mux_loop.mp4".into(),
            container: "fmp4".into(),
        },
    )
    .expect("journal");
    let writer = Fmp4Writer::new(sink, track, Duration::from_secs(2)).expect("writer");
    let starts = Arc::new(Mutex::new(Vec::with_capacity(packets.len() + 1)));
    let timer = LoopTimer {
        inner: Box::new(writer),
        starts: Arc::clone(&starts),
    };
    let (tx, rx) = crossbeam_channel::unbounded();
    for packet in packets {
        tx.send(packet.clone()).expect("queue");
    }
    drop(tx);
    let (_canceller, token) = cancellation_pair();
    let durability = Durability {
        policy: SyncPolicy::EveryCheckpoint,
        journal: Some(Box::new(journal)),
    };
    let cycles_before = thread_cycles();
    let started = Instant::now();
    let report = run_mux_loop(Box::new(timer), 0, &rx, durability, &token);
    let wall = started.elapsed();
    let cycles = thread_cycles().saturating_sub(cycles_before);
    let MuxLoopExit::Finished(summary) = report.exit else {
        panic!("{:?}", report.exit)
    };
    let starts = starts.lock().unwrap();
    let gaps: Vec<Duration> = starts.windows(2).map(|pair| pair[1] - pair[0]).collect();
    // The last start is the finish call: every packet written by then.
    let to_finish = starts
        .last()
        .map_or(wall, |at| at.saturating_duration_since(started));
    let log = log.lock().unwrap();
    let durability = report.durability;
    let megabytes = float(summary.bytes_written) / 1e6;
    println!(
        "  {label}: {} packets, {megabytes:.2} MB in {:.3} ms = {:.0} MB/s (finish called after \
         {:.3} ms = {:.0} MB/s); mux thread {:.1} kcycles/packet; mux thread per packet {}; syncs \
         {} {}; journal records {} (mean {:.3} ms, max {:.3} ms); checkpoints {} ({} \
         coalesced); durability thread {}; {}",
        report.packets_written,
        ms(wall),
        megabytes / wall.as_secs_f64(),
        ms(to_finish),
        megabytes / to_finish.as_secs_f64(),
        float(cycles) / float_len(packets.len()) / 1e3,
        show(&gaps),
        log.syncs.len(),
        show(&log.syncs),
        durability.journal_records,
        ms(durability.journal_total) / float(durability.journal_records.max(1)),
        ms(durability.journal_max),
        durability.checkpoints,
        durability.checkpoints_coalesced,
        durability.asynchronous,
        log.slow_writes(),
    );
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(journal_path_for(path));
}

/// What the NVENC readout's conversion costs on this thread: the packets
/// as NVENC writes them (Annex B, 4-byte start codes) copied into an arena
/// as they are, then converted to 4-byte lengths while copied (ADR-0051).
/// The best and the median of 5 passes, each over every packet.
fn readout_cost(packets: &[EncodedPacket]) {
    let annex_b: Vec<Vec<u8>> = packets
        .iter()
        .map(|packet| {
            let mut data = Vec::with_capacity(packet.data.len());
            for unit in bitstream::split_length_prefixed(&packet.data).expect("length-prefixed") {
                data.extend_from_slice(&[0, 0, 0, 1]);
                data.extend_from_slice(unit);
            }
            data
        })
        .collect();
    let room: usize = annex_b
        .iter()
        .map(|data| bitstream::length_prefixed_bound(data.len()))
        .sum();
    let mut arena = BytesMut::with_capacity(room);
    let count = float_len(packets.len());
    let mut pass = |convert: bool| -> f64 {
        arena.clear();
        let before = thread_cycles();
        for data in &annex_b {
            if convert {
                bitstream::annex_b_to_length_prefixed(data, &mut arena).expect("convert");
            } else {
                arena.extend_from_slice(data);
            }
        }
        float(thread_cycles().saturating_sub(before)) / count / 1e3
    };
    let mut figures = |convert: bool| {
        let mut passes: Vec<f64> = (0..5).map(|_| pass(convert)).collect();
        passes.sort_by(f64::total_cmp);
        (passes[0], passes[2])
    };
    let (copy_best, copy_median) = figures(false);
    let (convert_best, convert_median) = figures(true);
    println!(
        "  readout: copy as it is {copy_best:.1} kcycles/packet (median {copy_median:.1}), \
         copy converting to 4-byte lengths {convert_best:.1} (median {convert_median:.1})"
    );
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn b_mux_throughput() {
    let Some((device, backend)) = nvidia() else {
        return;
    };
    let mux_cases = [
        Case {
            rate_control: RateControlMode::ConstantQuality { quality: 18 },
            ..low_latency(
                "1080p60 H264 CQ18 (large packets)",
                P1080,
                ULTRAWIDE,
                VideoCodec::H264,
                0,
            )
        },
        low_latency(
            "2160p60 HEVC CBR40M",
            P2160,
            P2160,
            VideoCodec::Hevc,
            40_000,
        ),
    ];
    for case in mux_cases {
        let (packets, codec_config) = encode_packets(&device, &backend, &case, 1_200);
        let total: usize = packets.iter().map(|packet| packet.data.len()).sum();
        println!(
            "\n== mux {}: {} packets, {:.2} MB, {:.0} kb/s",
            case.label,
            packets.len(),
            float_len(total) / 1e6,
            float_len(total) * 8.0 / 20.0 / 1000.0
        );
        readout_cost(&packets);
        for run in 1..=runs().max(3) {
            let log = Arc::new(Mutex::new(SinkLog::default()));
            let sink = CountingSink {
                inner: Vec::with_capacity(total + (1 << 20)),
                log: Arc::clone(&log),
                sync: false,
            };
            let track_config = track(&case, codec_config.clone());
            mux_run(
                &format!("run {run} memory"),
                sink,
                &log,
                &packets,
                track_config,
                false,
            );

            let path = scratch(&format!("bench_mux_{run}.mp4"));
            let log = Arc::new(Mutex::new(SinkLog::default()));
            let sink = CountingSink {
                inner: std::fs::File::create(&path).expect("create"),
                log: Arc::clone(&log),
                sync: false,
            };
            let track_config = track(&case, codec_config.clone());
            mux_run(
                &format!("run {run} file, no sync"),
                sink,
                &log,
                &packets,
                track_config,
                false,
            );
            let bytes = std::fs::read(&path).expect("read");
            let scan = scan_fragmented_mp4(&bytes).expect("scan");
            assert_eq!(scan.samples, u64::try_from(packets.len()).unwrap());
            drop(bytes);
            let _ = std::fs::remove_file(&path);

            let log = Arc::new(Mutex::new(SinkLog::default()));
            let sink = CountingSink {
                inner: std::fs::File::create(&path).expect("create"),
                log: Arc::clone(&log),
                sync: true,
            };
            let track_config = track(&case, codec_config.clone());
            mux_run(
                &format!("run {run} file, sync per fragment"),
                sink,
                &log,
                &packets,
                track_config,
                true,
            );
            let _ = std::fs::remove_file(&path);

            let track_config = track(&case, codec_config.clone());
            mux_loop_run(
                &format!("run {run} mux loop, file and journal synced at every checkpoint"),
                &path,
                &packets,
                track_config,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// c. End to end: synthetic GPU capture at 60 fps through `Recording`
// ---------------------------------------------------------------------------

/// What the pipeline did, with instants. Every list is sized up front so
/// that logging does not allocate while the pipeline runs.
#[derive(Default)]
struct E2eLog {
    /// When each frame was offered to the capture queue (kept or dropped).
    captured: Vec<Instant>,
    /// `(pts in 60 fps ticks, write instant, samples committed after it)`.
    written: Vec<(i64, Instant, u64)>,
    /// When each sync of the file started and returned.
    syncs: Vec<(Instant, Instant)>,
    sync_costs: Vec<Duration>,
    writes: u64,
}

impl E2eLog {
    fn with_capacity(frames: usize) -> Self {
        Self {
            captured: Vec::with_capacity(frames),
            written: Vec::with_capacity(frames),
            syncs: Vec::with_capacity(frames),
            sync_costs: Vec::with_capacity(frames),
            writes: 0,
        }
    }
}

impl std::fmt::Debug for E2eLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("E2eLog")
    }
}

/// A 60 fps capture of the synthetic textures on its own thread.
struct SynthPort {
    clock: Arc<SystemMediaClock>,
    sources: Vec<GpuTextureHandle>,
    size: (u32, u32),
    log: Arc<Mutex<E2eLog>>,
    frames: usize,
}

#[derive(Debug)]
struct SynthSession {
    descriptor: VideoCaptureSourceDescriptor,
    frames_tx: Option<Sender<CapturedVideoFrame>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    delivered: Arc<AtomicU64>,
    dropped: Arc<AtomicU64>,
    clock: Arc<SystemMediaClock>,
    sources: Vec<GpuTextureHandle>,
    size: (u32, u32),
    log: Arc<Mutex<E2eLog>>,
    frames: usize,
}

const SYNTHETIC_ID: &str = "synthetic.gpu";

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(SYNTHETIC_ID),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "synthetic".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for SynthPort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![descriptor()])
    }

    async fn permission_state(
        &self,
        _kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(PermissionState::Granted)
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (_events_tx, events) = bounded::<CaptureEvent>(8);
        Ok(VideoCaptureOpenResult {
            session: Box::new(SynthSession {
                descriptor: source.clone(),
                frames_tx: Some(frames_tx),
                stop: Arc::new(AtomicBool::new(false)),
                thread: None,
                delivered: Arc::default(),
                dropped: Arc::default(),
                clock: Arc::clone(&self.clock),
                sources: self.sources.clone(),
                size: self.size,
                log: Arc::clone(&self.log),
                frames: self.frames,
            }),
            frames,
            events,
        })
    }
}

impl VideoCaptureSession for SynthSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let frames_tx = self.frames_tx.take().expect("started once");
        let stop = Arc::clone(&self.stop);
        let delivered = Arc::clone(&self.delivered);
        let dropped = Arc::clone(&self.dropped);
        let clock = Arc::clone(&self.clock);
        let sources = self.sources.clone();
        let (width, height) = self.size;
        let log = Arc::clone(&self.log);
        let frames = self.frames;
        self.thread = Some(std::thread::spawn(move || {
            let exact = std::env::var("OPENRECORD_BENCH_GRID_EXACT").is_ok_and(|v| v == "1");
            let base = clock.now().as_nanos().expect("clock");
            let source = CaptureSourceId::new(SYNTHETIC_ID);
            let mut lateness = Vec::with_capacity(frames);
            let mut next = Instant::now();
            let mut index = 0_i64;
            while !stop.load(Ordering::Relaxed) {
                let now = Instant::now();
                if now < next {
                    std::thread::sleep(next - now);
                }
                lateness.push(Instant::now().saturating_duration_since(next));
                next += PERIOD;
                let pts = if exact {
                    Timestamp::from_nanos(base + index * 16_666_667)
                } else {
                    clock.now()
                };
                let handle = &sources[usize::try_from(index).unwrap() % sources.len()];
                let frame = gpu_frame(handle, (width, height), pts);
                let at = Instant::now();
                // A capture backend clones its source identifier per
                // frame, as Windows.Graphics.Capture does.
                let offered = frames_tx.try_send(CapturedVideoFrame {
                    frame,
                    source: source.clone(),
                    capture_pts: pts,
                    dropped_since_last: 0,
                });
                if offered.is_ok() {
                    delivered.fetch_add(1, Ordering::Relaxed);
                } else {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
                log.lock().unwrap().captured.push(at);
                index += 1;
            }
            println!(
                "  producer wake-up lateness: {} (grid-exact pts: {exact})",
                show(&lateness)
            );
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.join().expect("producer thread");
        }
        self.frames_tx = None;
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.delivered.load(Ordering::Relaxed),
            frames_dropped: self.dropped.load(Ordering::Relaxed),
            signal_losses: 0,
        }
    }
}

/// The file sink: counts writes and times syncs, on the mux thread or
/// through its sync handle.
struct TimedSink {
    file: RecordingFile,
    log: Arc<Mutex<E2eLog>>,
}

impl Write for TimedSink {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let written = self.file.write(buffer)?;
        self.log.lock().unwrap().writes += 1;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// Note a sync that started at `started` and just returned.
fn log_sync(log: &Mutex<E2eLog>, started: Instant) {
    let mut log = log.lock().unwrap();
    let now = Instant::now();
    log.syncs.push((started, now));
    log.sync_costs.push(now - started);
}

impl SyncWrite for TimedSink {
    fn sync_data(&mut self) -> std::io::Result<()> {
        let started = Instant::now();
        SyncWrite::sync_data(&mut self.file)?;
        log_sync(&self.log, started);
        Ok(())
    }

    fn sync_handle(&self) -> std::io::Result<Option<Box<dyn DataSync>>> {
        Ok(self.file.sync_handle()?.map(|inner| {
            Box::new(TimedSync {
                inner,
                log: Arc::clone(&self.log),
            }) as Box<dyn DataSync>
        }))
    }
}

/// The sync handle of a [`TimedSink`].
#[derive(Debug)]
struct TimedSync {
    inner: Box<dyn DataSync>,
    log: Arc<Mutex<E2eLog>>,
}

impl DataSync for TimedSync {
    fn sync_data(&mut self) -> std::io::Result<()> {
        let started = Instant::now();
        self.inner.sync_data()?;
        log_sync(&self.log, started);
        Ok(())
    }
}

/// The muxer, noting when each packet was written.
struct TimingMuxer {
    inner: Muxer,
    log: Arc<Mutex<E2eLog>>,
}

struct TimingWriter {
    inner: Box<dyn ContainerWriter>,
    log: Arc<Mutex<E2eLog>>,
}

impl std::fmt::Debug for TimingWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TimingWriter")
    }
}

impl ContainerWriter for TimingWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.inner.write_packet(track, packet)?;
        let samples = self.inner.checkpoint().committed.samples;
        let ticks = packet.pts.rescale(RATE.num).expect("pts").ticks;
        self.log
            .lock()
            .unwrap()
            .written
            .push((ticks, Instant::now(), samples));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        self.inner.finish()
    }

    fn checkpoint(&self) -> Checkpoint {
        self.inner.checkpoint()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        self.inner.sync()
    }

    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        self.inner.sync_handle()
    }
}

impl MuxingPort for TimingMuxer {
    fn supported_containers(&self) -> Vec<Container> {
        self.inner.supported_containers()
    }

    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(TimingWriter {
            inner: self.inner.open(container, tracks, sink)?,
            log: Arc::clone(&self.log),
        }))
    }
}

/// Feed-to-packet latencies of the encoder, matched by `pts`, in lists
/// sized up front.
#[derive(Debug)]
struct FeedTimes {
    pending: VecDeque<(Timestamp, Instant)>,
    latencies: Vec<Duration>,
    unmatched: u64,
}

impl FeedTimes {
    fn with_capacity(frames: usize) -> Self {
        Self {
            pending: VecDeque::with_capacity(256),
            latencies: Vec::with_capacity(frames),
            unmatched: 0,
        }
    }

    fn packets_out(&mut self, packets: &[EncodedPacket], at: Instant) {
        for packet in packets {
            match self.pending.iter().position(|(pts, _)| *pts == packet.pts) {
                Some(position) => {
                    let (_, fed) = self.pending.remove(position).expect("listed");
                    self.latencies.push(at - fed);
                }
                None => self.unmatched += 1,
            }
        }
    }
}

/// An encoding port whose video encoders time every frame.
struct TimedPort {
    inner: NvencBackend,
    times: Arc<Mutex<FeedTimes>>,
}

#[async_trait]
impl EncodingPort for TimedPort {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        self.inner.describe_backends().await
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        Ok(Box::new(TimedEncoder {
            inner: self.inner.open_video_encoder(backend, config).await?,
            times: Arc::clone(&self.times),
        }))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        self.inner.open_audio_encoder(backend, config).await
    }
}

#[derive(Debug)]
struct TimedEncoder {
    inner: Box<dyn VideoEncoder + Send>,
    times: Arc<Mutex<FeedTimes>>,
}

impl VideoEncoder for TimedEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let fed = Instant::now();
        self.inner.feed(frame)?;
        self.times
            .lock()
            .unwrap()
            .pending
            .push_back((frame.pts(), fed));
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        let result = self.inner.drain(out);
        let at = Instant::now();
        self.times.lock().unwrap().packets_out(&out[before..], at);
        result
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        let result = self.inner.flush(out);
        let at = Instant::now();
        self.times.lock().unwrap().packets_out(&out[before..], at);
        result
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.inner.config()
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }

    fn input_storage(&self) -> FrameStorage {
        self.inner.input_storage()
    }
}

/// Instants at which each written sample was first seen committed.
fn commit_instants(written: &[(i64, Instant, u64)]) -> Vec<Option<Instant>> {
    let mut committed_at = vec![None; written.len() + 1];
    let mut committed = 0_usize;
    for (_, at, samples) in written {
        let samples = usize::try_from(*samples).unwrap();
        while committed < samples {
            if let Some(slot) = committed_at.get_mut(committed) {
                *slot = Some(*at);
            }
            committed += 1;
        }
    }
    committed_at
}

#[allow(clippy::too_many_lines)]
fn e2e(
    device: &Arc<D3d11Device>,
    sources: Vec<GpuTextureHandle>,
    case: &Case,
    seconds: u64,
    fragment: Duration,
) {
    let frames = usize::try_from(seconds * 60 + 600).unwrap();
    let clock = Arc::new(SystemMediaClock::new());
    let log = Arc::new(Mutex::new(E2eLog::with_capacity(frames)));
    let times = Arc::new(Mutex::new(FeedTimes::with_capacity(frames)));
    let port = SynthPort {
        clock: Arc::clone(&clock),
        sources,
        size: case.source,
        log: Arc::clone(&log),
        frames,
    };
    let encoding = TimedPort {
        inner: NvencBackend::new(Arc::clone(device)),
        times: Arc::clone(&times),
    };
    let converter = Box::new(
        D3d11Compositor::new(Arc::clone(device), canvas(case.canvas)).expect("compositor"),
    );
    let plan = RecordingPlan {
        id: RecordingSessionId::from_raw(1),
        title: "bench".into(),
        source: descriptor(),
        capture: VideoCaptureConfig {
            frame_rate: RATE,
            frame_queue_capacity: 8,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(NVENC_BACKEND_ID),
        encoder: config(case),
        repeat_after: Some(DEFAULT_REPEAT_AFTER),
        sync_policy: SyncPolicy::EveryCheckpoint,
        container: Container::FMp4,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(30),
    };
    let path = scratch("bench_e2e.mp4");
    let _ = std::fs::remove_file(journal_path_for(&path));
    let output = RecordingOutput {
        sink: Box::new(TimedSink {
            file: create_recording_file(&path).expect("create"),
            log: Arc::clone(&log),
        }),
        journal: Some(Box::new(
            create_journal_file(
                &path,
                &JournalHeader {
                    session: 1,
                    media: "bench_e2e.mp4".into(),
                    container: "fmp4".into(),
                },
            )
            .expect("journal"),
        )),
    };
    let muxer = TimingMuxer {
        inner: Muxer::new(fragment),
        log: Arc::clone(&log),
    };
    let cpu_before = process_cpu();
    let started = Instant::now();
    let recording = block_on(Recording::start(
        plan, clock, &port, &encoding, converter, &muxer, output,
    ))
    .expect("start");
    // Steady state: every thread's allocations from 1 s after the start
    // to just before the stop.
    std::thread::sleep(Duration::from_secs(1));
    let captured_before = log.lock().unwrap().captured.len();
    let (count_before, _) = heap();
    PROCESS_WIDE.store(true, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(seconds.saturating_sub(1)));
    PROCESS_WIDE.store(false, Ordering::Relaxed);
    let (count_after, _) = heap();
    let captured_after = log.lock().unwrap().captured.len();
    let report = recording.stop().expect("stop");
    let wall = started.elapsed();
    let cpu = process_cpu().saturating_sub(cpu_before);
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("{:?}", report.mux.exit)
    };
    let bytes = std::fs::read(&path).expect("read");
    let scan = scan_fragmented_mp4(&bytes).expect("scan");
    assert_eq!(scan.samples, summary.samples);
    drop(bytes);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(journal_path_for(&path));

    let log = log.lock().unwrap();
    // A packet's slot is its 60 fps tick from the first packet; slot k is
    // matched to the k-th frame offered by the producer, which holds while
    // the canvas presents one captured frame per slot (see its counters).
    let first = log.written.first().map_or(0, |written| written.0);
    let committed_at = commit_instants(&log.written);
    let mut to_muxer = Vec::with_capacity(log.written.len());
    let mut to_disk = Vec::with_capacity(log.written.len());
    for (index, (ticks, at, _)) in log.written.iter().enumerate() {
        let Ok(slot) = usize::try_from(ticks - first) else {
            continue;
        };
        let Some(captured) = log.captured.get(slot) else {
            continue;
        };
        to_muxer.push(at.saturating_duration_since(*captured));
        // Durable once a sync that started after its fragment was written
        // has returned.
        if let Some(Some(committed)) = committed_at.get(index) {
            if let Some((_, synced)) = log.syncs.iter().find(|(started, _)| started >= committed) {
                to_disk.push(synced.saturating_duration_since(*captured));
            }
        }
    }
    let pacing = report.canvas.pacing;
    println!(
        "\n== e2e {} for {seconds} s, fragments {fragment:?}: captured {} dropped {}; canvas \
         presented {} repeats {} superseded {} late {} (same slot {}) skipped {}; encoded {} busy \
         {} over budget {}",
        case.label,
        report.capture.frames_delivered,
        report.capture.frames_dropped,
        pacing.frames_presented,
        pacing.repeats,
        pacing.frames_superseded,
        pacing.frames_late,
        pacing.frames_late_same_slot,
        pacing.slots_skipped,
        report.encode.frames_encoded,
        report.encode.frames_skipped_busy,
        report.encode.frames_over_budget
    );
    let histogram = report.encode.feed_to_packet;
    let millis = |at: Option<Duration>| at.map_or(f64::NAN, |at| at.as_secs_f64() * 1e3);
    println!(
        "  encode loop feed->packet histogram: {} frames, mean {:.3} ms, p50 <= {:.3} ms, p95 <= \
         {:.3} ms, p99 <= {:.3} ms, max {:.3} ms",
        histogram.count(),
        millis(histogram.mean()),
        millis(histogram.quantile(500)),
        millis(histogram.quantile(950)),
        millis(histogram.quantile(990)),
        millis(histogram.max())
    );
    let times = times.lock().unwrap();
    println!(
        "  encoder feed->packet: {} ({} unmatched)",
        show(&times.latencies),
        times.unmatched
    );
    println!("  capture -> packet written by muxer: {}", show(&to_muxer));
    let one_per_slot = pacing.repeats == 0
        && pacing.frames_superseded == 0
        && pacing.frames_late == 0
        && pacing.slots_skipped == 0
        && report.capture.frames_dropped == 0;
    if !one_per_slot {
        println!(
            "  (approximate: the canvas did not present exactly one captured frame per slot, so \
             matching packets to captures by slot index is off where it did not)"
        );
    }
    if !to_disk.is_empty() {
        println!("  capture -> fragment synced to disk: {}", show(&to_disk));
    }
    println!("  fsync cost: {}", show(&log.sync_costs));
    let durability = report.mux.durability;
    println!(
        "  durability: checkpoints {} ({} coalesced), syncs {}, journal records {} (max {:.3} \
         ms), durability thread {}",
        durability.checkpoints,
        durability.checkpoints_coalesced,
        durability.syncs,
        durability.journal_records,
        ms(durability.journal_max),
        durability.asynchronous,
    );
    let window_frames = float_len(captured_after - captured_before).max(1.0);
    println!(
        "  file {} bytes, {} fragments; write() calls {} ({:.2} per encoded frame); process CPU \
         {:.1} % of one core; steady-state allocations {:.2} per captured frame (whole process, \
         {} over {} frames)",
        summary.bytes_written,
        summary.fragments,
        log.writes,
        float(log.writes) / float(report.encode.frames_encoded.max(1)),
        cpu.as_secs_f64() / wall.as_secs_f64() * 100.0,
        float(count_after - count_before) / window_frames,
        count_after - count_before,
        captured_after - captured_before
    );
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn c_e2e() {
    let Some((device, _backend)) = nvidia() else {
        return;
    };
    let all = cases();
    let mut cache = SourceCache::default();
    for run in 1..=runs() {
        println!("\n#### c_e2e run {run}");
        print_gpu_load();
        for (case, fragment) in [
            (&all[0], Duration::from_secs(2)),
            (&all[0], Duration::from_millis(500)),
            (&all[3], Duration::from_secs(2)),
            (&all[7], Duration::from_secs(2)),
            (&all[8], Duration::from_secs(2)),
        ] {
            let sources = cache.get(&device, case.source);
            e2e(&device, sources, case, 10, fragment);
        }
    }
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn e_e2e_short() {
    let Some((device, _backend)) = nvidia() else {
        return;
    };
    let all = cases();
    let mut cache = SourceCache::default();
    for run in 1..=runs() {
        println!("\n#### e_e2e_short run {run}");
        print_gpu_load();
        for case in [&all[0], &all[3]] {
            let sources = cache.get(&device, case.source);
            e2e(&device, sources, case, 10, Duration::from_secs(2));
        }
    }
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn f_fragment_cadence() {
    let Some((device, _backend)) = nvidia() else {
        return;
    };
    let all = cases();
    let mut cache = SourceCache::default();
    for run in 1..=runs() {
        println!("\n#### f_fragment_cadence run {run}");
        print_gpu_load();
        for case in [&all[0], &all[7]] {
            let sources = cache.get(&device, case.source);
            for fragment in [
                Duration::from_secs(2),
                Duration::from_secs(1),
                Duration::from_millis(500),
            ] {
                e2e(&device, sources.clone(), case, 10, fragment);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// g. Writes while another handle of the file syncs
// ---------------------------------------------------------------------------

/// Write 128 KiB about every millisecond for 3 s through one handle while
/// `second` syncs the file every 100 ms on another thread, and compare the
/// writes that started during a sync with the others: a write that waits
/// for the sync takes about as long as the sync.
fn writes_during_syncs(label: &str, path: &Path, mut file: std::fs::File, second: std::fs::File) {
    let stop = Arc::new(AtomicBool::new(false));
    let syncer = std::thread::spawn({
        let stop = Arc::clone(&stop);
        move || {
            let mut syncs = Vec::with_capacity(64);
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(100));
                let started = Instant::now();
                second.sync_data().expect("sync");
                syncs.push((started, started.elapsed()));
            }
            syncs
        }
    });
    let chunk = vec![0x5A_u8; 128 * 1024];
    let mut writes = Vec::with_capacity(4096);
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(3) {
        let at = Instant::now();
        file.write_all(&chunk).expect("write");
        writes.push((at, at.elapsed()));
        std::thread::sleep(Duration::from_millis(1));
    }
    stop.store(true, Ordering::Relaxed);
    let syncs = syncer.join().expect("syncer");
    let during_sync = |at: Instant| {
        syncs
            .iter()
            .any(|(start, took)| at >= *start && at < *start + *took)
    };
    let (during, outside): (Vec<_>, Vec<_>) = writes.iter().partition(|(at, _)| during_sync(*at));
    let during: Vec<Duration> = during.iter().map(|(_, took)| *took).collect();
    let outside: Vec<Duration> = outside.iter().map(|(_, took)| *took).collect();
    let costs: Vec<Duration> = syncs.iter().map(|(_, took)| *took).collect();
    println!(
        "  {label}: {} MB written; syncs {}; writes started during a sync {}; other writes {}",
        float_len(writes.len() * chunk.len()) / 1e6,
        show(&costs),
        show(&during),
        show(&outside)
    );
    drop(file);
    let _ = std::fs::remove_file(path);
}

#[test]
#[ignore = "benchmark: writes about 400 MB to the target folder; run in release by name"]
fn g_sync_while_writing() {
    for run in 1..=runs() {
        println!("\n#### g_sync_while_writing run {run}");
        let path = scratch("bench_sync_clone.bin");
        let file = create_durable_file(&path).expect("create");
        let clone = file.try_clone().expect("clone");
        writes_during_syncs("sync through a cloned handle", &path, file, clone);

        let path = scratch("bench_sync_reopened.bin");
        let file = create_durable_file(&path).expect("create");
        let reopened = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .expect("reopen");
        writes_during_syncs("sync through a handle opened again", &path, file, reopened);
    }
}

// ---------------------------------------------------------------------------
// d. Frames in flight: feed up to `depth` frames before draining
// ---------------------------------------------------------------------------

/// Feed `frames` frames, draining after every `depth` accepted ones and
/// whenever the encoder is busy; returns how often it was busy.
fn feed_ahead(run: &mut Direct<'_>, frames: i64, depth: usize) -> u64 {
    let mut busy = 0;
    let mut in_flight = 0;
    for _ in 0..frames {
        let source = &run.sources[usize::try_from(run.index).unwrap() % run.sources.len()];
        let frame = gpu_frame(source, run.case.source, RATE.pts(run.index));
        run.index += 1;
        let canvas = run.compositor.convert(&frame).expect("convert");
        if let Err(EncoderError::EncoderBusy) = run.encoder.feed(&canvas) {
            busy += 1;
            run.packets.clear();
            run.encoder.drain(&mut run.packets).expect("drain");
            in_flight = 0;
            run.encoder.feed(&canvas).expect("feed after drain");
        }
        in_flight += 1;
        if in_flight >= depth {
            run.packets.clear();
            run.encoder.drain(&mut run.packets).expect("drain");
            in_flight = 0;
        }
    }
    run.packets.clear();
    run.encoder.drain(&mut run.packets).expect("drain");
    busy
}

#[test]
#[ignore = "benchmark: needs an NVIDIA GPU; run in release by name, see the module docs"]
fn d_depth() {
    let Some((device, backend)) = nvidia() else {
        return;
    };
    let all = cases();
    let mut cache = SourceCache::default();
    for run_index in 1..=runs() {
        println!("\n#### d_depth run {run_index}");
        print_gpu_load();
        for case in [all[0], all[2], all[5], all[7], all[8]] {
            let sources = cache.get(&device, case.source);
            for depth in [1_usize, 2, 3, 5] {
                let mut run = Direct {
                    sources: &sources,
                    case: &case,
                    compositor: D3d11Compositor::new(Arc::clone(&device), canvas(case.canvas))
                        .expect("compositor"),
                    encoder: open(&backend, &case),
                    packets: Vec::with_capacity(16),
                    index: 0,
                };
                feed_ahead(&mut run, WARM_UP, depth);
                let started = Instant::now();
                let busy = feed_ahead(&mut run, FRAMES, depth);
                let wall = started.elapsed();
                let frames = float(u64::try_from(FRAMES).unwrap());
                println!(
                    "  {} depth {depth}: sustained {:.1} fps ({:.3} ms/frame), busy {busy}",
                    case.label,
                    frames / wall.as_secs_f64(),
                    ms(wall) / frames,
                );
                run.packets.clear();
                run.encoder.flush(&mut run.packets).expect("flush");
            }
        }
    }
}
