//! Live 60 fps recordings through the whole pipeline, for
//! `docs/benchmarks.md` (ADR-0017, ADR-0018): of the primary display, or
//! of a synthetic full-motion source (`common/motion_source.rs`) whose
//! every frame differs, the same load on every machine and every run.
//!
//! - GPU path: Windows.Graphics.Capture textures, the Direct3D 11
//!   compositor (NV12 on the GPU), NVENC H.264 or HEVC, fragmented MP4.
//!   No frame is copied to the CPU.
//! - CPU path, for comparison: capture copied to the CPU, the CPU
//!   converter (I420), rav1e AV1, fragmented MP4.
//!
//! Each run records for 15 s (`OPENRECORD_BENCH_SECONDS`), as many times
//! as `OPENRECORD_BENCH_RUNS` (1), a canvas of `OPENRECORD_BENCH_SIZE`
//! (`1920x1080`; `2560x1440` and `3840x2160` for scenarios S-05 and S-06)
//! at `OPENRECORD_BENCH_KBPS` (12000) under CBR, or VBR with
//! `OPENRECORD_BENCH_RC=vbr` (the peak twice the average). It reports
//! frames captured, presented,
//! repeated and dropped, encode latency (from `feed` to the packet, see
//! `common/timed_encoder.rs`), the CPU time of this test process, the
//! system-wide CPU load and, from `nvidia-smi dmon`, the system-wide GPU
//! and encoder load. It also reports the file size and achieved bitrate,
//! and has Media Foundation decode the file. One line gives the columns
//! of the usual OBS encoder comparisons: frames encoded, duplicated (the
//! canvas repeated a frame because none came) and skipped (canvas slots
//! with no frame encoded, and frames skipped while the encoder was busy),
//! each also as a share of the frames encoded. On a screen capture a
//! duplicate is expected whenever the screen did not change; with the
//! full-motion source a duplicate is a fault only when the source kept
//! up (60.0 frames captured a second).
//!
//! Needs an interactive Windows desktop session (and an NVIDIA GPU for the
//! GPU runs). Run optimized, one test at a time, as the runs would
//! otherwise compete:
//!
//! ```text
//! cargo test --release -p openrecord-tests --test gpu_recording_live -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The files are written to the Cargo target temporary directory, which
//! Git ignores, and deleted after each run: they hold the screen.

#![cfg(windows)]

// Only `decode` and the picture count are used here.
#[allow(dead_code)]
#[path = "common/media_foundation.rs"]
mod media_foundation;
#[path = "common/motion_source.rs"]
mod motion_source;
#[path = "common/timed_encoder.rs"]
mod timed_encoder;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use motion_source::MotionSource;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, FrameConverter};
use openrecord_application::ports::encoding::{
    BackendId, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::Container;
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::recording::{
    Recording, RecordingOutput, RecordingPlan, DEFAULT_REPEAT_AFTER,
};
use openrecord_capture::windows::WindowsCapturePort;
use openrecord_compositor::{CpuConverter, D3d11Compositor};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::RecordingState;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device, NVIDIA_VENDOR_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};
use openrecord_nvenc::{NvencBackend, NVENC_BACKEND_ID};
use openrecord_recovery::{
    create_durable_file, create_journal_file, journal_path_for, JournalHeader,
};
use timed_encoder::TimedEncodingPort;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};

const RATE: FrameRate = FrameRate::FPS_60;

/// What a run records, from the environment (see the module docs).
#[derive(Debug, Clone, Copy)]
struct Settings {
    size: (u32, u32),
    bitrate_kbps: u32,
    variable: bool,
}

impl Settings {
    fn from_env() -> Self {
        let size: (u32, u32) = std::env::var("OPENRECORD_BENCH_SIZE")
            .ok()
            .and_then(|text| {
                let (width, height) = text.split_once('x')?;
                Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
            })
            .unwrap_or((1920, 1080));
        assert!(
            size.0 >= 2 && size.1 >= 2 && size.0.is_multiple_of(2) && size.1.is_multiple_of(2),
            "OPENRECORD_BENCH_SIZE must be WIDTHxHEIGHT, both even: {size:?}"
        );
        Self {
            size,
            bitrate_kbps: u32::try_from(env_number("OPENRECORD_BENCH_KBPS", 12_000))
                .expect("OPENRECORD_BENCH_KBPS fits 32 bits"),
            variable: std::env::var("OPENRECORD_BENCH_RC")
                .is_ok_and(|value| value.eq_ignore_ascii_case("vbr")),
        }
    }

    fn rate_control(self) -> &'static str {
        if self.variable {
            "VBR"
        } else {
            "CBR"
        }
    }
}

/// What is recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The primary display, through Windows.Graphics.Capture.
    Screen,
    /// Noise that changes every frame, from system memory.
    Motion,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Motion => "motion",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoPath {
    NvencH264,
    NvencHevc,
    Rav1e,
}

impl VideoPath {
    fn name(self) -> &'static str {
        match self {
            Self::NvencH264 => "gpu-nvenc-h264",
            Self::NvencHevc => "gpu-nvenc-hevc",
            Self::Rav1e => "cpu-rav1e-av1",
        }
    }

    fn gpu(self) -> bool {
        self != Self::Rav1e
    }
}

fn env_number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// `value` as a float, for rates and percentages. Counts, byte totals and
/// 100 ns CPU times stay far below 2^52, where the conversion is exact.
#[allow(clippy::cast_precision_loss)]
fn float(value: u64) -> f64 {
    value as f64
}

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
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

/// `(busy, total)` CPU time of every processor so far, in 100 ns units.
fn system_cpu() -> (u64, u64) {
    let (mut idle, mut kernel, mut user) = Default::default();
    // SAFETY: three valid out-parameters.
    unsafe {
        GetSystemTimes(
            Some(&raw mut idle),
            Some(&raw mut kernel),
            Some(&raw mut user),
        )
    }
    .expect("GetSystemTimes");
    // Kernel time includes idle time.
    let total = filetime(kernel) + filetime(user);
    (total - filetime(idle), total)
}

/// `nvidia-smi dmon` sampling GPU utilization once a second, system-wide.
struct GpuSampler {
    child: Child,
    samples: Arc<Mutex<Vec<(u32, u32)>>>,
    reader: std::thread::JoinHandle<()>,
}

impl GpuSampler {
    fn start() -> Option<Self> {
        let mut child = Command::new("nvidia-smi")
            .args(["dmon", "-s", "u", "-d", "1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| println!("no nvidia-smi: {error}"))
            .ok()?;
        let stdout = child.stdout.take()?;
        let samples = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&samples);
        let reader = std::thread::spawn(move || {
            // Columns: gpu sm mem enc dec ...
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.trim_start().starts_with('#') {
                    continue;
                }
                let fields: Vec<u32> = line
                    .split_whitespace()
                    .filter_map(|field| field.parse().ok())
                    .collect();
                if fields.len() >= 4 {
                    sink.lock().unwrap().push((fields[1], fields[3]));
                }
            }
        });
        Some(Self {
            child,
            samples,
            reader,
        })
    }

    /// Mean and peak `(sm, enc)` utilization, in percent.
    fn stop(mut self) -> Option<((f64, u32), (f64, u32))> {
        // This process started nvidia-smi; stopping it ends the reader.
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = self.reader.join();
        let samples = self.samples.lock().unwrap();
        if samples.is_empty() {
            return None;
        }
        let count = f64::from(u32::try_from(samples.len()).unwrap());
        let stat = |pick: fn(&(u32, u32)) -> u32| {
            let values: Vec<u32> = samples.iter().map(pick).collect();
            (
                f64::from(values.iter().sum::<u32>()) / count,
                values.into_iter().max().unwrap_or(0),
            )
        };
        Some((stat(|sample| sample.0), stat(|sample| sample.1)))
    }
}

fn encoder_config(path: VideoPath, settings: Settings) -> (BackendId, VideoEncoderConfig) {
    let bitrate_kbps = settings.bitrate_kbps;
    let gop = GopConfig {
        keyframe_interval_frames: 120,
        max_b_frames: 0,
        scene_cut_detection: false,
    };
    let (backend, codec, input, rate_control, preset) = match path {
        VideoPath::NvencH264 | VideoPath::NvencHevc => (
            NVENC_BACKEND_ID,
            if path == VideoPath::NvencH264 {
                VideoCodec::H264
            } else {
                VideoCodec::Hevc
            },
            PixelFormat::Nv12,
            if settings.variable {
                RateControlMode::VariableBitrate {
                    average_kbps: bitrate_kbps,
                    max_kbps: bitrate_kbps * 2,
                }
            } else {
                RateControlMode::ConstantBitrate {
                    bitrate_kbps,
                    buffer_ms: 1_000,
                }
            },
            QualityPreset::Balanced,
        ),
        // rav1e has no CBR; VBR at the same average is the closest.
        VideoPath::Rav1e => (
            RAV1E_BACKEND_ID,
            VideoCodec::Av1,
            PixelFormat::I420,
            RateControlMode::VariableBitrate {
                average_kbps: bitrate_kbps,
                max_kbps: bitrate_kbps * 2,
            },
            QualityPreset::UltraFast,
        ),
    };
    (
        BackendId::new(backend),
        VideoEncoderConfig {
            codec,
            input_pixel_format: input,
            width: settings.size.0,
            height: settings.size.1,
            frame_rate: RATE,
            color_space: ColorSpace::BT709_SDR,
            rate_control,
            gop,
            preset,
            latency: LatencyMode::LowLatency,
        },
    )
}

fn canvas(path: VideoPath, settings: Settings) -> CanvasFormat {
    CanvasFormat {
        width: settings.size.0,
        height: settings.size.1,
        pixel_format: if path.gpu() {
            PixelFormat::Nv12
        } else {
            PixelFormat::I420
        },
        color_space: ColorSpace::BT709_SDR,
    }
}

// One measurement, read top to bottom: set up, record, check, report.
#[allow(clippy::too_many_lines)]
fn run(path: VideoPath, from: Source, settings: Settings, index: u64, seconds: u64) {
    let clock = Arc::new(SystemMediaClock::new());
    let device = path.gpu().then(|| {
        D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)).expect("an NVIDIA GPU")
    });
    let capture: Box<dyn VideoCapturePort> = match (from, &device) {
        (Source::Motion, _) => Box::new(MotionSource::new(clock.clone(), settings.size, RATE)),
        (Source::Screen, Some(device)) => Box::new(WindowsCapturePort::with_gpu(
            clock.clone(),
            Arc::clone(device),
        )),
        (Source::Screen, None) => Box::new(WindowsCapturePort::new(clock.clone())),
    };
    let label = format!("{}-{}", path.name(), from.name());
    let encoding = TimedEncodingPort::new(match &device {
        Some(device) => Box::new(NvencBackend::new(Arc::clone(device))) as Box<dyn EncodingPort>,
        None => Box::new(Rav1eBackend),
    });
    let converter: Box<dyn FrameConverter> = match &device {
        Some(device) => {
            Box::new(D3d11Compositor::new(Arc::clone(device), canvas(path, settings)).unwrap())
        }
        None => Box::new(CpuConverter::new(canvas(path, settings)).unwrap()),
    };
    let source = block_on(capture.enumerate())
        .expect("enumerate displays")
        .first()
        .expect("a display")
        .clone();
    let (encoder_backend, encoder) = encoder_config(path, settings);
    let plan = RecordingPlan {
        id: RecordingSessionId::from_raw(index + 1),
        title: label.clone(),
        source: source.clone(),
        capture: VideoCaptureConfig {
            frame_rate: RATE,
            frame_queue_capacity: 8,
            ..VideoCaptureConfig::default()
        },
        encoder_backend,
        encoder,
        repeat_after: Some(DEFAULT_REPEAT_AFTER),
        sync_policy: SyncPolicy::EveryCheckpoint,
        container: Container::FMp4,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(60),
    };

    let file_name = format!("{label}_{index}.mp4");
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&file_name);
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(journal_path_for(&file));
    let output = RecordingOutput {
        sink: Box::new(create_durable_file(&file).expect("create output")),
        journal: Some(Box::new(
            create_journal_file(
                &file,
                &JournalHeader {
                    session: index + 1,
                    media: file_name.clone(),
                    container: "fmp4".into(),
                },
            )
            .expect("create journal"),
        )),
    };

    let gpu = GpuSampler::start();
    let (busy_before, total_before) = system_cpu();
    let cpu_before = process_cpu();
    let started = Instant::now();
    let recording = block_on(Recording::start(
        plan,
        clock,
        capture.as_ref(),
        &encoding,
        converter,
        &Muxer::default(),
        output,
    ))
    .expect("recording starts");
    std::thread::sleep(Duration::from_secs(seconds));
    let stopping = Instant::now();
    let report = recording.stop().expect("recording stops");
    let drain = stopping.elapsed();
    let wall = started.elapsed();
    let cpu = process_cpu().saturating_sub(cpu_before);
    let (busy_after, total_after) = system_cpu();
    let gpu = gpu.and_then(GpuSampler::stop);

    assert_eq!(report.state, RecordingState::Stopped, "{report:#?}");
    let MuxLoopExit::Finished(summary) = report.mux.exit else {
        panic!("mux loop did not finish: {:?}", report.mux.exit);
    };
    let bytes = std::fs::read(&file).expect("read output");
    let scan = scan_fragmented_mp4(&bytes).expect("a fragmented MP4");
    assert_eq!(scan.readable_len, bytes.len() as u64);
    assert_eq!(scan.samples, summary.samples);

    let decoded = media_foundation::decode(&file);
    let decode = match &decoded {
        Ok(decoded) => {
            assert_eq!((decoded.width, decoded.height), settings.size);
            assert_eq!(decoded.pictures.len() as u64, summary.samples);
            format!(
                "Media Foundation decoded all {} pictures",
                decoded.pictures.len()
            )
        }
        Err(error) if path == VideoPath::Rav1e => format!("not decoded ({error})"),
        Err(error) => panic!("Media Foundation could not decode {file_name}: {error}"),
    };
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_file(journal_path_for(&file));

    let recorded = report.recorded.as_secs_f64();
    let per_second = |count: u64| float(count) / recorded;
    let pacing = report.canvas.pacing;
    let latency = encoding.summary();
    let cores = float(
        std::thread::available_parallelism()
            .map_or(1, |cores| u64::try_from(usize::from(cores)).unwrap_or(1)),
    );
    let process_percent = cpu.as_secs_f64() / wall.as_secs_f64() * 100.0;
    let system_percent =
        float(busy_after - busy_before) / float((total_after - total_before).max(1)) * 100.0;
    let file_seconds = summary.duration.as_secs_f64();
    let kbps = float(summary.bytes_written) * 8.0 / file_seconds / 1000.0;
    let frames_encoded = report.encode.frames_encoded;
    let duplicated = pacing.repeats;
    let skipped = pacing.slots_skipped + report.encode.frames_skipped_busy;
    let share = |count: u64| float(count) / float(frames_encoded.max(1)) * 100.0;
    println!(
        "\n== {label} run {} ==\nsource {} {:?}; canvas {}x{} at {} fps, {} {} kb/s; {} s \
         recorded ({:.2} s in the file), stop drained in {drain:?}",
        index + 1,
        source.id.as_str(),
        source.native_resolution,
        settings.size.0,
        settings.size.1,
        RATE.num,
        settings.rate_control(),
        settings.bitrate_kbps,
        seconds,
        file_seconds,
    );
    println!(
        "capture: {} frames ({:.1} fps), {} dropped at the source",
        report.capture.frames_delivered,
        per_second(report.capture.frames_delivered),
        report.capture.frames_dropped
    );
    println!(
        "canvas: {} presented, {} repeated, {} superseded, {} late, {} slots skipped",
        pacing.frames_presented,
        pacing.repeats,
        pacing.frames_superseded,
        pacing.frames_late,
        pacing.slots_skipped
    );
    println!(
        "encode: {} frames ({:.1} fps), {} skipped while the encoder was busy; latency {}",
        report.encode.frames_encoded,
        per_second(report.encode.frames_encoded),
        report.encode.frames_skipped_busy,
        latency.map_or_else(
            || "not measured".into(),
            |summary| format!(
                "mean {:.2} ms, p95 {:.2} ms, max {:.2} ms over {} packets",
                summary.mean_ms, summary.p95_ms, summary.max_ms, summary.matched
            )
        )
    );
    println!(
        "this process: {:.2} s of CPU in {:.2} s = {process_percent:.0} % of one core \
         ({:.1} % of {cores} logical processors); whole system: {system_percent:.1} % busy",
        cpu.as_secs_f64(),
        wall.as_secs_f64(),
        process_percent / cores,
    );
    match gpu {
        Some(((sm_mean, sm_max), (enc_mean, enc_max))) => println!(
            "nvidia-smi (whole GPU, every process): 3D/compute {sm_mean:.0} % mean, {sm_max} % \
             peak; encoder {enc_mean:.0} % mean, {enc_max} % peak"
        ),
        None => println!("nvidia-smi: no samples"),
    }
    println!(
        "file: {} bytes, {} fragments, {} samples; {kbps:.0} kb/s against {} configured; \
         {decode}",
        summary.bytes_written, summary.fragments, summary.samples, settings.bitrate_kbps
    );
    println!(
        "OBS columns: {frames_encoded} encoded, {duplicated} duplicated ({:.2} %), {skipped} skipped \
         ({:.2} %), {:.1} MB",
        share(duplicated),
        share(skipped),
        float(summary.bytes_written) / 1_000_000.0,
    );
    println!(
        "BENCH {label} run={} size={}x{} rc={} kbps_target={} fps_captured={:.1} \
         fps_encoded={:.1} encoded={frames_encoded} dropped={} repeats={duplicated} slots_skipped={} superseded={} \
         late={} busy={} latency_mean_ms={:.2} latency_p95_ms={:.2} \
         process_cpu_pct={process_percent:.0} system_cpu_pct={system_percent:.1} gpu_sm_mean={} \
         gpu_enc_mean={} kbps={kbps:.0} bytes={}",
        index + 1,
        settings.size.0,
        settings.size.1,
        settings.rate_control(),
        settings.bitrate_kbps,
        per_second(report.capture.frames_delivered),
        per_second(report.encode.frames_encoded),
        report.capture.frames_dropped,
        pacing.slots_skipped,
        pacing.frames_superseded,
        pacing.frames_late,
        report.encode.frames_skipped_busy,
        latency.map_or(f64::NAN, |summary| summary.mean_ms),
        latency.map_or(f64::NAN, |summary| summary.p95_ms),
        gpu.map_or("-".into(), |gpu| format!("{:.0}", gpu.0 .0)),
        gpu.map_or("-".into(), |gpu| format!("{:.0}", gpu.1 .0)),
        summary.bytes_written,
    );
}

fn bench(path: VideoPath, from: Source) {
    if from == Source::Screen {
        assert!(WindowsCapturePort::is_supported(), "WGC not supported");
    }
    let settings = Settings::from_env();
    let runs = env_number("OPENRECORD_BENCH_RUNS", 1);
    let seconds = env_number("OPENRECORD_BENCH_SECONDS", 15);
    for index in 0..runs {
        run(path, from, settings, index, seconds);
    }
}

#[test]
#[ignore = "records the screen for 15 s; run by hand, see the module docs"]
fn gpu_nvenc_h264_1080p60() {
    bench(VideoPath::NvencH264, Source::Screen);
}

#[test]
#[ignore = "records the screen for 15 s; run by hand, see the module docs"]
fn gpu_nvenc_hevc_1080p60() {
    bench(VideoPath::NvencHevc, Source::Screen);
}

#[test]
#[ignore = "records the screen for 15 s; run by hand, see the module docs"]
fn cpu_rav1e_av1_1080p60() {
    bench(VideoPath::Rav1e, Source::Screen);
}

#[test]
#[ignore = "records full-motion noise for 15 s; run by hand, see the module docs"]
fn gpu_nvenc_h264_motion() {
    bench(VideoPath::NvencH264, Source::Motion);
}

#[test]
#[ignore = "records full-motion noise for 15 s; run by hand, see the module docs"]
fn gpu_nvenc_hevc_motion() {
    bench(VideoPath::NvencHevc, Source::Motion);
}
