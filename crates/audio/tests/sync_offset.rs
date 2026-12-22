//! Per-source sync offsets on the whole engine (ADR-0155), measured in
//! 48 kHz samples against the true device clocks.
//!
//! Each scenario drives the real engine (control core, mixer, source
//! runtimes, resamplers, drift correction) step by step on a
//! [`ManualMediaClock`]. Every simulated device clicks once per device
//! second, its clock drifts by a known amount and its reported capture
//! times carry ±0.5 ms of seeded uniform jitter. A click captured at
//! media time `t` by a source with offset `D` must come out of that
//! source at sample `(t + D) · 48000`; the test finds each click's peak
//! (to a fraction of a sample) and reports how far it is from there.
//!
//! The mixer work (`run_block`) runs with a counting allocator armed once
//! every device is attached, so offset changes are checked against the
//! real-time rule too.
//!
//! Run with `--nocapture` to see the measurements.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MixPlan, SourceKey, SourceMetrics, SourcePlan, TapConfig, TapId,
};
use openrecord_application::ports::capture::{
    CaptureSourceId, CapturedAudioFrame, CapturedVideoFrame,
};
use openrecord_application::services::canvas_loop::{CanvasPacer, Paced, PacingConfig, PacingMode};
use openrecord_audio::sync::align::sample_containing;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{
    ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};

// ---------------------------------------------------------------------------
// Counting allocator (the pattern of `no_alloc.rs`)
// ---------------------------------------------------------------------------

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static FIRST_SEEN: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it.
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn armed() -> bool {
    ARMED.try_with(Cell::get).unwrap_or(false)
}

fn arm(on: bool) {
    ARMED.with(|armed| armed.set(on));
}

/// Count an armed allocation (or deallocation) and keep the backtrace of
/// the first one, taken disarmed.
fn record(what: &str, layout: Layout) {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    arm(false);
    if let Ok(mut first) = FIRST_SEEN.try_lock() {
        if first.is_none() {
            *first = Some(format!(
                "{what} of {} bytes at:\n{}",
                layout.size(),
                Backtrace::force_capture()
            ));
        }
    }
    arm(true);
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting touches
// atomics and a const thread-local, which never allocate; the backtrace
// `record` keeps is taken disarmed.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            record("allocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if armed() {
            record("zeroed allocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            record("deallocation", layout);
        }
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            record("reallocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds `realloc`'s
        // contract and `ptr` came from `System` with `layout`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

// ---------------------------------------------------------------------------
// Simulation
// ---------------------------------------------------------------------------

const ENGINE_RATE: f64 = 48_000.0;
const SECOND_NS: i64 = 1_000_000_000;
/// Media time when a simulation starts.
const START_NS: i64 = 10 * SECOND_NS;
const JITTER_NS: i64 = 500_000;
const STEP: Duration = Duration::from_millis(5);
/// Time allowed to converge, from the first block (ADR-0020).
const CONVERGENCE_S: f64 = 10.0;
/// ADR-0020's bound on the offset of converged audio: 1 ms.
const MAX_ERROR_SAMPLES: f64 = 48.0;

/// One simulated capture device and the source that reads it.
#[derive(Debug, Clone, Copy)]
struct Device {
    key: u64,
    endpoint: &'static str,
    rate: u32,
    ppm: f64,
    seed: u64,
    offset: Duration,
}

impl Device {
    fn plan(&self) -> SourcePlan {
        SourcePlan {
            key: SourceKey(self.key),
            label: self.endpoint.to_owned(),
            endpoint: EndpointSelector::Device(DeviceRef {
                flow: AudioFlow::Capture,
                id: AudioEndpointId::new(self.endpoint),
                name_hint: None,
            }),
            mode: StreamMode::Capture,
            gain: 1.0,
            muted: false,
            sync_offset: self.offset,
        }
    }
}

/// One click: when it was captured, where it should be and where it
/// came out, in 48 kHz samples on the media clock.
#[derive(Debug, Clone, Copy)]
struct Click {
    capture_ns: i64,
    /// The offset the source had when the click was expected.
    offset: Duration,
    expected: f64,
    measured: f64,
}

impl Click {
    fn error(&self) -> f64 {
        self.measured - self.expected
    }
}

/// Finds the clicks of one source in its rendered blocks.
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

    /// Add the block at `pts`; record every click whose search window it
    /// completes, expected `offset` after its capture time.
    fn push(
        &mut self,
        pts: i64,
        block: &[f32],
        device: &SimDevice,
        offset: Duration,
        out: &mut Vec<Click>,
    ) {
        if self.history.len() == 480 * Self::BLOCKS {
            self.history.drain(..480);
            self.first_pts += 480;
        }
        if self.history.is_empty() {
            self.first_pts = pts;
        }
        self.history.extend_from_slice(block);
        let end = self.first_pts + i64::try_from(self.history.len()).unwrap();
        let offset_ns = i64::try_from(offset.as_nanos()).unwrap();
        loop {
            let capture_ns = device.capture_time_ns(self.next_click * self.period);
            let expected = (capture_ns + offset_ns) as f64 * ENGINE_RATE / 1e9;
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
            let measured = (self.first_pts + i64::try_from(peak).unwrap()) as f64 + shift;
            out.push(Click {
                capture_ns,
                offset,
                expected,
                measured,
            });
        }
    }
}

/// A plan change at a time from the first block: `(seconds, key,
/// offset)`.
type Change = (f64, u64, Duration);

#[derive(Debug)]
struct Outcome {
    /// Clicks per device, in the order of the scenario.
    clicks: Vec<Vec<Click>>,
    /// Clicks found in the recorded track (the Master bus feeds track 1)
    /// when the scenario has a single device: `(capture_ns, offset,
    /// expected, measured)` with the sample index from the tap frames'
    /// own pts.
    recorded: Vec<Click>,
    metrics: Vec<SourceMetrics>,
    pts_continuous: bool,
    armed_blocks: u64,
    allocations: u64,
    first_allocation: String,
}

struct Attached {
    stream: FakeStream,
    sim: SimDevice,
    finder: ClickFinder,
}

#[allow(clippy::too_many_lines)]
fn simulate(devices: &[Device], seconds: u64, changes: &[Change]) -> Outcome {
    let backend = FakeDeviceBackend::new();
    for device in devices {
        backend.add_endpoint(
            device.endpoint,
            device.endpoint,
            AudioFlow::Capture,
            default_format(device.rate, 2),
        );
    }
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(START_NS)).unwrap();
    let (engine, mut driver): (AudioEngine, ManualDriver) = AudioEngine::manual(
        &AudioEngineConfig::default(),
        Arc::new(backend.clone()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .unwrap();
    let mut plan = MixPlan {
        sources: devices.iter().map(Device::plan).collect(),
        graph: None,
        effects: None,
    };
    engine.apply(plan.clone()).unwrap();
    let tap = (devices.len() == 1).then(|| {
        engine
            .open_tap(
                TapId::Track(AudioTrackId::from_raw(1)),
                TapConfig {
                    queue_blocks: 1_000,
                },
            )
            .unwrap()
    });
    let mut recorded_finder = ClickFinder::new(u64::from(devices[0].rate));
    let mut recorded = Vec::new();
    let mut offsets: Vec<Duration> = devices.iter().map(|d| d.offset).collect();
    let mut attached: Vec<Option<Attached>> = devices.iter().map(|_| None).collect();
    let mut clicks: Vec<Vec<Click>> = devices.iter().map(|_| Vec::new()).collect();
    let mut pending: Vec<Change> = changes.to_vec();
    let start_ns = clock.now().ticks;
    let first_pts = driver.next_pts();
    let mut expected_pts = first_pts;
    let mut pts_continuous = true;
    let mut armed_blocks = 0_u64;
    let mut warm_until: Option<i64> = None;
    let mut block = vec![0.0_f32; 480];
    let end_ns = start_ns + i64::try_from(seconds).unwrap() * SECOND_NS;
    let mut iteration = 0_u64;

    while clock.now().ticks < end_ns {
        iteration += 1;
        clock.advance(STEP);
        let now = clock.now().ticks;
        let at_s = (now - start_ns) as f64 / 1e9;

        // Plan changes, from the application, on the control side.
        while let Some(&(when, key, offset)) = pending.first() {
            if at_s < when {
                break;
            }
            pending.remove(0);
            let index = devices.iter().position(|d| d.key == key).unwrap();
            offsets[index] = offset;
            plan.sources[index].sync_offset = offset;
            engine.apply(plan.clone()).unwrap();
        }

        // Control thread: open the streams, attach the simulated devices.
        if iteration % 20 == 1 || attached.iter().any(Option::is_none) {
            driver.control_tick();
        }
        for stream in backend.running_streams() {
            let Some(index) = devices
                .iter()
                .position(|d| d.endpoint == stream.endpoint().as_str())
            else {
                continue;
            };
            if attached[index].is_some() {
                continue;
            }
            let device = devices[index];
            let format = stream.format();
            let sim = SimDevice::new(
                format.sample_rate,
                format.channels,
                format.sample_rate / 100,
                now,
                10.0,
                0.0,
            )
            .with_drift_ppm(device.ppm)
            .with_jitter(JITTER_NS, device.seed)
            .with_clicks(u64::from(format.sample_rate), 0.5);
            attached[index] = Some(Attached {
                stream,
                sim,
                finder: ClickFinder::new(u64::from(format.sample_rate)),
            });
        }
        if warm_until.is_none() && attached.iter().all(Option::is_some) {
            warm_until = Some(now + SECOND_NS);
        }

        // Device threads.
        for entry in attached.iter_mut().flatten() {
            while entry.sim.next_ready_ns() <= now {
                entry.stream.push(entry.sim.next_packet(PacketFlags::NONE));
            }
        }

        // Mixer thread, armed once warm, and the measurement.
        let measure = warm_until.is_some_and(|until| now >= until);
        while driver.next_deadline_ns() <= now {
            arm(measure);
            let pts = driver.run_block();
            arm(false);
            if measure {
                armed_blocks += 1;
            }
            pts_continuous &= pts == expected_pts;
            expected_pts = pts + 480;
            for (index, device) in devices.iter().enumerate() {
                let Some(entry) = &mut attached[index] else {
                    continue;
                };
                let Some(output) = driver.source_output(SourceKey(device.key)) else {
                    continue;
                };
                block.copy_from_slice(&output[0]);
                entry
                    .finder
                    .push(pts, &block, &entry.sim, offsets[index], &mut clicks[index]);
            }
        }

        // Tap thread: what a recording of track 1 gets.
        driver.pump_taps();
        if let (Some(tap), Some(entry)) = (&tap, &attached[0]) {
            for frame in tap.frames.try_iter() {
                let (pts, left) = left_channel(&frame);
                recorded_finder.push(pts, &left, &entry.sim, offsets[0], &mut recorded);
            }
        }
    }
    let all = engine.metrics().sources;
    let metrics = devices
        .iter()
        .map(|d| {
            all.iter()
                .find(|s| s.key == SourceKey(d.key))
                .cloned()
                .unwrap()
        })
        .collect();
    engine.shutdown();
    Outcome {
        clicks,
        recorded,
        metrics,
        pts_continuous,
        armed_blocks,
        allocations: ALLOCATIONS.load(Ordering::Relaxed),
        first_allocation: FIRST_SEEN.lock().unwrap().clone().unwrap_or_default(),
    }
}

/// The 48 kHz sample index of a tap frame's first sample, and its left
/// channel.
fn left_channel(frame: &CapturedAudioFrame) -> (i64, Vec<f32>) {
    let audio = &frame.frame;
    assert_eq!(audio.format, SampleFormat::F32Interleaved);
    assert_eq!(audio.sample_rate, 48_000);
    let pts = sample_containing(audio.pts).unwrap();
    let channels = usize::from(audio.layout.channel_count());
    let left = audio
        .data
        .chunks_exact(4 * channels)
        .map(|frame| f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]))
        .collect();
    (pts, left)
}

/// Clicks captured from `from_s` seconds after the first one, and their
/// worst and mean error, in samples.
fn settled(clicks: &[Click], from_s: f64) -> (Vec<Click>, f64, f64) {
    let first_ns = clicks[0].capture_ns;
    let kept: Vec<Click> = clicks
        .iter()
        .copied()
        .filter(|c| (c.capture_ns - first_ns) as f64 / 1e9 >= from_s)
        .collect();
    let worst = kept.iter().map(|c| c.error().abs()).fold(0.0, f64::max);
    let mean = kept.iter().map(Click::error).sum::<f64>() / kept.len() as f64;
    (kept, worst, mean)
}

fn offset_samples(offset: Duration) -> f64 {
    offset.as_secs_f64() * ENGINE_RATE
}

fn assert_real_time(outcome: &Outcome) {
    assert!(outcome.armed_blocks > 1_000, "{}", outcome.armed_blocks);
    assert_eq!(
        outcome.allocations, 0,
        "allocations on the real-time path; the first {}",
        outcome.first_allocation
    );
}

// ---------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------

/// Four drifting devices at three rates, with offsets of 0, 120 ms,
/// 250 ms and the longest allowed: from 10 s on, every click comes out
/// its offset after its capture time to within ADR-0020's 1 ms bound, and
/// no source resyncs, runs dry or overruns its ring.
#[test]
fn each_offset_places_its_clicks_that_many_samples_after_their_capture() {
    let devices = [
        Device {
            key: 1,
            endpoint: "none",
            rate: 44_100,
            ppm: 1_000.0,
            seed: 11,
            offset: Duration::ZERO,
        },
        Device {
            key: 2,
            endpoint: "camera",
            rate: 44_100,
            ppm: -1_000.0,
            seed: 12,
            offset: Duration::from_millis(120),
        },
        Device {
            key: 3,
            endpoint: "card",
            rate: 96_000,
            ppm: 300.0,
            seed: 13,
            offset: Duration::from_millis(250),
        },
        Device {
            key: 4,
            endpoint: "longest",
            rate: 48_000,
            ppm: -500.0,
            seed: 14,
            offset: MixPlan::MAX_SYNC_OFFSET,
        },
    ];
    let outcome = simulate(&devices, 120, &[]);
    assert!(outcome.pts_continuous);
    for ((device, clicks), metrics) in devices.iter().zip(&outcome.clicks).zip(&outcome.metrics) {
        let (kept, worst, mean) = settled(clicks, CONVERGENCE_S);
        println!(
            "{} Hz {:+} ppm, offset {:?} ({} samples): {} clicks from 10 s, error worst \
             {worst:.3} samples ({:.1} us), mean {mean:+.3}",
            device.rate,
            device.ppm,
            device.offset,
            offset_samples(device.offset),
            kept.len(),
            worst / ENGINE_RATE * 1e6,
        );
        assert!(kept.len() >= 105, "{device:?}: {} clicks", kept.len());
        for click in &kept {
            assert!(
                click.error().abs() <= MAX_ERROR_SAMPLES,
                "{device:?}: {click:?}"
            );
            // The offset itself is exact on the 48 kHz grid.
            assert!(
                (click.expected
                    - click.capture_ns as f64 * ENGINE_RATE / 1e9
                    - offset_samples(device.offset))
                .abs()
                    < 1e-6
            );
        }
        assert_eq!(metrics.resyncs, 0, "{device:?}: {metrics:?}");
        assert_eq!(metrics.underrun_blocks, 0, "{device:?}: {metrics:?}");
        assert_eq!(metrics.overrun_frames, 0, "{device:?}: {metrics:?}");
        assert_eq!(metrics.gap_frames, 0, "{device:?}: {metrics:?}");
    }
    assert_real_time(&outcome);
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

/// A camera whose frames reach the canvas 120 ms after the instant they
/// show, stamped when they arrive: with its microphone offset by the
/// same 120 ms, each click lands in the 60 fps slot of the frame that
/// shows it, to within the audio error plus half a frame; without the
/// offset it is 5760 samples early.
#[test]
fn a_late_camera_lines_up_with_its_microphone_delayed_by_the_same_time() {
    const LATE: Duration = Duration::from_millis(120);
    let devices = [
        Device {
            key: 1,
            endpoint: "microphone",
            rate: 48_000,
            ppm: 1_000.0,
            seed: 21,
            offset: LATE,
        },
        Device {
            key: 2,
            endpoint: "undelayed",
            rate: 48_000,
            ppm: 1_000.0,
            seed: 22,
            offset: Duration::ZERO,
        },
    ];
    let outcome = simulate(&devices, 90, &[]);
    let late_ns = i64::try_from(LATE.as_nanos()).unwrap();
    let half_frame = ENGINE_RATE / 120.0;
    for (device, clicks) in devices.iter().zip(&outcome.clicks) {
        let mut pacer = CanvasPacer::new(PacingConfig {
            rate: FrameRate::FPS_60,
            repeat_after: None,
            mode: PacingMode::NewestInSlot,
        });
        let mut decisions = Vec::new();
        for click in clicks {
            // The frame showing the clap, stamped when it arrived.
            pacer.on_frame(
                video_frame(Timestamp::from_nanos(click.capture_ns + late_ns)),
                &mut decisions,
            );
        }
        pacer.finish(&mut decisions);
        assert_eq!(decisions.len(), clicks.len());
        let first_ns = clicks[0].capture_ns;
        let mut worst = 0.0_f64;
        let mut mean = 0.0_f64;
        let mut counted = 0_u32;
        for (click, decision) in clicks.iter().zip(&decisions) {
            let Paced::New { pts, .. } = decision else {
                panic!("unexpected repeat");
            };
            if ((click.capture_ns - first_ns) as f64 / 1e9) < CONVERGENCE_S {
                continue;
            }
            let slot = sample_containing(*pts).unwrap() as f64;
            let av = click.measured - slot;
            worst = worst.max(av.abs());
            mean += av;
            counted += 1;
            if device.offset == LATE {
                assert!(
                    av.abs() <= MAX_ERROR_SAMPLES + half_frame + 1.0,
                    "{click:?}: {av}"
                );
            } else {
                // Early by the camera's lateness, give or take the same.
                assert!(
                    (av + offset_samples(LATE)).abs() <= MAX_ERROR_SAMPLES + half_frame + 1.0,
                    "{click:?}: {av}"
                );
            }
        }
        mean /= f64::from(counted);
        println!(
            "camera 120 ms late, microphone offset {:?}: {counted} clicks from 10 s, distance to \
             the frame's 60 fps slot worst {worst:.1} samples, mean {mean:+.1} (half a frame is \
             {half_frame:.0})",
            device.offset
        );
        assert!(counted >= 75);
    }
    assert_real_time(&outcome);
}

/// The offset of a running source changes from 0 to 200 ms, to 205 ms (a
/// step smaller than the resync threshold, which the controller must not
/// slew through) and back to 0, each change 0.3 s before a click: the
/// clicks of the source and of the recorded track (placed by the tap
/// frames' own pts) move by exactly those offsets from that first click
/// on, with no resync, underrun or allocation on the mixer thread, and
/// the block pts never jump. A controller slewing towards the new
/// position at its 1 s time constant would still be about 210 samples
/// off at that click after the 5 ms step.
#[test]
fn changing_the_offset_of_a_running_source_moves_its_clicks_at_once() {
    let device = Device {
        key: 1,
        endpoint: "microphone",
        rate: 44_100,
        ppm: 700.0,
        seed: 31,
        offset: Duration::ZERO,
    };
    let changes = [
        (30.7, 1, Duration::from_millis(200)),
        (50.7, 1, Duration::from_millis(205)),
        (70.7, 1, Duration::ZERO),
    ];
    let outcome = simulate(&[device], 90, &changes);
    assert!(outcome.pts_continuous);
    for (name, clicks) in [
        ("source", &outcome.clicks[0]),
        ("recorded track", &outcome.recorded),
    ] {
        assert!(clicks.len() >= 85, "{name}: {} clicks", clicks.len());
        for (index, &(at_s, _, offset)) in [(0.0, 1, Duration::ZERO)]
            .iter()
            .chain(&changes)
            .enumerate()
        {
            let until_s = changes.get(index).map_or(f64::MAX, |c| c.0);
            let phase: Vec<Click> = clicks
                .iter()
                .copied()
                .filter(|c| {
                    let s = since_start_s(c.capture_ns);
                    s >= at_s.max(CONVERGENCE_S) && s < until_s && c.offset == offset
                })
                .collect();
            let worst = phase.iter().map(|c| c.error().abs()).fold(0.0, f64::max);
            let first = phase[0];
            let after = since_start_s(first.capture_ns) - at_s;
            println!(
                "{name}, offset {offset:?} from {at_s} s: {} clicks, the first {after:.3} s after \
                 the change {:+.3} samples off, worst {worst:.3}",
                phase.len(),
                first.error()
            );
            assert!(phase.len() >= 15, "{name} {offset:?}: {}", phase.len());
            if index > 0 {
                assert!(
                    after < 0.5,
                    "{name} {offset:?}: first click {after} s after"
                );
            }
            for click in &phase {
                assert!(
                    click.error().abs() <= MAX_ERROR_SAMPLES,
                    "{name}: {click:?}"
                );
            }
        }
    }
    let metrics = &outcome.metrics[0];
    assert_eq!(metrics.resyncs, 0, "{metrics:?}");
    assert_eq!(metrics.underrun_blocks, 0, "{metrics:?}");
    assert_eq!(metrics.overrun_frames, 0, "{metrics:?}");
    assert_real_time(&outcome);
}

/// Seconds from the start of a simulation to `ns` on the media clock.
fn since_start_s(ns: i64) -> f64 {
    (ns - START_NS) as f64 / 1e9
}

/// A plan with an offset beyond the longest allowed is refused before it
/// reaches the engine.
#[test]
fn an_offset_beyond_the_longest_is_refused() {
    let mut plan = MixPlan::desktop_audio();
    plan.sources[0].sync_offset = MixPlan::MAX_SYNC_OFFSET + Duration::from_millis(1);
    assert!(plan.validate().is_err());
}
