//! Live drift of the default render endpoint's loopback stream against
//! the media clock (QPC), through the real audio engine (ADR-0020).
//!
//! Opens only the default *render* endpoint, in shared-mode loopback: no
//! microphone is opened, nothing is played, no device setting changes.
//! Every sample is dropped; only each packet's device position, capture
//! time and flags are kept, in memory, for the statistics below. No
//! endpoint name is printed.
//!
//! WASAPI loopback delivers packets only while something renders. The
//! test is passive: it measures whatever the machine is playing and, if
//! that covers less than 50 s, prints "not measurable: nothing was
//! rendering" instead of a number.
//!
//! It prints:
//!
//! - the drift of the device clock against QPC, from an offline
//!   least-squares fit of capture time on device position (one slope,
//!   one intercept per contiguous segment), with its residual, and the
//!   slope of each third of the run;
//! - the engine's own estimate and the phase error it steered, sampled
//!   every 50 ms;
//! - resyncs, idle gaps and packet coverage.
//!
//! ```text
//! cargo test --release -p openrecord-tests --test wasapi_drift_live -- --ignored --nocapture
//! ```
//!
//! `OPENRECORD_AUDIO_LIVE_SECS` sets the duration (60 s by default).

#![cfg(windows)]

use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioDeviceError, AudioDeviceEvent, AudioDeviceSubscription,
    AudioEndpointId, AudioEndpointInfo, AudioFlow, AudioInputSink, AudioStreamHandle,
    EndpointSelector, InputPacket, PacketFlags, PendingAudioStream, RealtimeThreads, StreamEnd,
    StreamFormat,
};
use openrecord_application::ports::audio_engine::{AudioEnginePort, MixPlan};
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_audio_devices::wasapi::{MmcssThreads, WasapiBackend};
use openrecord_media_core::{MediaClock, SystemMediaClock};

/// Packets recorded per run, preallocated (over 30 minutes at 10 ms).
const MAX_PACKETS: usize = 200_000;

/// Least packet coverage, in seconds, for a drift figure.
const MIN_COVERAGE_S: f64 = 50.0;

/// Segments shorter than this are left out of the fit.
const MIN_SEGMENT_S: f64 = 1.0;

/// What the device thread saw, written without locks or allocation.
#[derive(Debug)]
struct PacketLog {
    count: AtomicUsize,
    position: Box<[AtomicU64]>,
    capture_ns: Box<[AtomicI64]>,
    frames: Box<[AtomicU32]>,
    flags: Box<[AtomicU32]>,
}

#[derive(Debug, Clone, Copy)]
struct Packet {
    position: u64,
    capture_ns: i64,
    frames: u32,
    flags: PacketFlags,
}

impl PacketLog {
    fn new() -> Self {
        Self {
            count: AtomicUsize::new(0),
            position: (0..MAX_PACKETS).map(|_| AtomicU64::new(0)).collect(),
            capture_ns: (0..MAX_PACKETS).map(|_| AtomicI64::new(0)).collect(),
            frames: (0..MAX_PACKETS).map(|_| AtomicU32::new(0)).collect(),
            flags: (0..MAX_PACKETS).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    fn record(&self, packet: &InputPacket<'_>) {
        let index = self.count.fetch_add(1, Ordering::Relaxed);
        if index < MAX_PACKETS {
            self.position[index].store(packet.device_position, Ordering::Relaxed);
            self.capture_ns[index].store(packet.capture_time_ns, Ordering::Relaxed);
            self.frames[index].store(packet.frames, Ordering::Relaxed);
            self.flags[index].store(packet.flags.bits(), Ordering::Relaxed);
        }
    }

    fn packets(&self) -> Vec<Packet> {
        let count = self.count.load(Ordering::Relaxed).min(MAX_PACKETS);
        (0..count)
            .map(|i| Packet {
                position: self.position[i].load(Ordering::Relaxed),
                capture_ns: self.capture_ns[i].load(Ordering::Relaxed),
                frames: self.frames[i].load(Ordering::Relaxed),
                flags: PacketFlags::from_bits_truncate(self.flags[i].load(Ordering::Relaxed)),
            })
            .collect()
    }
}

/// Records each packet's timing, then forwards it to the engine. The
/// samples are never read here.
struct RecordingSink {
    inner: Box<dyn AudioInputSink>,
    log: Arc<PacketLog>,
}

impl std::fmt::Debug for RecordingSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingSink").finish_non_exhaustive()
    }
}

impl AudioInputSink for RecordingSink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        self.log.record(&packet);
        self.inner.on_packet(packet);
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.inner.on_stream_end(end);
    }
}

#[derive(Debug)]
struct RecordingPending {
    inner: Box<dyn PendingAudioStream>,
    log: Arc<PacketLog>,
}

impl PendingAudioStream for RecordingPending {
    fn format(&self) -> &StreamFormat {
        self.inner.format()
    }

    fn start(
        self: Box<Self>,
        sink: Box<dyn AudioInputSink>,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioDeviceError> {
        let sink = RecordingSink {
            inner: sink,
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
        Ok(Box::new(RecordingPending {
            inner: self.inner.open_loopback(render)?,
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

/// A run of packets whose positions follow each other.
#[derive(Debug, Clone)]
struct Segment {
    /// (device position, capture time) of each packet, relative to the
    /// segment's first packet.
    points: Vec<(f64, f64)>,
    first_ns: i64,
    last_ns: i64,
    frames: u64,
}

/// Split the log where the position jumps, a packet is flagged as a
/// discontinuity, or the timestamp is invalid (left out).
fn segments(packets: &[Packet]) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut origin = (0_u64, 0_i64);
    let mut expected = None;
    for packet in packets {
        if packet.flags.contains(PacketFlags::TIMESTAMP_ERROR) {
            expected = None;
            continue;
        }
        let continues =
            expected == Some(packet.position) && !packet.flags.contains(PacketFlags::DISCONTINUITY);
        if !continues {
            origin = (packet.position, packet.capture_ns);
            out.push(Segment {
                points: Vec::new(),
                first_ns: packet.capture_ns,
                last_ns: packet.capture_ns,
                frames: 0,
            });
        }
        let segment = out.last_mut().expect("a segment");
        #[allow(clippy::cast_precision_loss)]
        segment.points.push((
            (packet.position - origin.0) as f64,
            (packet.capture_ns - origin.1) as f64,
        ));
        segment.frames += u64::from(packet.frames);
        segment.last_ns = packet.capture_ns;
        expected = Some(packet.position + u64::from(packet.frames));
    }
    out
}

/// Common slope (ns per frame) of the segments, each with its own
/// intercept, and the RMS residual in ns.
fn fit(segments: &[&Segment]) -> Option<(f64, f64, usize)> {
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    let mut n = 0;
    let mut means = Vec::with_capacity(segments.len());
    for segment in segments {
        #[allow(clippy::cast_precision_loss)]
        let count = segment.points.len() as f64;
        let x_mean = segment.points.iter().map(|p| p.0).sum::<f64>() / count;
        let y_mean = segment.points.iter().map(|p| p.1).sum::<f64>() / count;
        for &(x, y) in &segment.points {
            sxx += (x - x_mean) * (x - x_mean);
            sxy += (x - x_mean) * (y - y_mean);
        }
        n += segment.points.len();
        means.push((x_mean, y_mean));
    }
    if sxx <= 0.0 {
        return None;
    }
    let slope = sxy / sxx;
    let mut rss = 0.0;
    for (segment, (x_mean, y_mean)) in segments.iter().zip(&means) {
        for &(x, y) in &segment.points {
            let residual = y - (y_mean + (x - x_mean) * slope);
            rss += residual * residual;
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let rms = (rss / n as f64).sqrt();
    Some((slope, rms, n))
}

fn ppm(slope_ns_per_frame: f64, nominal: f64) -> f64 {
    (1e9 / slope_ns_per_frame / nominal - 1.0) * 1e6
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    at_s: f64,
    drift_ppm: Option<f64>,
    phase_error_us: f64,
    correction_ppm: f64,
}

fn describe(values: &[f64]) -> String {
    if values.is_empty() {
        return "no samples".to_owned();
    }
    #[allow(clippy::cast_precision_loss)]
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let rms = (values.iter().map(|v| v * v).sum::<f64>() / n).sqrt();
    let max = values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    format!(
        "n={} mean={mean:+.2} rms={rms:.2} max|{max:.2}|",
        values.len()
    )
}

#[test]
#[ignore = "needs a Windows render endpoint that is playing; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn loopback_drift_against_qpc() {
    let seconds: u64 = std::env::var("OPENRECORD_AUDIO_LIVE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let log = Arc::new(PacketLog::new());
    let backend = Arc::new(LoopbackOnly {
        inner: WasapiBackend::new(Arc::clone(&clock), Arc::new(MmcssThreads)),
        log: Arc::clone(&log),
    });
    if let Err(error) = backend.resolve(&EndpointSelector::Default(AudioFlow::Render)) {
        println!("no default render endpoint ({error}): not measurable");
        return;
    }

    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::clone(&backend) as Arc<dyn AudioDeviceBackend>,
        Arc::clone(&clock),
        Arc::new(MmcssThreads) as Arc<dyn RealtimeThreads>,
    )
    .unwrap();
    engine.apply(MixPlan::desktop_audio()).unwrap();

    // Sample the engine's own view every 50 ms; samples never leave the
    // engine (no tap is opened).
    let started = Instant::now();
    let mut samples = Vec::with_capacity(usize::try_from(seconds * 20 + 100).unwrap_or(0));
    while started.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(50));
        let metrics = engine.metrics();
        if let Some(source) = metrics.sources.first() {
            samples.push(Sample {
                at_s: started.elapsed().as_secs_f64(),
                drift_ppm: source.sync.drift_ppm,
                phase_error_us: source.sync.phase_error_us,
                correction_ppm: source.sync.correction_ppm,
            });
        }
    }
    let elapsed = started.elapsed().as_secs_f64();
    let metrics = engine.metrics();
    engine.shutdown();

    let source = metrics.sources.first().expect("desktop audio source");
    let Some(format) = source.format else {
        println!("the loopback stream never opened: not measurable");
        return;
    };
    let nominal = f64::from(format.sample_rate);
    println!(
        "loopback stream: {} Hz, {} channels, device period {:?}; run {elapsed:.1} s",
        format.sample_rate, format.channels, format.device_period
    );
    let packets = log.packets();
    let all = segments(&packets);
    let total_frames: u64 = all.iter().map(|s| s.frames).sum();
    #[allow(clippy::cast_precision_loss)]
    let coverage_s = total_frames as f64 / nominal;
    println!(
        "packets: {}, coverage {coverage_s:.1} s of {elapsed:.1} s, {} contiguous segment(s), \
         timestamp errors {}, discontinuities {}, silent packets {}",
        packets.len(),
        all.len(),
        source.device.timestamp_errors,
        source.device.discontinuities,
        source.device.silent_packets
    );
    println!(
        "engine: resyncs {}, idle blocks {}, idle resumes {}, underrun blocks {}, gap frames {}, \
         overrun frames {}, clamped blocks {}, timing outliers {}, estimator restarts {}",
        source.resyncs,
        source.idle_blocks,
        source.idle_resumes,
        source.underrun_blocks,
        source.gap_frames,
        source.overrun_frames,
        source.sync.clamped_blocks,
        source.sync.timing_outliers,
        source.sync.estimator_restarts
    );
    if coverage_s < MIN_COVERAGE_S {
        println!(
            "not measurable: nothing was rendering ({coverage_s:.1} s of packets, \
             {MIN_COVERAGE_S} s needed)"
        );
        return;
    }

    #[allow(clippy::cast_precision_loss)]
    let usable: Vec<&Segment> = all
        .iter()
        .filter(|s| s.frames as f64 / nominal >= MIN_SEGMENT_S)
        .collect();
    let Some((slope, residual_ns, points)) = fit(&usable) else {
        println!("not measurable: no segment of {MIN_SEGMENT_S} s or more");
        return;
    };
    #[allow(clippy::cast_precision_loss)]
    let fitted_s: f64 = usable.iter().map(|s| s.frames as f64).sum::<f64>() / nominal;
    println!(
        "drift against QPC (offline fit over {} segment(s), {fitted_s:.1} s, {points} packets): \
         {:+.3} ppm, residual rms {:.1} us",
        usable.len(),
        ppm(slope, nominal),
        residual_ns / 1e3
    );

    // The same fit over each third of the run, by capture time.
    let first_ns = usable.first().map_or(0, |s| s.first_ns);
    let last_ns = usable.last().map_or(0, |s| s.last_ns);
    let third = (last_ns - first_ns) / 3;
    let mut thirds = Vec::new();
    for k in 0..3 {
        let from = first_ns + k * third;
        let to = from + third;
        let pieces: Vec<Segment> = usable
            .iter()
            .map(|s| Segment {
                points: s
                    .points
                    .iter()
                    .copied()
                    .filter(|p| {
                        #[allow(clippy::cast_possible_truncation)]
                        let at = s.first_ns + p.1 as i64;
                        (from..to).contains(&at)
                    })
                    .collect(),
                first_ns: s.first_ns,
                last_ns: s.last_ns,
                frames: 0,
            })
            .filter(|s| s.points.len() >= 10)
            .collect();
        let refs: Vec<&Segment> = pieces.iter().collect();
        if let Some((slope, _, _)) = fit(&refs) {
            thirds.push(format!("{:+.3}", ppm(slope, nominal)));
        }
    }
    println!("drift per third of the run: {} ppm", thirds.join(", "));

    // The engine's view after its first 10 s of data.
    let steady: Vec<&Sample> = samples.iter().filter(|s| s.at_s >= 10.0).collect();
    let errors: Vec<f64> = steady.iter().map(|s| s.phase_error_us).collect();
    let corrections: Vec<f64> = steady.iter().map(|s| s.correction_ppm).collect();
    let last_estimate = samples.iter().rev().find_map(|s| s.drift_ppm);
    // Once the engine's 32 s window is full.
    let estimates: Vec<f64> = samples
        .iter()
        .filter(|s| s.at_s >= 32.0)
        .filter_map(|s| s.drift_ppm)
        .collect();
    let (low, high) = estimates
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
    println!(
        "engine estimate from 32 s: {} min {low:+.3} max {high:+.3} ppm",
        describe(&estimates)
    );
    println!(
        "engine estimate at the end: {} ppm; applied correction (from 10 s): {}; \
         controller phase error in us (from 10 s): {}; fit residual {} us",
        last_estimate.map_or_else(|| "none".to_owned(), |p| format!("{p:+.3}")),
        describe(&corrections),
        describe(&errors),
        source
            .sync
            .fit_residual_us
            .map_or_else(|| "none".to_owned(), |r| format!("{r:.1}"))
    );

    assert_eq!(source.overrun_frames, 0);
    assert!(ppm(slope, nominal).abs() < 2_000.0, "implausible drift");
}
