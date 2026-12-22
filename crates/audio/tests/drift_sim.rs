//! Drift correction on the whole engine (ADR-0020), against simulated
//! device clocks.
//!
//! Each scenario drives the real engine (control core, mixer
//! [`Processor`](openrecord_audio::rt::processor::Processor), source
//! runtime, resampler) step by step on a [`ManualMediaClock`], with one
//! simulated device whose clock drifts by a known amount and whose
//! reported capture times carry ±0.5 ms of seeded uniform jitter. Packets
//! are 10 ms long and delivered when the device's true clock completes
//! them.
//!
//! The device plays a 10 Hz sine. For every 100 ms of master output, a
//! least-squares fit against the phase the *true* device clock implies at
//! each output sample's media time measures where the engine put the
//! audio: the offset, in 48 kHz samples, between the frame the output
//! shows and the frame captured at that sample's pts. A 10 Hz sine keeps
//! the measure unambiguous over ±50 ms. This is the ground truth, not the
//! engine's own error estimate.
//!
//! Tolerance (ADR-0020), from 10 s after the first block: |offset| ≤ 48
//! samples (1 ms), RMS ≤ 12 samples (0.25 ms), the drift estimate within
//! 5 ppm of the truth from 32 s on (one full estimation window), and no
//! resync, underrun, gap or overrun.
//!
//! Every scenario simulates 10 minutes and prints its results; run with
//! `--nocapture` to see them.

use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MixPlan, SourceKey, SourceMetrics, SourcePlan,
};
use openrecord_application::ports::capture::{CaptureSourceId, CapturedVideoFrame};
use openrecord_application::services::canvas_loop::{CanvasPacer, Paced, PacingConfig, PacingMode};
use openrecord_audio::sync::align::sample_containing;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, Timestamp, VideoFrame,
};

const SOURCE: SourceKey = SourceKey(1);
const ENGINE_RATE: f64 = 48_000.0;
const SECOND_NS: i64 = 1_000_000_000;
const JITTER_NS: i64 = 500_000;
const STEP: Duration = Duration::from_millis(5);
const SINE_HZ: f64 = 10.0;
const AMPLITUDE: f64 = 0.25;
/// Output samples per measurement window (100 ms).
const WINDOW: usize = 4_800;
/// Time allowed to converge, from the first block.
const CONVERGENCE_S: f64 = 10.0;
/// Time after which the drift estimate is checked: one full window.
const ESTIMATE_S: f64 = 32.0;
const MAX_OFFSET_SAMPLES: f64 = 48.0;
const MAX_RMS_SAMPLES: f64 = 12.0;
const MAX_PPM_ERROR: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stall {
    None,
    /// Capture: the device delivers nothing for 2 s but keeps counting,
    /// then resumes with a position jump and a discontinuity flag.
    Counting,
    /// Capture: the device delivers nothing for 2 s and stops counting;
    /// it resumes where it left off, so its timeline moved by 2 s.
    Frozen,
    /// Loopback: nothing renders for 2 s (no packets), then it resumes
    /// with a position jump and a discontinuity flag.
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Sine,
    /// Silence with a click every device second.
    Clicks,
}

#[derive(Debug, Clone, Copy)]
struct Scenario {
    rate: u32,
    ppm: f64,
    seed: u64,
    seconds: u64,
    stall: Stall,
    signal: Signal,
    /// Largest error of a reported capture time.
    jitter_ns: i64,
}

impl Scenario {
    fn new(rate: u32, ppm: f64, seed: u64) -> Self {
        Self {
            rate,
            ppm,
            seed,
            seconds: 600,
            stall: Stall::None,
            signal: Signal::Sine,
            jitter_ns: JITTER_NS,
        }
    }

    fn mode(&self) -> StreamMode {
        if self.stall == Stall::Idle {
            StreamMode::Loopback
        } else {
            StreamMode::Capture
        }
    }
}

/// Stall start and length, from the first block.
const STALL_AT_S: f64 = 300.0;
const STALL_S: f64 = 2.0;

/// One 100 ms measurement.
#[derive(Debug, Clone, Copy)]
struct Window {
    /// Window start, in seconds from the first block.
    at_s: f64,
    /// Output lag behind the true capture time, in 48 kHz samples.
    offset: f64,
    /// Fitted amplitude (near 0 when the source rendered silence).
    amplitude: f64,
}

/// One click: where it should be and where it came out, in 48 kHz
/// samples on the media clock.
#[derive(Debug, Clone, Copy)]
struct Click {
    capture_ns: i64,
    expected: f64,
    measured: f64,
}

#[derive(Debug)]
struct Outcome {
    windows: Vec<Window>,
    /// Engine drift estimate every 100 ms: (seconds from first block,
    /// estimate).
    estimates: Vec<(f64, Option<f64>)>,
    clicks: Vec<Click>,
    /// Whether every block's pts followed the previous one by 480.
    pts_continuous: bool,
    blocks: u64,
    /// Seconds from the first block when the device resumed.
    resumed_at_s: Option<f64>,
    /// Source counters once the convergence time had passed.
    converged: Option<SourceMetrics>,
    metrics: SourceMetrics,
}

/// Least-squares fit of `y ≈ a·sin θ + b·cos θ` over one window.
#[derive(Debug, Default)]
struct PhaseFit {
    ss: f64,
    sc: f64,
    cc: f64,
    ys: f64,
    yc: f64,
    n: usize,
}

impl PhaseFit {
    fn add(&mut self, theta: f64, y: f64) {
        let (s, c) = theta.sin_cos();
        self.ss += s * s;
        self.sc += s * c;
        self.cc += c * c;
        self.ys += y * s;
        self.yc += y * c;
        self.n += 1;
    }

    /// Phase lag `φ` (radians) and amplitude of `A·sin(θ − φ)`.
    fn solve(&self) -> (f64, f64) {
        let det = self.ss * self.cc - self.sc * self.sc;
        let a = (self.ys * self.cc - self.yc * self.sc) / det;
        let b = (self.yc * self.ss - self.ys * self.sc) / det;
        ((-b).atan2(a), a.hypot(b))
    }
}

/// Keeps the last few blocks of master output to find clicks in.
struct ClickFinder {
    history: Vec<f32>,
    /// pts of `history[0]`.
    first_pts: i64,
    next_click: u64,
    period: u64,
}

impl ClickFinder {
    const BLOCKS: usize = 8;
    const HALF_SEARCH: i64 = 120;

    fn new(period: u64) -> Self {
        Self {
            history: Vec::with_capacity(480 * Self::BLOCKS),
            first_pts: 0,
            next_click: 1,
            period,
        }
    }

    fn push(&mut self, pts: i64, block: &[f32], device: &SimDevice, out: &mut Vec<Click>) {
        if self.history.len() == 480 * Self::BLOCKS {
            self.history.drain(..480);
            self.first_pts += 480;
        }
        if self.history.is_empty() {
            self.first_pts = pts;
        }
        self.history.extend_from_slice(block);
        let end = self.first_pts + i64::try_from(self.history.len()).unwrap();
        loop {
            let capture_ns = device.capture_time_ns(self.next_click * self.period);
            #[allow(clippy::cast_precision_loss)]
            let expected = capture_ns as f64 * ENGINE_RATE / 1e9;
            #[allow(clippy::cast_possible_truncation)]
            let centre = expected.round() as i64;
            if centre + Self::HALF_SEARCH + 1 >= end {
                return;
            }
            self.next_click += 1;
            if centre - Self::HALF_SEARCH - 1 < self.first_pts {
                continue;
            }
            let start = usize::try_from(centre - Self::HALF_SEARCH - self.first_pts).unwrap();
            let span = usize::try_from(2 * Self::HALF_SEARCH).unwrap();
            let (peak, value) = self.history[start..start + span]
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(i, v)| (start + i, *v))
                .unwrap();
            if value < 0.1 {
                continue;
            }
            let (left, centre_v, right) = (
                f64::from(self.history[peak - 1]),
                f64::from(self.history[peak]),
                f64::from(self.history[peak + 1]),
            );
            let shift = 0.5 * (left - right) / (left - 2.0 * centre_v + right);
            #[allow(clippy::cast_precision_loss)]
            let measured = (self.first_pts + i64::try_from(peak).unwrap()) as f64 + shift;
            out.push(Click {
                capture_ns,
                expected,
                measured,
            });
        }
    }
}

struct Rig {
    clock: Arc<ManualMediaClock>,
    backend: FakeDeviceBackend,
    engine: AudioEngine,
    driver: ManualDriver,
}

fn rig(scenario: &Scenario) -> Rig {
    let backend = FakeDeviceBackend::new();
    let (flow, mode) = match scenario.mode() {
        StreamMode::Loopback => (AudioFlow::Render, StreamMode::Loopback),
        StreamMode::Capture => (AudioFlow::Capture, StreamMode::Capture),
    };
    backend.add_endpoint("device", "Device", flow, default_format(scenario.rate, 2));
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(10 * SECOND_NS)).unwrap();
    let (engine, driver) = AudioEngine::manual(
        &AudioEngineConfig::default(),
        Arc::new(backend.clone()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .unwrap();
    engine
        .apply(MixPlan {
            sources: vec![SourcePlan {
                key: SOURCE,
                label: "Simulated".into(),
                endpoint: EndpointSelector::Device(DeviceRef {
                    flow,
                    id: AudioEndpointId::new("device"),
                    name_hint: None,
                }),
                mode,
                gain: 1.0,
                muted: false,
                sync_offset: Duration::ZERO,
            }],
            graph: None,
            effects: None,
        })
        .unwrap();
    Rig {
        clock,
        backend,
        engine,
        driver,
    }
}

fn source_metrics(engine: &AudioEngine) -> SourceMetrics {
    engine
        .metrics()
        .sources
        .into_iter()
        .find(|s| s.key == SOURCE)
        .unwrap()
}

#[allow(clippy::too_many_lines)]
fn simulate(scenario: &Scenario) -> Outcome {
    let mut rig = rig(scenario);
    let start_ns = rig.clock.now().ticks;
    let first_pts = rig.driver.next_pts();
    let mut device: Option<(FakeStream, SimDevice)> = None;
    let mut windows = Vec::with_capacity(6_100);
    let mut estimates = Vec::with_capacity(6_100);
    let mut clicks = Vec::with_capacity(700);
    let mut finder = ClickFinder::new(u64::from(scenario.rate));
    let mut fit = PhaseFit::default();
    let mut window_start = first_pts;
    let mut expected_pts = first_pts;
    let mut pts_continuous = true;
    let mut blocks = 0_u64;
    let mut stalled = false;
    let mut resumed_at_s = None;
    let mut flag_next = false;
    let mut channel0 = vec![0.0_f32; 480];
    let end_ns = start_ns + i64::try_from(scenario.seconds).unwrap() * SECOND_NS;
    #[allow(clippy::cast_possible_truncation)]
    let stall_from = start_ns + (STALL_AT_S * 1e9) as i64;
    #[allow(clippy::cast_possible_truncation)]
    let stall_to = stall_from + (STALL_S * 1e9) as i64;
    let mut iteration = 0_u64;
    let mut converged = None;

    while rig.clock.now().ticks < end_ns {
        iteration += 1;
        rig.clock.advance(STEP);
        let now = rig.clock.now().ticks;

        // Control thread: open the stream, attach the simulated device.
        if iteration % 20 == 1 || device.is_none() {
            rig.driver.control_tick();
        }
        if device.is_none() {
            if let Some(stream) = rig.backend.running_streams().into_iter().next() {
                let format = stream.format();
                let amplitude = match scenario.signal {
                    Signal::Sine => AMPLITUDE,
                    Signal::Clicks => 0.0,
                };
                let mut sim = SimDevice::new(
                    format.sample_rate,
                    format.channels,
                    format.sample_rate / 100,
                    now,
                    SINE_HZ,
                    amplitude,
                )
                .with_drift_ppm(scenario.ppm)
                .with_jitter(scenario.jitter_ns, scenario.seed);
                if scenario.signal == Signal::Clicks {
                    sim = sim.with_clicks(u64::from(format.sample_rate), 0.5);
                }
                device = Some((stream, sim));
            }
        }

        // Device thread.
        if let Some((stream, sim)) = &mut device {
            let in_stall = scenario.stall != Stall::None && (stall_from..stall_to).contains(&now);
            if in_stall && !stalled {
                stalled = true;
            }
            if !in_stall && stalled {
                stalled = false;
                flag_next = true;
                #[allow(clippy::cast_precision_loss)]
                let at = (now - start_ns) as f64 / 1e9;
                resumed_at_s = Some(at);
                match scenario.stall {
                    Stall::Frozen => sim.shift_time(stall_to - stall_from),
                    // The device kept counting: drop what it captured.
                    Stall::Counting | Stall::Idle => {
                        while sim.next_ready_ns() <= now - 10_000_000 {
                            let _ = sim.next_packet(PacketFlags::NONE);
                        }
                    }
                    Stall::None => {}
                }
            }
            if !stalled {
                while sim.next_ready_ns() <= now {
                    let flags = if flag_next {
                        flag_next = false;
                        PacketFlags::DISCONTINUITY
                    } else {
                        PacketFlags::NONE
                    };
                    stream.push(sim.next_packet(flags));
                }
            }
        }

        // Mixer thread, and the measurement of what it rendered.
        while rig.driver.next_deadline_ns() <= now {
            let pts = rig.driver.run_block();
            blocks += 1;
            pts_continuous &= pts == expected_pts;
            expected_pts = pts + 480;
            channel0.copy_from_slice(&rig.driver.master()[0]);
            let Some((_, sim)) = &device else {
                window_start = pts + 480;
                continue;
            };
            if scenario.signal == Signal::Clicks {
                finder.push(pts, &channel0, sim, &mut clicks);
                continue;
            }
            for (i, &sample) in channel0.iter().enumerate() {
                let at = pts + i64::try_from(i).unwrap();
                // Media time of this output sample, to the nanosecond.
                let time_ns = at * 62_500 / 3;
                let theta = sim.phase_at(sim.true_position_at(time_ns));
                fit.add(theta, f64::from(sample));
            }
            if fit.n >= WINDOW {
                let (lag, amplitude) = fit.solve();
                // Device frames behind, then 48 kHz samples.
                let frames = lag * f64::from(scenario.rate) / (TAU * SINE_HZ);
                let offset = frames / sim.true_rate() * ENGINE_RATE;
                #[allow(clippy::cast_precision_loss)]
                let at_s = (window_start - first_pts) as f64 / ENGINE_RATE;
                windows.push(Window {
                    at_s,
                    offset,
                    amplitude,
                });
                fit = PhaseFit::default();
                window_start = pts + 480;
            }
        }

        if iteration.is_multiple_of(20) {
            #[allow(clippy::cast_precision_loss)]
            let at = (now - start_ns) as f64 / 1e9;
            let metrics = source_metrics(&rig.engine);
            estimates.push((at, metrics.sync.drift_ppm));
            if converged.is_none() && at >= CONVERGENCE_S {
                converged = Some(metrics);
            }
        }
    }
    let metrics = source_metrics(&rig.engine);
    rig.engine.shutdown();
    Outcome {
        windows,
        estimates,
        clicks,
        pts_continuous,
        blocks,
        resumed_at_s,
        converged,
        metrics,
    }
}

#[derive(Debug, Clone, Copy)]
struct Stats {
    count: usize,
    mean: f64,
    rms: f64,
    max_abs: f64,
}

fn stats(values: impl Iterator<Item = f64>) -> Stats {
    let (mut count, mut sum, mut sum_sq, mut max_abs) = (0_usize, 0.0, 0.0, 0.0_f64);
    for value in values {
        count += 1;
        sum += value;
        sum_sq += value * value;
        max_abs = max_abs.max(value.abs());
    }
    #[allow(clippy::cast_precision_loss)]
    let n = count.max(1) as f64;
    Stats {
        count,
        mean: sum / n,
        rms: (sum_sq / n).sqrt(),
        max_abs,
    }
}

/// Offsets of the windows in `from_s..to_s` where the source played.
fn offsets(outcome: &Outcome, from_s: f64, to_s: f64) -> Stats {
    stats(
        outcome
            .windows
            .iter()
            .filter(|w| w.at_s >= from_s && w.at_s < to_s && w.amplitude > 0.8 * AMPLITUDE)
            .map(|w| w.offset),
    )
}

/// Largest estimate error from `from_s` on, and the last time the error
/// was above [`MAX_PPM_ERROR`].
fn estimate_errors(outcome: &Outcome, truth: f64, from_s: f64) -> (f64, Option<f64>, f64) {
    let mut worst = 0.0_f64;
    let mut last_out = None;
    for &(at, estimate) in &outcome.estimates {
        let error = estimate.map_or(f64::INFINITY, |e| (e - truth).abs());
        if error > MAX_PPM_ERROR {
            last_out = Some(at);
        }
        if at >= from_s {
            worst = worst.max(error);
        }
    }
    let last = outcome
        .estimates
        .last()
        .and_then(|(_, e)| *e)
        .unwrap_or(f64::NAN);
    (worst, last_out, last)
}

fn describe(scenario: &Scenario) -> String {
    #[allow(clippy::cast_precision_loss)]
    let jitter_ms = scenario.jitter_ns as f64 / 1e6;
    format!(
        "{} Hz, {:+} ppm, jitter +-{jitter_ms} ms, seed {}",
        scenario.rate, scenario.ppm, scenario.seed
    )
}

fn print_offsets(label: &str, outcome: &Outcome, from_s: f64, to_s: f64) -> Stats {
    let all = offsets(outcome, from_s, to_s);
    let last = offsets(outcome, to_s - 10.0, to_s);
    println!(
        "{label}: offset from {from_s:.0} s to {to_s:.0} s over {} windows: mean {:+.3}, \
         rms {:.3}, max |{:.3}| samples; last 10 s mean {:+.3} samples ({:+.1} us)",
        all.count,
        all.mean,
        all.rms,
        all.max_abs,
        last.mean,
        last.mean / ENGINE_RATE * 1e6
    );
    all
}

/// Check one steady scenario against the tolerance and print its numbers.
fn check_steady(scenario: &Scenario) {
    let outcome = simulate(scenario);
    let label = describe(scenario);
    #[allow(clippy::cast_precision_loss)]
    let end_s = scenario.seconds as f64;
    let steady = print_offsets(&label, &outcome, CONVERGENCE_S, end_s);
    let early = offsets(&outcome, 0.0, CONVERGENCE_S);
    let (worst_ppm, last_out, last_ppm) = estimate_errors(&outcome, scenario.ppm, ESTIMATE_S);
    let sync = outcome.metrics.sync;
    println!(
        "{label}: first {CONVERGENCE_S:.0} s max |{:.3}| samples; estimate at end {last_ppm:+.3} \
         ppm, worst error from {ESTIMATE_S:.0} s {worst_ppm:.3} ppm, last above \
         {MAX_PPM_ERROR} ppm at {}; correction {:+.3} ppm, fit residual {:.1} us; resyncs {}, \
         clamped blocks {} (all while converging: {}), outliers {}, restarts {}",
        early.max_abs,
        last_out.map_or_else(|| "never".to_owned(), |s| format!("{s:.1} s")),
        sync.correction_ppm,
        sync.fit_residual_us.unwrap_or(f64::NAN),
        outcome.metrics.resyncs,
        sync.clamped_blocks,
        outcome
            .converged
            .as_ref()
            .is_some_and(|c| c.sync.clamped_blocks == sync.clamped_blocks),
        sync.timing_outliers,
        sync.estimator_restarts
    );
    assert!(sync.corrected, "{label}");
    assert!(outcome.pts_continuous, "{label}: pts jumped");
    assert!(outcome.blocks >= scenario.seconds * 100 - 10, "{label}");
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let expected_windows = ((end_s - CONVERGENCE_S) * 10.0) as usize;
    assert!(steady.count + 2 >= expected_windows, "{label}: {steady:?}");
    assert!(steady.max_abs <= MAX_OFFSET_SAMPLES, "{label}: {steady:?}");
    assert!(steady.rms <= MAX_RMS_SAMPLES, "{label}: {steady:?}");
    assert!(worst_ppm <= MAX_PPM_ERROR, "{label}: {worst_ppm} ppm");
    let m = &outcome.metrics;
    assert_eq!(m.resyncs, 0, "{label}: {m:?}");
    assert_eq!(m.underrun_blocks, 0, "{label}: {m:?}");
    assert_eq!(m.gap_frames, 0, "{label}: {m:?}");
    assert_eq!(m.overrun_frames, 0, "{label}: {m:?}");
    // The rate may touch the clamp while converging (a 2000 ppm device
    // starts 2 ms off when the first fit replaces the nominal rate), never
    // after.
    let converged = outcome.converged.as_ref().expect("converged");
    assert_eq!(
        sync.clamped_blocks, converged.sync.clamped_blocks,
        "{label}: clamped after convergence: {m:?}"
    );
}

macro_rules! steady {
    ($($name:ident: $rate:expr, $ppm:expr, $seed:expr;)*) => {
        $(
            #[test]
            fn $name() {
                check_steady(&Scenario::new($rate, $ppm, $seed));
            }
        )*
    };
}

steady! {
    steady_44100_0_ppm: 44_100, 0.0, 1;
    steady_44100_plus_100_ppm: 44_100, 100.0, 2;
    steady_44100_minus_100_ppm: 44_100, -100.0, 3;
    steady_44100_plus_1000_ppm: 44_100, 1000.0, 4;
    steady_44100_minus_1000_ppm: 44_100, -1000.0, 5;
    steady_48000_0_ppm: 48_000, 0.0, 6;
    steady_48000_plus_100_ppm: 48_000, 100.0, 7;
    steady_48000_minus_100_ppm: 48_000, -100.0, 8;
    steady_48000_plus_1000_ppm: 48_000, 1000.0, 9;
    steady_48000_minus_1000_ppm: 48_000, -1000.0, 10;
    steady_96000_0_ppm: 96_000, 0.0, 11;
    steady_96000_plus_100_ppm: 96_000, 100.0, 12;
    steady_96000_minus_100_ppm: 96_000, -100.0, 13;
    steady_96000_plus_1000_ppm: 96_000, 1000.0, 14;
    steady_96000_minus_1000_ppm: 96_000, -1000.0, 15;
    steady_48000_plus_2000_ppm: 48_000, 2000.0, 16;
    steady_48000_minus_2000_ppm: 48_000, -2000.0, 17;
}

/// Uniform jitter of ±1.25 ms has an RMS of 0.72 ms, what the live
/// loopback run measured on the development machine (ADR-0020): the
/// tolerance still holds.
#[test]
fn steady_48000_plus_1000_ppm_with_the_jitter_measured_live() {
    check_steady(&Scenario {
        jitter_ns: 1_250_000,
        ..Scenario::new(48_000, 1000.0, 18)
    });
}

/// A stall of 2 s at 5 minutes: exactly one re-anchor, counted once, the
/// block timeline untouched, and the tolerance met again 10 s after the
/// device resumed.
fn check_stall(stall: Stall, seed: u64) {
    let scenario = Scenario {
        stall,
        ..Scenario::new(48_000, 1000.0, seed)
    };
    let outcome = simulate(&scenario);
    let label = format!("{} with a {stall:?} stall", describe(&scenario));
    let resumed = outcome.resumed_at_s.expect("the device resumed");
    let before = print_offsets(&label, &outcome, CONVERGENCE_S, STALL_AT_S);
    let after = print_offsets(&label, &outcome, resumed + CONVERGENCE_S, 600.0);
    let around = offsets(&outcome, resumed, resumed + CONVERGENCE_S);
    let m = &outcome.metrics;
    let (_, _, last_ppm) = estimate_errors(&outcome, scenario.ppm, ESTIMATE_S);
    println!(
        "{label}: resumed at {resumed:.2} s; first {CONVERGENCE_S:.0} s after max |{:.3}| \
         samples; resyncs {}, idle resumes {}, underrun blocks {}, idle blocks {}, \
         discontinuities {}, restarts {}, outliers {}, estimate at end {last_ppm:+.3} ppm",
        around.max_abs,
        m.resyncs,
        m.idle_resumes,
        m.underrun_blocks,
        m.idle_blocks,
        m.discontinuities,
        m.sync.estimator_restarts,
        m.sync.timing_outliers
    );
    assert!(outcome.pts_continuous, "{label}: pts jumped");
    for stats in [before, after] {
        assert!(stats.count > 2_000, "{label}: {stats:?}");
        assert!(stats.max_abs <= MAX_OFFSET_SAMPLES, "{label}: {stats:?}");
        assert!(stats.rms <= MAX_RMS_SAMPLES, "{label}: {stats:?}");
    }
    assert!((last_ppm - scenario.ppm).abs() <= MAX_PPM_ERROR, "{label}");
    if stall == Stall::Idle {
        assert_eq!(m.resyncs, 0, "{label}: {m:?}");
        assert_eq!(m.idle_resumes, 1, "{label}: {m:?}");
        assert!(m.idle_blocks >= 190, "{label}: {m:?}");
    } else {
        assert_eq!(m.resyncs, 1, "{label}: {m:?}");
        assert!(m.underrun_blocks >= 190, "{label}: {m:?}");
    }
    assert_eq!(m.discontinuities, 1, "{label}: {m:?}");
    assert_eq!(m.gap_frames, 0, "{label}: {m:?}");
}

#[test]
fn a_capture_device_that_stalls_and_keeps_counting_resyncs_once() {
    check_stall(Stall::Counting, 21);
}

#[test]
fn a_capture_device_that_stalls_and_stops_counting_resyncs_once() {
    check_stall(Stall::Frozen, 22);
}

#[test]
fn a_loopback_stream_that_goes_idle_resumes_once_without_a_resync() {
    check_stall(Stall::Idle, 23);
}

/// Beyond the ±0.5 % limit the read rate stays clamped, the phase error
/// grows until it crosses 20 ms, and the source re-anchors: a bounded,
/// counted number of resyncs instead of an ever-growing offset.
fn check_beyond_clamp(ppm: f64, seed: u64) {
    let scenario = Scenario::new(48_000, ppm, seed);
    let outcome = simulate(&scenario);
    let label = describe(&scenario);
    let m = &outcome.metrics;
    let all = offsets(&outcome, CONVERGENCE_S, 600.0);
    println!(
        "{label}: beyond the clamp: resyncs {}, clamped blocks {} of {}, correction {:+.1} ppm, \
         estimate {:+.3} ppm, offset max |{:.1}| samples ({:.2} ms), rms {:.1} samples",
        m.resyncs,
        m.sync.clamped_blocks,
        outcome.blocks,
        m.sync.correction_ppm,
        m.sync.drift_ppm.unwrap_or(f64::NAN),
        all.max_abs,
        all.max_abs / ENGINE_RATE * 1e3,
        all.rms
    );
    assert!(outcome.pts_continuous, "{label}");
    // 0.3 % too slow or fast: 1.8 s over 10 minutes, made up 20 ms at a
    // time.
    assert!(
        (60..=120).contains(&m.resyncs),
        "{label}: {} resyncs",
        m.resyncs
    );
    assert!(m.sync.clamped_blocks > outcome.blocks / 2, "{label}: {m:?}");
    assert!(
        (m.sync.correction_ppm.abs() - 5_000.0).abs() < 1.0,
        "{label}"
    );
    // The offset never runs away: one resync threshold plus one block.
    assert!(all.max_abs <= 0.021 * ENGINE_RATE, "{label}: {all:?}");
}

#[test]
fn a_device_8000_ppm_fast_is_clamped_and_resyncs_a_bounded_number_of_times() {
    check_beyond_clamp(8000.0, 31);
}

#[test]
fn a_device_8000_ppm_slow_is_clamped_and_resyncs_a_bounded_number_of_times() {
    check_beyond_clamp(-8000.0, 32);
}

fn video_frame(at: Timestamp) -> CapturedVideoFrame {
    CapturedVideoFrame {
        frame: VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from(vec![0_u8; 16].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: at,
        },
        source: CaptureSourceId::new("camera"),
        capture_pts: at,
        dropped_since_last: 0,
    }
}

/// Clicks captured once a second by a device 1000 ppm fast come out
/// within 1 ms of their capture time on the 48 kHz grid, for 10 minutes;
/// a video frame captured at the same instant lands, through the canvas
/// pacer alone, in the slot nearest to that time, so the audio sample
/// under that slot is the click to within the audio residual plus half a
/// frame.
#[test]
fn clicks_line_up_with_video_frames_captured_at_the_same_instant() {
    let scenario = Scenario {
        signal: Signal::Clicks,
        ..Scenario::new(48_000, 1000.0, 41)
    };
    let outcome = simulate(&scenario);
    let label = describe(&scenario);
    let rate = FrameRate::FPS_60;
    let mut pacer = CanvasPacer::new(PacingConfig {
        rate,
        repeat_after: None,
        mode: PacingMode::NewestInSlot,
    });
    let mut decisions = Vec::new();
    for click in &outcome.clicks {
        pacer.on_frame(
            video_frame(Timestamp::from_nanos(click.capture_ns)),
            &mut decisions,
        );
    }
    pacer.finish(&mut decisions);
    assert_eq!(decisions.len(), outcome.clicks.len());
    let half_frame = ENGINE_RATE / 120.0;
    let mut worst_audio = 0.0_f64;
    let mut worst_av = 0.0_f64;
    let first_ns = outcome.clicks[0].capture_ns;
    for (click, decision) in outcome.clicks.iter().zip(&decisions) {
        let Paced::New { pts, frame } = decision else {
            panic!("{label}: unexpected repeat");
        };
        assert_eq!(frame.capture_pts.ticks, click.capture_ns);
        // The slot is the 60 fps grid point nearest to the capture time,
        // whatever the audio did.
        let slot_ns = i128::from(pts.ticks) * 1_000_000_000 / i128::from(pts.time_base_hz);
        assert!(
            (slot_ns - i128::from(click.capture_ns)).abs() <= 8_333_334,
            "{label}: slot {slot_ns} for {}",
            click.capture_ns
        );
        #[allow(clippy::cast_precision_loss)]
        let since_s = (click.capture_ns - first_ns) as f64 / 1e9;
        if since_s < CONVERGENCE_S {
            continue;
        }
        let audio = click.measured - click.expected;
        let slot_sample = sample_containing(*pts).unwrap();
        #[allow(clippy::cast_precision_loss)]
        let av = click.measured - slot_sample as f64;
        worst_audio = worst_audio.max(audio.abs());
        worst_av = worst_av.max(av.abs());
        assert!(audio.abs() <= MAX_OFFSET_SAMPLES, "{label}: {click:?}");
        assert!(
            av.abs() <= MAX_OFFSET_SAMPLES + half_frame + 1.0,
            "{label}: {click:?}"
        );
    }
    let last = outcome.clicks.last().unwrap();
    #[allow(clippy::cast_precision_loss)]
    let last_at_s = (last.capture_ns - first_ns) as f64 / 1e9;
    println!(
        "{label}: {} clicks; worst click offset from its capture time {worst_audio:.3} samples \
         ({:.1} us); last click (at {:.1} s) {:+.3} samples; worst distance to the 60 fps slot \
         of a frame captured at the same time {worst_av:.1} samples (half a frame is \
         {half_frame:.0})",
        outcome.clicks.len(),
        worst_audio / ENGINE_RATE * 1e6,
        last_at_s,
        last.measured - last.expected
    );
    assert!(outcome.clicks.len() >= 590, "{label}");
    assert_eq!(outcome.metrics.resyncs, 0);
}
