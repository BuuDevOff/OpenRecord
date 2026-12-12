//! Live WASAPI loopback of the default render endpoint through the real
//! audio engine (ADR-0019).
//!
//! Opens only the default *render* endpoint, in shared-mode loopback: no
//! microphone is opened, no audio is played, no device setting changes.
//! Samples reach the engine's master tap and are dropped; nothing is
//! written anywhere. If nothing is rendering, WASAPI delivers no
//! packets and the test says so instead of failing.
//!
//! It reports the stream format, the packet interval seen by the sink
//! (the device callback period), the capture-to-callback latency, the
//! glitch counters, and the number of heap allocations made on the
//! device thread (from its first packet) and on the mixer thread (from
//! its promotion) while the stream ran. It needs an optimized build:
//!
//! ```text
//! cargo test --release -p openrecord-tests --test wasapi_loopback_live -- --ignored --nocapture
//! ```
//!
//! `OPENRECORD_AUDIO_LIVE_SECS` sets the duration (5 s by default).

#![cfg(windows)]
#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioInputSink, AudioStreamHandle, EndpointSelector,
    InputPacket, PendingAudioStream, RealtimeClass, RealtimeGuard, RealtimeThreads, StreamEnd,
    StreamFormat,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MeterReading, MeterTarget, MixPlan, TapConfig, TapId,
};
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
use openrecord_media_core::{MediaClock, SystemMediaClock};

// ---------------------------------------------------------------------------
// Counting allocator, armed per thread.
// ---------------------------------------------------------------------------

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static DEALLOCATIONS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Const-initialised, no destructor: reading it never allocates.
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn armed() -> bool {
    ARMED.try_with(Cell::get).unwrap_or(false)
}

fn arm(on: bool) {
    let _ = ARMED.try_with(|armed| armed.set(on));
}

// SAFETY: every method forwards to the system allocator with the same
// arguments; counting only touches atomics and a const thread-local.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if armed() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `ptr` came from `System` with `layout`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

// ---------------------------------------------------------------------------
// Instrumentation around the real backend.
// ---------------------------------------------------------------------------

/// Packets recorded per run, preallocated.
const MAX_PACKETS: usize = 100_000;

/// What the device thread saw, written without locks or allocation.
#[derive(Debug)]
struct PacketLog {
    count: AtomicUsize,
    arrival_ns: Box<[AtomicI64]>,
    latency_ns: Box<[AtomicI64]>,
}

impl PacketLog {
    fn new() -> Self {
        Self {
            count: AtomicUsize::new(0),
            arrival_ns: (0..MAX_PACKETS).map(|_| AtomicI64::new(0)).collect(),
            latency_ns: (0..MAX_PACKETS).map(|_| AtomicI64::new(0)).collect(),
        }
    }

    fn values(column: &[AtomicI64], count: usize) -> Vec<i64> {
        column[..count.min(MAX_PACKETS)]
            .iter()
            .map(|v| v.load(Ordering::Relaxed))
            .collect()
    }
}

/// Forwards to the engine's sink, timestamps each packet, and arms the
/// counting allocator on the device thread from the first packet.
struct MeasuringSink {
    inner: Box<dyn AudioInputSink>,
    clock: Arc<dyn MediaClock>,
    log: Arc<PacketLog>,
}

impl std::fmt::Debug for MeasuringSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeasuringSink").finish_non_exhaustive()
    }
}

impl AudioInputSink for MeasuringSink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        arm(true);
        let now = self.clock.now().ticks;
        let index = self.log.count.fetch_add(1, Ordering::Relaxed);
        if index < MAX_PACKETS {
            self.log.arrival_ns[index].store(now, Ordering::Relaxed);
            self.log.latency_ns[index].store(now - packet.capture_time_ns, Ordering::Relaxed);
        }
        self.inner.on_packet(packet);
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.inner.on_stream_end(end);
        // Disarmed before the device thread tears down.
        arm(false);
    }
}

#[derive(Debug)]
struct MeasuringPending {
    inner: Box<dyn PendingAudioStream>,
    clock: Arc<dyn MediaClock>,
    log: Arc<PacketLog>,
}

impl PendingAudioStream for MeasuringPending {
    fn format(&self) -> &StreamFormat {
        self.inner.format()
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let sink = MeasuringSink {
            inner: sink,
            clock: self.clock,
            log: self.log,
        };
        self.inner.start(Box::new(sink))
    }
}

/// The WASAPI backend, loopback only: capture endpoints are refused so
/// no microphone can be opened by this test.
#[derive(Debug)]
struct LoopbackOnly {
    inner: WasapiBackend,
    clock: Arc<dyn MediaClock>,
    log: Arc<PacketLog>,
}

impl AudioDeviceBackend for LoopbackOnly {
    fn backend_id(&self) -> &'static str {
        "wasapi-loopback-only"
    }

    fn enumerate(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        self.inner.enumerate()
    }

    fn open_loopback(
        &self,
        render: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Ok(Box::new(MeasuringPending {
            inner: self.inner.open_loopback(render)?,
            clock: Arc::clone(&self.clock),
            log: Arc::clone(&self.log),
        }))
    }

    fn open_capture(
        &self,
        _capture: &AudioEndpointId,
    ) -> Result<Box<dyn PendingAudioStream>, AudioDeviceError> {
        Err(AudioDeviceError::Unsupported(
            "capture endpoints are never opened by this test".into(),
        ))
    }

    fn subscribe(
        &self,
        events: Sender<AudioDeviceEvent>,
    ) -> Result<Box<dyn AudioDeviceSubscription>, AudioDeviceError> {
        self.inner.subscribe(events)
    }
}

/// MMCSS, plus arming the counting allocator on the promoted thread (the
/// mixer) until the guard drops.
#[derive(Debug)]
struct ArmingRealtime {
    armed_threads: AtomicU64,
}

#[derive(Debug)]
struct ArmingGuard {
    _inner: Box<dyn RealtimeGuard>,
}

impl RealtimeGuard for ArmingGuard {}

impl Drop for ArmingGuard {
    fn drop(&mut self) {
        arm(false);
    }
}

impl RealtimeThreads for ArmingRealtime {
    fn promote_current_thread(&self, class: RealtimeClass) -> Option<Box<dyn RealtimeGuard>> {
        let inner = MmcssThreads.promote_current_thread(class)?;
        // Allocated before arming: only the thread's own work is counted.
        let guard: Box<dyn RealtimeGuard> = Box::new(ArmingGuard { _inner: inner });
        self.armed_threads.fetch_add(1, Ordering::Relaxed);
        arm(true);
        Some(guard)
    }
}

// ---------------------------------------------------------------------------
// The test.
// ---------------------------------------------------------------------------

fn percentile(sorted: &[i64], p: f64) -> i64 {
    if sorted.is_empty() {
        return 0;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[index]
}

fn ms(ns: i64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let ms = ns as f64 / 1e6;
    format!("{ms:.2} ms")
}

fn summary(label: &str, mut values: Vec<i64>) {
    if values.is_empty() {
        println!("{label}: no samples");
        return;
    }
    values.sort_unstable();
    #[allow(clippy::cast_possible_wrap)]
    let mean = values.iter().sum::<i64>() / values.len() as i64;
    println!(
        "{label}: n={} mean={} p50={} p99={} max={}",
        values.len(),
        ms(mean),
        ms(percentile(&values, 0.5)),
        ms(percentile(&values, 0.99)),
        ms(*values.last().unwrap_or(&0)),
    );
}

#[test]
#[ignore = "needs a Windows audio endpoint; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn loopback_of_the_default_output_through_the_engine() {
    let seconds: u64 = std::env::var("OPENRECORD_AUDIO_LIVE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let log = Arc::new(PacketLog::new());
    let realtime = Arc::new(ArmingRealtime {
        armed_threads: AtomicU64::new(0),
    });
    let backend = Arc::new(LoopbackOnly {
        inner: WasapiBackend::new(Arc::clone(&clock), Arc::new(MmcssThreads)),
        clock: Arc::clone(&clock),
        log: Arc::clone(&log),
    });

    let default = match backend.resolve(&EndpointSelector::Default(
        openrecord_application::ports::audio::AudioFlow::Render,
    )) {
        Ok(default) => default,
        Err(error) => {
            println!("no default render endpoint ({error}): nothing to measure");
            return;
        }
    };
    println!(
        "default render endpoint device format (property hint): {:?}",
        default.info.device_format
    );

    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::clone(&backend) as Arc<dyn AudioDeviceBackend>,
        Arc::clone(&clock),
        Arc::clone(&realtime) as Arc<dyn RealtimeThreads>,
    )
    .unwrap();
    engine.apply(MixPlan::desktop_audio()).unwrap();
    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    let meters = engine.meters();
    let mut readings: Vec<MeterReading> = Vec::new();

    // Run, dropping every tap frame as it arrives.
    let started = Instant::now();
    let mut tap_frames = 0_u64;
    let mut peak_dbfs = f32::NEG_INFINITY;
    while started.elapsed() < Duration::from_secs(seconds) {
        tap_frames += tap.frames.try_iter().count() as u64;
        meters.read(&mut readings);
        for reading in &readings {
            if reading.target == MeterTarget::Master {
                peak_dbfs = peak_dbfs.max(reading.peak_dbfs[0].max(reading.peak_dbfs[1]));
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let metrics = engine.metrics();
    engine.shutdown();
    tap_frames += tap.frames.try_iter().count() as u64;
    drop(tap);

    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    let deallocations = DEALLOCATIONS.load(Ordering::Relaxed);
    let source = metrics.sources.first().expect("desktop audio source");
    let format = source.format;
    println!("source status: {:?}", source.status);
    if let Some(format) = format {
        println!(
            "mix format (passed to Initialize): {} Hz, {} channels, mask {:#x}, {:?}",
            format.sample_rate, format.channels, format.channel_mask, format.encoding
        );
        println!(
            "buffer: {} frames ({}), device period: {:?}",
            format.buffer_frames,
            ms(i64::from(format.buffer_frames) * 1_000_000_000 / i64::from(format.sample_rate)),
            format.device_period
        );
    }
    let device = source.device;
    println!(
        "device thread: realtime={} packets={} frames={} discontinuities={} silent={} \
         timestamp_errors={} wait_timeouts={} split={}",
        device.realtime,
        device.packets,
        device.frames,
        device.discontinuities,
        device.silent_packets,
        device.timestamp_errors,
        device.wait_timeouts,
        device.split_packets
    );
    println!(
        "engine source: packets={} overrun_frames={} underrun_blocks={} idle_blocks={} \
         idle_resumes={} gap_frames={} resyncs={} reopens={}",
        source.packets,
        source.overrun_frames,
        source.underrun_blocks,
        source.idle_blocks,
        source.idle_resumes,
        source.gap_frames,
        source.resyncs,
        source.reopens
    );
    println!(
        "mixer: realtime={} blocks={} late_blocks={} max_late={} | tap frames={} | \
         master peak={peak_dbfs:.1} dBFS",
        metrics.mixer.realtime,
        metrics.mixer.blocks,
        metrics.mixer.late_blocks,
        ms(i64::try_from(metrics.mixer.max_late_us).unwrap_or(i64::MAX) * 1_000),
        tap_frames
    );

    let count = log.count.load(Ordering::Relaxed);
    let arrivals = PacketLog::values(&log.arrival_ns, count);
    let intervals: Vec<i64> = arrivals.windows(2).skip(5).map(|w| w[1] - w[0]).collect();
    summary("packet interval at the sink (callback period)", intervals);
    summary(
        "capture-to-callback latency",
        PacketLog::values(&log.latency_ns, count)
            .into_iter()
            .skip(5)
            .collect(),
    );
    println!(
        "allocations after warm-up (device thread from its first packet, {} mixer thread(s) \
         from promotion): {allocations} allocations, {deallocations} deallocations",
        realtime.armed_threads.load(Ordering::Relaxed)
    );

    if device.packets == 0 {
        println!("no packets: nothing was rendering");
        return;
    }
    assert_eq!(allocations, 0, "allocations on the real-time threads");
    assert_eq!(deallocations, 0, "deallocations on the real-time threads");
    assert_eq!(source.overrun_frames, 0);

    // The QPC-to-media-clock mapping places packets on the block
    // timeline: the blocks the source filled must match the frames the
    // device delivered (a wrong mapping would leave every block idle).
    let format = format.expect("stream format");
    let expected = device.frames * 48_000 / u64::from(format.sample_rate) / 480;
    let rendered = metrics.mixer.blocks.saturating_sub(source.idle_blocks);
    println!(
        "blocks with source audio: {rendered} (expected about {expected} from the device frames)"
    );
    let tolerance = (expected / 20).max(10);
    assert!(
        rendered.abs_diff(expected) <= tolerance,
        "blocks {rendered} vs device frames {expected}: timestamps not aligned"
    );
}
