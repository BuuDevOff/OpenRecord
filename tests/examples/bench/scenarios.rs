//! The named scenarios, what one trial of each runs, and the runs left to
//! the owner on an idle hardware GPU (ADR-0221, ADR-0281).

use std::time::{Duration, Instant};

use openrecord_telemetry::LatencySummary;
use openrecord_tests::bench::{FrameTimes, Summary};
use serde_json::{json, Value};

use crate::audio::AudioRun;
use crate::preview::{PreviewRun, Renderer};
use crate::record::{
    DualCanvasRun, Encoder, RecordRun, RecordSpec, MOBILE_1080X1920P60, PC_1080P60, RECORD_360P30,
    RECORD_720P30,
};
use crate::sampler::Sampler;
use crate::Protocol;

/// What a scenario runs.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Idle,
    Preview(Renderer),
    Record(RecordSpec),
    DualCanvas(Encoder),
    Audio,
    /// Run by the streaming harness, an example of `openrecord-streaming`
    /// (the crate with the RTMP client and the loopback ingest server):
    /// `bench_live trial <name>` prints the same JSON line.
    Live,
}

/// A named scenario of `run`.
#[derive(Debug)]
pub struct Scenario {
    pub name: &'static str,
    /// The scenario of `docs/benchmarks.md` it stands for.
    pub stands_for: &'static str,
    pub description: &'static str,
    pub kind: Kind,
}

impl Scenario {
    /// Whether this system can run it: Direct3D 11 is Windows only.
    pub fn runs_here(&self) -> bool {
        let windows_only =
            self.needs_hardware() || matches!(self.kind, Kind::Preview(Renderer::Warp));
        !windows_only || cfg!(windows)
    }

    /// Whether it uses the hardware GPU or its encoder: such a scenario
    /// runs only with `--hardware`, on a machine whose GPU is idle.
    pub fn needs_hardware(&self) -> bool {
        match self.kind {
            Kind::Preview(renderer) => renderer == Renderer::Hardware,
            Kind::Record(spec) => spec.encoder == Encoder::NvencH264,
            Kind::DualCanvas(encoder) => encoder == Encoder::NvencH264,
            Kind::Idle | Kind::Audio | Kind::Live => false,
        }
    }
}

/// Every scenario the harness runs: first those on the CPU or on WARP
/// (Windows' software rasterizer), then those that need `--hardware`.
pub static SCENARIOS: [Scenario; 20] = [
    Scenario {
        name: "idle",
        stands_for: "S-00 (floor)",
        description: "The harness process with no pipeline: the resource sampler alone. \
                      The floor the other scenarios are read against, not the app's idle \
                      (that needs its window).",
        kind: Kind::Idle,
    },
    Scenario {
        name: "preview-cpu",
        stands_for: "S-01",
        description: "The program preview service on the CPU renderer: one scene, a \
                      synthetic 1920x1080 display changing 60 times a second fitted to the \
                      1920x1080 canvas, previewed at 640x360 and 30 frames a second, as the \
                      Production stage asks. No window: the stage's own drawing is not \
                      included.",
        kind: Kind::Preview(Renderer::Cpu),
    },
    Scenario {
        name: "preview-warp",
        stands_for: "S-01",
        description: "As preview-cpu, drawn by the Direct3D 11 preview renderer on a WARP \
                      device (Windows' software rasterizer, on the CPU): the GPU path's \
                      work without a hardware GPU. Windows only.",
        kind: Kind::Preview(Renderer::Warp),
    },
    Scenario {
        name: "record-rav1e-360p30",
        stands_for: "memory of a long recording (CPU encoder)",
        description: "As record-rav1e-720p30 from a 640x360 source to a 640x360 canvas (4 \
                      distinct frames), VBR 800 kb/s: small enough for rav1e to fill its \
                      look-ahead during the warm-up, so a longer run shows whether memory \
                      goes on growing.",
        kind: Kind::Record(RECORD_360P30),
    },
    Scenario {
        name: "record-rav1e-720p30",
        stands_for: "S-02 (CPU encoder)",
        description: "A recording through the CPU path: a synthetic 1280x720 source at 30 \
                      frames a second (8 frames of moving bars, stamped on arrival), the \
                      canvas and CPU converter to I420, rav1e AV1 (speed 10, VBR 2500 kb/s, \
                      low latency, 2 s GOP) and the fragmented MP4 muxer, written to a \
                      temporary folder that is deleted after the trial.",
        kind: Kind::Record(RECORD_720P30),
    },
    Scenario {
        name: "record-rav1e-1080p60",
        stands_for: "S-02 (CPU encoder)",
        description: "As record-rav1e-720p30 at 1920x1080 and 60 frames a second (4 \
                      distinct frames), rav1e at VBR 6000 kb/s.",
        kind: Kind::Record(PC_1080P60),
    },
    Scenario {
        name: "record-rav1e-1440p60",
        stands_for: "S-05 (CPU encoder)",
        description: "As record-rav1e-1080p60 at 2560x1440, rav1e at VBR 9000 kb/s.",
        kind: Kind::Record(RecordSpec::new((2560, 1440), 60, 9000)),
    },
    Scenario {
        name: "record-rav1e-2160p60",
        stands_for: "S-06 (CPU encoder)",
        description: "As record-rav1e-1080p60 at 3840x2160, rav1e at VBR 20000 kb/s.",
        kind: Kind::Record(RecordSpec::new((3840, 2160), 60, 20_000)),
    },
    Scenario {
        name: "record-rav1e-mobile",
        stands_for: "mobile only",
        description: "Only the Mobile canvas of the standard set: 1080x1920 at 60 frames a \
                      second, a synthetic 1920x1080 display fitted on it (centred on black), \
                      rav1e at VBR 6000 kb/s.",
        kind: Kind::Record(MOBILE_1080X1920P60),
    },
    Scenario {
        name: "dual-canvas-rav1e",
        stands_for: "S-04",
        description: "The PC (1920x1080) and Mobile (1080x1920) canvases recorded at once at \
                      60 frames a second, each with its own converter and rav1e encoder (VBR \
                      6000 kb/s), reading one synthetic 1920x1080 display opened once through \
                      the capture port every canvas uses (ADR-0276). Two simultaneous \
                      recordings.",
        kind: Kind::DualCanvas(Encoder::Rav1e),
    },
    Scenario {
        name: "audio-engine-8-tracks",
        stands_for: "audio underruns",
        description: "The app's threaded audio engine mixing four simulated devices (two \
                      48 kHz loopbacks, two 44.1 kHz microphones drifting by +60 and -40 ppm, \
                      10 ms packets fed in real time) through a Master bus into eight tracks, \
                      each track's tap read as a recording reads it: blocks, late blocks, \
                      source underruns and tap overflows. No audio device is opened.",
        kind: Kind::Audio,
    },
    Scenario {
        name: "live-rav1e-720p30-1",
        stands_for: "S-03 without the recording",
        description: "Go Live through the app's program pipeline and streaming service: a \
                      synthetic 1280x720 I420 source at 30 frames a second (no conversion), \
                      rav1e AV1 (speed 10, CBR 2500 kb/s, 2 s GOP), Enhanced RTMP over \
                      loopback to one in-process ingest server that counts and discards the \
                      media. Run by the streaming harness.",
        kind: Kind::Live,
    },
    Scenario {
        name: "multistream-rav1e-720p30-3",
        stands_for: "S-07",
        description: "As live-rav1e-720p30-1 to three loopback ingest servers: one encoder, \
                      three destinations. Run by the streaming harness.",
        kind: Kind::Live,
    },
    Scenario {
        name: "record-and-live-rav1e-720p30",
        stands_for: "S-03",
        description: "As live-rav1e-720p30-1, recording at the same time from the same \
                      encoder (ADR-0072): the recording's packets are written as they come \
                      to a file in a temporary folder (the fragmented MP4 muxer is not a \
                      dependency of the streaming crate). Run by the streaming harness.",
        kind: Kind::Live,
    },
    Scenario {
        name: "preview-d3d11",
        stands_for: "S-01 (GPU)",
        description: "As preview-cpu, drawn by the Direct3D 11 preview renderer on the default \
                      hardware adapter, as the app draws it.",
        kind: Kind::Preview(Renderer::Hardware),
    },
    Scenario {
        name: "record-nvenc-1080p60",
        stands_for: "S-02",
        description: "As record-rav1e-1080p60 through the GPU path: the synthetic frames \
                      uploaded from system memory, the Direct3D 11 compositor to NV12 and \
                      NVENC H.264 (preset P4, low latency, CBR 12000 kb/s, 2 s GOP, no \
                      B-frames).",
        kind: Kind::Record(PC_1080P60.on_nvenc(12_000)),
    },
    Scenario {
        name: "record-nvenc-1440p60",
        stands_for: "S-05",
        description: "As record-nvenc-1080p60 at 2560x1440, CBR 24000 kb/s.",
        kind: Kind::Record(RecordSpec::new((2560, 1440), 60, 0).on_nvenc(24_000)),
    },
    Scenario {
        name: "record-nvenc-2160p60",
        stands_for: "S-06",
        description: "As record-nvenc-1080p60 at 3840x2160, CBR 40000 kb/s (33 MB uploaded for \
                      each frame).",
        kind: Kind::Record(RecordSpec::new((3840, 2160), 60, 0).on_nvenc(40_000)),
    },
    Scenario {
        name: "record-nvenc-mobile",
        stands_for: "S-10",
        description: "Only the Mobile canvas, 1080x1920, with a 1920x1080 display fitted on it, \
                      as record-nvenc-1080p60.",
        kind: Kind::Record(MOBILE_1080X1920P60.on_nvenc(12_000)),
    },
    Scenario {
        name: "dual-canvas-nvenc",
        stands_for: "S-04",
        description: "The PC and Mobile canvases recorded at once from one capture, each with \
                      its own Direct3D 11 compositor and NVENC H.264 session on one device, CBR \
                      12000 kb/s each.",
        kind: Kind::DualCanvas(Encoder::NvencH264),
    },
];

/// A run on a hardware GPU or encoder that prints its own figures, beside
/// the harness: the owner makes it on an idle machine.
struct OwnerRun {
    name: &'static str,
    what: &'static str,
    command: &'static str,
}

const OWNER_RUNS: [OwnerRun; 4] = [
    OwnerRun {
        name: "preview-d3d11",
        what: "The program preview on the Direct3D 11 renderer, synthetic and live display, \
               at 640x360 to 2560x1440.",
        command: "OPENRECORD_PREVIEW_RENDERERS=gpu cargo test --release -p openrecord-tests \
                  --test preview_live -- --ignored --nocapture --test-threads=1",
    },
    OwnerRun {
        name: "record-nvenc-h264-1080p60",
        what: "1080p60 screen recording through the GPU compositor and NVENC H.264, with \
               process and system CPU, GPU engines and the OBS columns.",
        command: "OPENRECORD_BENCH_RUNS=3 OPENRECORD_BENCH_SECONDS=60 cargo test --release \
                  -p openrecord-tests --test gpu_recording_live gpu_nvenc_h264_1080p60 -- \
                  --ignored --nocapture --test-threads=1",
    },
    OwnerRun {
        name: "record-nvenc-motion-2160p60",
        what: "Noise that changes every frame through NVENC H.264 at 2160p60, the largest \
               load (OPENRECORD_BENCH_SIZE sets another size).",
        command: "OPENRECORD_BENCH_SIZE=3840x2160 cargo test --release -p openrecord-tests \
                  --test gpu_recording_live gpu_nvenc_h264_motion -- --ignored --nocapture \
                  --test-threads=1",
    },
    OwnerRun {
        name: "encode-hot-path",
        what: "NVENC convert, feed and drain p50/p95/p99 at 1080p, 1440p and 2160p.",
        command: "cargo test --release -p openrecord-tests --test encode_hot_path_bench -- \
                  --ignored --nocapture --test-threads=1",
    },
];

pub fn find(name: &str) -> Option<&'static Scenario> {
    SCENARIOS.iter().find(|scenario| scenario.name == name)
}

pub fn print_list() {
    println!("Scenarios this harness runs:");
    for scenario in &SCENARIOS {
        let note = if !scenario.runs_here() {
            " [not on this OS]"
        } else if scenario.needs_hardware() {
            " [only with --hardware, on an idle GPU]"
        } else {
            ""
        };
        println!(
            "  {:<30} {}{note}: {}",
            scenario.name, scenario.stands_for, scenario.description
        );
    }
    println!();
    println!(
        "The Live scenarios need the streaming harness built beside this one:\n  \
         cargo build --release -p openrecord-streaming --example bench_live"
    );
    println!();
    println!("Hardware runs beside the harness, on an idle GPU (they print their own figures):");
    for run in &OWNER_RUNS {
        println!("  {:<30} {}", run.name, run.what);
        println!("  {:<30} {}", "", run.command);
    }
}

/// A scenario started in this process.
pub trait Running {
    /// Stop it and return its media figures.
    fn finish(self: Box<Self>, measured: Duration) -> Result<Value, String>;
}

/// One trial: sample from now, start the scenario, wait out the warm-up
/// and the measured time, stop sampling, then stop the scenario (its
/// stop is not measured).
pub fn run_trial(scenario: &Scenario, protocol: &Protocol) -> Result<Value, String> {
    let warmup = Duration::from_secs(protocol.warmup);
    let measured = Duration::from_secs(protocol.seconds);
    let sampler = Sampler::start(protocol.interval, warmup);
    let started = Instant::now();
    let measure_from = started + warmup;
    let window = (measure_from, measure_from + measured);
    let running: Box<dyn Running> = match scenario.kind {
        Kind::Idle => Box::new(Idle),
        Kind::Preview(renderer) => Box::new(PreviewRun::start(renderer, window.0, window.1)?),
        Kind::Record(spec) => Box::new(RecordRun::start(spec, window)?),
        Kind::DualCanvas(encoder) => Box::new(DualCanvasRun::start(encoder, window)?),
        Kind::Audio => {
            let mut run = AudioRun::start(window.0)?;
            run.mark_window();
            Box::new(run)
        }
        Kind::Live => {
            return Err(format!(
                "{} runs in the streaming harness (bench_live), not in this process",
                scenario.name
            ))
        }
    };
    // Half an interval past the end, so the sample at the end is taken.
    let end = window.1 + protocol.interval / 2;
    std::thread::sleep(end.saturating_duration_since(Instant::now()));
    let resources = sampler.finish();
    let media = running.finish(measured)?;
    Ok(json!({ "samples": resources, "media": media }))
}

struct Idle;

impl Running for Idle {
    fn finish(self: Box<Self>, _measured: Duration) -> Result<Value, String> {
        Ok(json!({}))
    }
}

pub fn latency_json(summary: &LatencySummary) -> Value {
    let ms = |value: Option<Duration>| value.map(|duration| duration.as_secs_f64() * 1e3);
    json!({
        "count": summary.count,
        "mean_ms": ms(summary.mean),
        "p50_ms": ms(summary.p50),
        "p95_ms": ms(summary.p95),
        "p99_ms": ms(summary.p99),
        "max_ms": ms(summary.max),
    })
}

fn exact_json(summary: Option<Summary>) -> Value {
    summary.map_or(Value::Null, |summary| {
        json!({
            "p50": summary.p50, "p95": summary.p95, "p99": summary.p99,
            "mean": summary.mean, "max": summary.max,
        })
    })
}

/// A stage's frames in the measured window: how many, how many a second,
/// how long each took and the time between them, in milliseconds.
pub fn frame_times_json(times: &FrameTimes) -> Value {
    json!({
        "frames": times.frames(),
        "per_second": times.per_second(),
        "took_ms": exact_json(times.took()),
        "interval_ms": exact_json(times.intervals()),
    })
}
