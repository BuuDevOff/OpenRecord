//! Media pipeline figures: encode and render latency, frame drops, audio
//! underruns and network throughput (`TASK.md` 13.1e).
//!
//! [`MediaMetrics`] is fed from the reports the pipeline already makes:
//! the encode loop's report and the canvas pacer's counters when a
//! recording or a program pipeline stops, the audio engine's counters
//! and the stream destinations' counters each time a sampler reads them.
//! It keeps only sums over sources and destinations: no source key, no
//! destination, no endpoint, no track name, nothing that names a device,
//! a window or an account.
//!
//! Recording a figure is an atomic update. The audio and network samplers
//! keep a small baseline behind a mutex taken once per reading.
//!
//! [`MediaMetrics`] is also the render path's [`RenderMetrics`] (frame
//! time, capture to output, capture to preview), and [`MediaMeterReader`]
//! reads it for the Stats panel as a [`MediaMeters`] (ADR-0240).

mod reader;

pub use reader::{
    AudioEngineReading, LiveEncodeLatency, LiveVideoDrops, MediaMeterReader, StreamReading,
};

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_application::ports::audio_engine::{AudioEngineMetrics, SourceMetrics};
use openrecord_application::ports::capture::VideoCaptureMetricsSnapshot;
use openrecord_application::ports::resources::{
    FrameDrops, LatencyFigures, MediaMeters, MediaSnapshot, RenderMetrics,
};
use openrecord_application::ports::streaming::DestinationStatus;
use openrecord_application::services::canvas_loop::PacingStats;
use openrecord_application::services::encode_loop::{
    EncodeLoopReport, EncodeProgress, LatencyHistogram,
};
use openrecord_application::services::program_output::PipelineReport;
use openrecord_application::services::recording::RecordingReport;
use openrecord_application::services::recording_audio::AudioRecordingReport;

use crate::metrics::{Counter, Histogram, LatencyCounts, LatencySummary, RollingRate, TotalDelta};

/// Window of the network throughput rate.
pub const THROUGHPUT_WINDOW: Duration = Duration::from_secs(5);

/// Frames lost between capture and encoder: dropped at the capture queue,
/// late for a slot already presented (except frames of a slot presented
/// on arrival, discarded by policy), slots left empty, and inputs skipped
/// while the encoder was busy. Superseded frames are policy, not loss
/// (ADR-0050). The desktop's recording log counts the same frames.
#[must_use]
pub fn lost_frames(
    capture: &VideoCaptureMetricsSnapshot,
    pacing: &PacingStats,
    encode: &EncodeLoopReport,
) -> u64 {
    video_drops(capture, pacing, encode.frames_skipped_busy).total()
}

/// The frames of [`lost_frames`], by the stage that lost them, with
/// `encoder_busy` inputs skipped while the encoder was busy. The network
/// stage stays at zero: destinations count their own.
#[must_use]
pub fn video_drops(
    capture: &VideoCaptureMetricsSnapshot,
    pacing: &PacingStats,
    encoder_busy: u64,
) -> FrameDrops {
    FrameDrops {
        capture: capture.frames_dropped,
        canvas: pacing.frames_lost(),
        encoder: encoder_busy,
        network: 0,
    }
}

/// Baselines of the audio engine's running totals.
#[derive(Debug, Default)]
struct AudioBaseline {
    underrun_blocks: TotalDelta,
    overrun_frames: TotalDelta,
    late_blocks: TotalDelta,
    tap_overflow_blocks: TotalDelta,
}

/// Baselines of the destinations' running totals and the byte rate.
#[derive(Debug)]
struct NetworkBaseline {
    bytes_sent: TotalDelta,
    frames_dropped: TotalDelta,
    audio_dropped: TotalDelta,
    rate: RollingRate,
}

impl Default for NetworkBaseline {
    fn default() -> Self {
        Self {
            bytes_sent: TotalDelta::new(),
            frames_dropped: TotalDelta::new(),
            audio_dropped: TotalDelta::new(),
            rate: RollingRate::new(THROUGHPUT_WINDOW),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A sampler that panicked left whole numbers behind: keep using them.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Encode and render latency, frame drops, audio underruns and network
/// throughput, for the life of the app. Share it behind an `Arc`.
#[derive(Debug, Default)]
pub struct MediaMetrics {
    encode_latency: Histogram,
    render_latency: Histogram,
    capture_to_output: Histogram,
    capture_to_preview: Histogram,
    audio_sync: Histogram,
    sound_lag: SoundLag,
    frames_encoded: Counter,
    frames_over_budget: Counter,
    frames_lost_capture: Counter,
    frames_lost_canvas: Counter,
    frames_lost_encoder: Counter,
    audio_underrun_blocks: Counter,
    audio_overrun_frames: Counter,
    audio_late_blocks: Counter,
    audio_tap_overflow_blocks: Counter,
    audio_gate_blocks_dropped: Counter,
    network_bytes_sent: Counter,
    network_frames_dropped: Counter,
    network_audio_dropped: Counter,
    audio: Mutex<AudioBaseline>,
    network: Mutex<NetworkBaseline>,
    /// What the pipelines that stopped had counted (ADR-0369).
    stopped: Mutex<RunningNow>,
}

/// The figures of a [`MediaMetrics`] at one moment. Only numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MediaMetricsSnapshot {
    /// Video encode time, from the start of `feed` to the packet
    /// (ADR-0050).
    pub encode_latency: LatencySummary,
    /// Render time, as given to [`MediaMetrics::record_render_latency`]:
    /// the program canvas's frame time.
    pub render_latency: LatencySummary,
    /// From a frame's capture to the first composed program frame with
    /// it.
    pub capture_to_output: LatencySummary,
    /// From a frame's capture to the preview frame on screen with it.
    pub capture_to_preview: LatencySummary,
    /// Video frames the encoder accepted.
    pub frames_encoded: u64,
    /// Video frames the encoder took longer than a frame to encode.
    pub frames_over_budget: u64,
    /// Video frames lost between capture and encoder ([`lost_frames`]):
    /// the three stages below together.
    pub frames_lost: u64,
    /// Of `frames_lost`: dropped at the capture queue (for the program,
    /// by the program canvas).
    pub frames_lost_capture: u64,
    /// Of `frames_lost`: lost by the canvas pacer.
    pub frames_lost_canvas: u64,
    /// Of `frames_lost`: skipped while the encoder was busy.
    pub frames_lost_encoder: u64,
    /// Blocks an audio capture source had too little data for (filled
    /// with silence), over every source.
    pub audio_underrun_blocks: u64,
    /// Audio frames dropped at a device thread because its ring was full.
    pub audio_overrun_frames: u64,
    /// Blocks the audio mixer produced after their deadline.
    pub audio_late_blocks: u64,
    /// Blocks an audio tap could not take because its ring was full.
    pub audio_tap_overflow_blocks: u64,
    /// Audio blocks a recording dropped because the video's first frame
    /// was too long in coming (not an underrun).
    pub audio_gate_blocks_dropped: u64,
    /// Payload bytes sent to every stream destination.
    pub network_bytes_sent: u64,
    /// Video frames the destinations dropped under congestion.
    pub network_frames_dropped: u64,
    /// Audio packets the destinations dropped under congestion.
    pub network_audio_dropped: u64,
    /// Bytes per second sent over the last [`THROUGHPUT_WINDOW`], over
    /// every destination; `None` until two readings are apart in time.
    pub network_bytes_per_second: Option<f64>,
}

/// The counters so far of the pipelines that run, together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunningNow {
    /// Their encoders'.
    pub encode: EncodeProgress,
    /// Their canvases'.
    pub pacing: PacingStats,
    /// Pictures dropped before the canvas.
    pub capture_dropped: u64,
}

impl RunningNow {
    /// Add the counters of one stage before the encoder.
    pub fn add_counters(&mut self, capture_dropped: u64, pacing: &PacingStats) {
        self.capture_dropped = self.capture_dropped.saturating_add(capture_dropped);
        let sum = &mut self.pacing;
        for (sum, more) in [
            (&mut sum.frames_in, pacing.frames_in),
            (&mut sum.frames_presented, pacing.frames_presented),
            (&mut sum.frames_superseded, pacing.frames_superseded),
            (&mut sum.frames_late, pacing.frames_late),
            (&mut sum.frames_late_same_slot, pacing.frames_late_same_slot),
            (&mut sum.repeats, pacing.repeats),
            (&mut sum.slots_skipped, pacing.slots_skipped),
        ] {
            *sum = sum.saturating_add(more);
        }
    }

    fn add(&mut self, other: &Self) {
        self.encode.merge(&other.encode);
        self.add_counters(other.capture_dropped, &other.pacing);
    }
}

/// What [`MediaMetrics::counts_with`] reads: everything counted since the
/// run began.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunCounts {
    /// Laying out and composing the program's picture.
    pub compose: LatencyCounts,
    /// From a frame's capture to the first composed picture with it.
    pub capture_to_output: LatencyCounts,
    /// From a frame's capture to the first preview picture with it.
    pub capture_to_preview: LatencyCounts,
    /// Between the computer's sound and the picture it goes with, before
    /// the encoders.
    pub audio_sync: LatencyCounts,
    /// The pipelines', stopped and running.
    pub pipelines: RunningNow,
    /// Blocks of sound a source had too little data for.
    pub audio_gap_blocks: u64,
    /// Audio frames dropped at a full buffer.
    pub audio_overrun_frames: u64,
    /// Blocks mixed after their deadline.
    pub audio_late_blocks: u64,
    /// Bytes sent to every stream destination.
    pub bytes_sent: u64,
    /// Video frames those dropped.
    pub stream_frames_dropped: u64,
}

impl MediaMetrics {
    /// Empty figures.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Count one render (a frame drawn or converted).
    pub fn record_render_latency(&self, latency: Duration) {
        self.render_latency.record(latency);
    }

    /// Add frames lost by stage, from a stopped pipeline's reports.
    fn add_video_drops(&self, drops: FrameDrops) {
        self.frames_lost_capture.add(drops.capture);
        self.frames_lost_canvas.add(drops.canvas);
        self.frames_lost_encoder.add(drops.encoder);
    }

    /// Add what a video encode loop did. Feed each report once.
    pub fn observe_encode(&self, report: &EncodeLoopReport) {
        self.encode_latency.merge(&report.feed_to_packet);
        self.frames_encoded.add(report.frames_encoded);
        self.frames_over_budget.add(report.frames_over_budget);
    }

    /// Add what the video stages of a stopped pipeline did: the encode
    /// loop and the frames lost on the way.
    pub fn observe_video_stages(
        &self,
        capture: &VideoCaptureMetricsSnapshot,
        pacing: &PacingStats,
        encode: &EncodeLoopReport,
    ) {
        self.observe_encode(encode);
        self.add_video_drops(video_drops(capture, pacing, encode.frames_skipped_busy));
        let mut stopped = RunningNow {
            encode: encode.progress(),
            ..RunningNow::default()
        };
        stopped.add_counters(capture.frames_dropped, pacing);
        lock(&self.stopped).add(&stopped);
    }

    /// Add what the audio gate of a stopped recording dropped.
    pub fn observe_audio_recording(&self, report: &AudioRecordingReport) {
        let dropped = report.gate.tracks.iter().fold(0_u64, |sum, track| {
            sum.saturating_add(track.blocks_dropped_waiting)
        });
        self.audio_gate_blocks_dropped.add(dropped);
    }

    /// Add what a stopped [`Recording`] did: its own capture, canvas and
    /// encoder, apart from the program pipeline. Feed each report once.
    ///
    /// [`Recording`]: openrecord_application::services::recording::Recording
    pub fn observe_recording(&self, report: &RecordingReport) {
        self.observe_video_stages(&report.capture, &report.canvas.pacing, &report.encode);
        if let Some(audio) = &report.audio {
            self.observe_audio_recording(audio);
        }
    }

    /// Add what a stopped program pipeline did. Feed each report once:
    /// the one a pipeline's stop returns, or the one a program
    /// recording's report carries when the pipeline stopped with it,
    /// never both. Recordings and streams of the program share these
    /// stages, so their own reports add nothing here.
    pub fn observe_pipeline(&self, report: &PipelineReport) {
        self.observe_video_stages(&report.capture, &report.canvas.pacing, &report.encode);
        if let Some(audio) = &report.audio {
            self.observe_audio_recording(audio);
        }
    }

    /// Read the audio engine's counters: what grew since the previous
    /// reading is added. Totals are summed over sources and taps first,
    /// so a source taken out of the plan makes that reading a new
    /// baseline instead of a spike.
    pub fn observe_audio_engine(&self, metrics: &AudioEngineMetrics) {
        self.sound_lag.set(farthest_lag(metrics));
        let sum = |field: fn(&SourceMetrics) -> u64| {
            metrics
                .sources
                .iter()
                .fold(0_u64, |sum, source| sum.saturating_add(field(source)))
        };
        let underruns = sum(|source| source.underrun_blocks);
        let overruns = sum(|source| source.overrun_frames);
        let tap_overflows = metrics
            .taps
            .iter()
            .fold(0_u64, |sum, tap| sum.saturating_add(tap.overflow_blocks));
        let mut baseline = lock(&self.audio);
        self.audio_underrun_blocks
            .add(baseline.underrun_blocks.delta(underruns));
        self.audio_overrun_frames
            .add(baseline.overrun_frames.delta(overruns));
        self.audio_late_blocks
            .add(baseline.late_blocks.delta(metrics.mixer.late_blocks));
        self.audio_tap_overflow_blocks
            .add(baseline.tap_overflow_blocks.delta(tap_overflows));
    }

    /// No audio engine runs: the picture has no sound to be compared with.
    pub fn no_audio_engine(&self) {
        self.sound_lag.set(None);
    }

    /// Read the stream destinations' counters at `at` (time since any
    /// fixed origin, the same for every reading). What grew since the
    /// previous reading is added and counts in the byte rate. A new
    /// stream starts its counters at zero again: that reading becomes the
    /// new baseline.
    pub fn observe_streams(&self, at: Duration, statuses: &[DestinationStatus]) {
        let mut bytes = 0_u64;
        let mut frames = 0_u64;
        let mut audio = 0_u64;
        for status in statuses {
            bytes = bytes.saturating_add(status.counters.bytes_sent);
            frames = frames.saturating_add(status.counters.dropped_frames());
            audio = audio.saturating_add(status.counters.dropped_audio);
        }
        let mut baseline = lock(&self.network);
        let sent = baseline.bytes_sent.delta(bytes);
        baseline.rate.add(at, sent);
        self.network_bytes_sent.add(sent);
        self.network_frames_dropped
            .add(baseline.frames_dropped.delta(frames));
        self.network_audio_dropped
            .add(baseline.audio_dropped.delta(audio));
    }

    /// The encode latency of the stopped pipelines with that of the
    /// pipeline still `running` added, not stored (ADR-0263).
    #[must_use]
    pub fn encode_latency_with(&self, running: &LatencyHistogram) -> LatencySummary {
        self.encode_latency.summary_with(running)
    }

    /// Everything counted since the run began, with what the pipelines
    /// still `running` counted added, not stored: read twice, they tell
    /// what one recording did (ADR-0368).
    #[must_use]
    pub fn counts_with(&self, running: &RunningNow) -> RunCounts {
        let none = LatencyHistogram::default();
        let mut pipelines = *lock(&self.stopped);
        pipelines.add(running);
        RunCounts {
            compose: self.render_latency.counts_with(&none),
            capture_to_output: self.capture_to_output.counts_with(&none),
            capture_to_preview: self.capture_to_preview.counts_with(&none),
            audio_sync: self.audio_sync.counts_with(&none),
            pipelines,
            audio_gap_blocks: self.audio_underrun_blocks.get(),
            audio_overrun_frames: self.audio_overrun_frames.get(),
            audio_late_blocks: self.audio_late_blocks.get(),
            bytes_sent: self.network_bytes_sent.get(),
            stream_frames_dropped: self.network_frames_dropped.get(),
        }
    }

    /// The figures now.
    #[must_use]
    pub fn snapshot(&self) -> MediaMetricsSnapshot {
        let capture = self.frames_lost_capture.get();
        let canvas = self.frames_lost_canvas.get();
        let encoder = self.frames_lost_encoder.get();
        MediaMetricsSnapshot {
            encode_latency: self.encode_latency.summary(),
            render_latency: self.render_latency.summary(),
            capture_to_output: self.capture_to_output.summary(),
            capture_to_preview: self.capture_to_preview.summary(),
            frames_encoded: self.frames_encoded.get(),
            frames_over_budget: self.frames_over_budget.get(),
            frames_lost: capture.saturating_add(canvas).saturating_add(encoder),
            frames_lost_capture: capture,
            frames_lost_canvas: canvas,
            frames_lost_encoder: encoder,
            audio_underrun_blocks: self.audio_underrun_blocks.get(),
            audio_overrun_frames: self.audio_overrun_frames.get(),
            audio_late_blocks: self.audio_late_blocks.get(),
            audio_tap_overflow_blocks: self.audio_tap_overflow_blocks.get(),
            audio_gate_blocks_dropped: self.audio_gate_blocks_dropped.get(),
            network_bytes_sent: self.network_bytes_sent.get(),
            network_frames_dropped: self.network_frames_dropped.get(),
            network_audio_dropped: self.network_audio_dropped.get(),
            network_bytes_per_second: lock(&self.network).rate.per_second(),
        }
    }
}

impl MediaMetricsSnapshot {
    /// These figures as the Stats panel reads them, with `live` frames
    /// lost so far by the pipeline still running added to those of the
    /// stopped ones.
    #[must_use]
    pub fn for_panel(&self, live: Option<FrameDrops>) -> MediaSnapshot {
        let live = live.unwrap_or_default();
        MediaSnapshot {
            frame_time: figures(&self.render_latency),
            capture_to_output: figures(&self.capture_to_output),
            capture_to_preview: figures(&self.capture_to_preview),
            encode: figures(&self.encode_latency),
            drops: FrameDrops {
                capture: self.frames_lost_capture.saturating_add(live.capture),
                canvas: self.frames_lost_canvas.saturating_add(live.canvas),
                encoder: self.frames_lost_encoder.saturating_add(live.encoder),
                network: self.network_frames_dropped.saturating_add(live.network),
            },
            audio_underruns: self.audio_underrun_blocks,
            upload_bytes_per_second: self.network_bytes_per_second,
        }
    }
}

/// How far the computer's sound lags its timeline, in nanoseconds: the
/// source farthest from it when several play.
fn farthest_lag(metrics: &AudioEngineMetrics) -> Option<i64> {
    let lags = metrics.sources.iter();
    let farthest = lags
        .filter_map(|source| source.sync.desktop_lag_us)
        .max_by(|a, b| a.abs().total_cmp(&b.abs()))?;
    #[allow(clippy::cast_possible_truncation)] // it saturates
    let nanos = (farthest * 1e3) as i64;
    Some(nanos)
}

/// The sound's last known lag, in nanoseconds, read for each picture.
#[derive(Debug)]
struct SoundLag(AtomicI64);

impl SoundLag {
    const UNKNOWN: i64 = i64::MIN;

    fn set(&self, nanos: Option<i64>) {
        let nanos = nanos.unwrap_or(Self::UNKNOWN);
        self.0.store(nanos, Ordering::Relaxed);
    }

    fn get(&self) -> Option<i64> {
        Some(self.0.load(Ordering::Relaxed)).filter(|nanos| *nanos != Self::UNKNOWN)
    }
}

impl Default for SoundLag {
    fn default() -> Self {
        Self(AtomicI64::new(Self::UNKNOWN))
    }
}

fn figures(summary: &LatencySummary) -> LatencyFigures {
    LatencyFigures {
        count: summary.count,
        p50: summary.p50,
        p95: summary.p95,
        p99: summary.p99,
        max: summary.max,
    }
}

/// Each call is one histogram update: three relaxed atomic operations
/// and a compare loop, no allocation, no lock.
impl RenderMetrics for MediaMetrics {
    fn frame_composed(&self, took: Duration) {
        self.render_latency.record(took);
    }

    fn capture_composed(&self, since_capture: Duration) {
        self.capture_to_output.record(since_capture);
    }

    fn capture_presented(&self, since_capture: Duration) {
        self.capture_to_preview.record(since_capture);
    }

    /// Both are late on the program's timeline, the picture up to its slot
    /// and the sound by what its clock is corrected of: what a viewer hears
    /// is one against the other.
    fn picture_placed(&self, late: i64) {
        if let Some(sound) = self.sound_lag.get() {
            let apart = late.saturating_sub(sound).unsigned_abs();
            self.audio_sync.record(Duration::from_nanos(apart));
        }
    }
}

/// The figures as they are, with nothing sampled first: see
/// [`MediaMeterReader`] for one that reads the audio engine and the
/// streams at each sample.
impl MediaMeters for MediaMetrics {
    fn sample(&self) -> MediaSnapshot {
        self.snapshot().for_panel(None)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::audio::AudioStreamMetrics;
    use openrecord_application::ports::audio_engine::{
        SourceKey, SourceStatus, SourceSyncMetrics, TapId, TapMetrics,
    };
    use openrecord_application::ports::streaming::{LinkStatus, OutputCounters};
    use openrecord_application::services::encode_loop::{
        EncodeLoopExit, EncodeOutput, LatencyHistogram,
    };
    use openrecord_application::services::recording_audio::{
        AudioGateExit, AudioGateReport, AudioGateTrackReport,
    };
    use openrecord_domain::ids::DestinationId;

    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn encode_report(latencies: &[Duration], over_budget: u64, busy: u64) -> EncodeLoopReport {
        let mut feed_to_packet = LatencyHistogram::default();
        for latency in latencies {
            feed_to_packet.record(*latency);
        }
        EncodeLoopReport {
            frames_encoded: latencies.len() as u64,
            frames_skipped_busy: busy,
            frames_paused: 0,
            packets_forwarded: latencies.len() as u64,
            feed_to_packet,
            frames_over_budget: over_budget,
            output: EncodeOutput::default(),
            exit: EncodeLoopExit::InputClosed,
        }
    }

    fn source(key: u64, underruns: u64, overruns: u64) -> SourceMetrics {
        SourceMetrics {
            key: SourceKey(key),
            status: SourceStatus::Running,
            endpoint: None,
            matched_by_name: false,
            format: None,
            device: AudioStreamMetrics::default(),
            packets: 0,
            frames: 0,
            overrun_frames: overruns,
            underrun_blocks: underruns,
            idle_blocks: 0,
            idle_resumes: 0,
            gap_frames: 0,
            discontinuities: 0,
            timestamp_errors: 0,
            resyncs: 0,
            reopens: 0,
            open_failures: 0,
            sync: SourceSyncMetrics::default(),
        }
    }

    fn engine(sources: Vec<SourceMetrics>, late: u64, tap_overflows: u64) -> AudioEngineMetrics {
        let mut metrics = AudioEngineMetrics {
            sources,
            taps: vec![TapMetrics {
                tap: TapId::Master,
                frames_delivered: 0,
                overflow_blocks: tap_overflows,
                spilled_blocks: 0,
                filled_blocks: 0,
            }],
            ..AudioEngineMetrics::default()
        };
        metrics.mixer.late_blocks = late;
        metrics
    }

    fn destination(
        id: u64,
        bytes: u64,
        disposable: u64,
        gop: u64,
        audio: u64,
    ) -> DestinationStatus {
        DestinationStatus {
            destination: DestinationId::from_raw(id),
            status: LinkStatus::Live {
                bitrate_kbps: 6_000,
                dropped_frames: disposable + gop,
                congested: false,
            },
            counters: OutputCounters {
                bytes_sent: bytes,
                dropped_disposable: disposable,
                dropped_gop: gop,
                dropped_audio: audio,
                ..OutputCounters::default()
            },
            live_for: Some(ms(1_000)),
        }
    }

    #[test]
    fn a_new_set_of_figures_is_empty() {
        let snapshot = MediaMetrics::new().snapshot();
        assert_eq!(snapshot, MediaMetricsSnapshot::default());
        assert_eq!(snapshot.encode_latency.p99, None);
        assert_eq!(snapshot.network_bytes_per_second, None);
    }

    #[test]
    fn encode_reports_add_their_latency_and_counts() {
        let metrics = MediaMetrics::new();
        metrics.observe_encode(&encode_report(&[ms(4), ms(5), ms(6)], 0, 0));
        metrics.observe_encode(&encode_report(&[ms(30)], 1, 0));
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.frames_encoded, 4);
        assert_eq!(snapshot.frames_over_budget, 1);
        let latency = snapshot.encode_latency;
        assert_eq!(latency.count, 4);
        assert_eq!(latency.p50, Some(ms(5)));
        assert_eq!(latency.p95, Some(ms(30)));
        assert_eq!(latency.p99, Some(ms(30)));
        assert_eq!(latency.max, Some(ms(30)));
        assert_eq!(latency.mean, Some(Duration::from_micros(11_250)));
    }

    #[test]
    fn lost_frames_count_drops_but_not_policy_discards() {
        let capture = VideoCaptureMetricsSnapshot {
            frames_delivered: 600,
            frames_dropped: 2,
            signal_losses: 0,
        };
        let pacing = PacingStats {
            frames_in: 600,
            frames_presented: 580,
            frames_superseded: 9,
            frames_late: 7,
            frames_late_same_slot: 4,
            repeats: 3,
            slots_skipped: 1,
        };
        let encode = encode_report(&[ms(5)], 0, 5);
        // 2 at capture, 7 - 4 late, 1 slot skipped, 5 skipped busy; the 9
        // superseded and the 4 late of a slot presented on arrival are not
        // lost.
        assert_eq!(lost_frames(&capture, &pacing, &encode), 11);
        let metrics = MediaMetrics::new();
        metrics.observe_video_stages(&capture, &pacing, &encode);
        metrics.observe_video_stages(&capture, &pacing, &encode);
        assert_eq!(metrics.snapshot().frames_lost, 22);
        assert_eq!(metrics.snapshot().frames_encoded, 2);
    }

    #[test]
    fn the_audio_gate_counts_blocks_dropped_waiting_apart_from_underruns() {
        let metrics = MediaMetrics::new();
        let track = |dropped| AudioGateTrackReport {
            blocks_dropped_waiting: dropped,
            ..AudioGateTrackReport::default()
        };
        let report = AudioRecordingReport {
            gate: AudioGateReport {
                exit: AudioGateExit::Cancelled,
                origin: None,
                end: None,
                tracks: vec![track(3), track(2)],
            },
            tracks: Vec::new(),
        };
        metrics.observe_audio_recording(&report);
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.audio_gate_blocks_dropped, 5);
        assert_eq!(snapshot.audio_underrun_blocks, 0);
    }

    #[test]
    fn audio_engine_readings_add_what_grew() {
        let metrics = MediaMetrics::new();
        metrics.observe_audio_engine(&engine(vec![source(1, 2, 10), source(2, 1, 0)], 0, 0));
        metrics.observe_audio_engine(&engine(vec![source(1, 4, 10), source(2, 1, 6)], 3, 2));
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.audio_underrun_blocks, 5);
        assert_eq!(snapshot.audio_overrun_frames, 16);
        assert_eq!(snapshot.audio_late_blocks, 3);
        assert_eq!(snapshot.audio_tap_overflow_blocks, 2);
        // The same reading again adds nothing.
        metrics.observe_audio_engine(&engine(vec![source(1, 4, 10), source(2, 1, 6)], 3, 2));
        assert_eq!(metrics.snapshot(), snapshot);
    }

    /// The sound is apart from the picture by what one lags more than the
    /// other; without the computer's sound there is nothing to say.
    #[test]
    fn the_sound_is_measured_against_the_picture_it_goes_with() {
        let metrics = MediaMetrics::new();
        let counted = || {
            let told = metrics.audio_sync.summary();
            (told.count, told.max)
        };
        let heard = |lag_us: Option<f64>| {
            let mut sources = vec![source(1, 0, 0), source(2, 0, 0)];
            // A microphone.
            sources[0].sync.phase_error_us = 90_000.0;
            sources[1].sync.desktop_lag_us = lag_us;
            metrics.observe_audio_engine(&engine(sources, 0, 0));
        };
        metrics.picture_placed(16_000_000);
        heard(None);
        metrics.picture_placed(16_000_000);
        assert_eq!(counted().0, 0, "not measured, not zero");
        let counts = metrics.counts_with(&RunningNow::default());
        assert_eq!(counts.audio_sync.spread(), None);

        heard(Some(-2_000.0));
        metrics.picture_placed(16_000_000);
        assert_eq!(counted(), (1, Some(ms(18))));
        // The sound later than the picture is apart from it as much.
        heard(Some(30_000.0));
        metrics.picture_placed(10_000_000);
        assert_eq!(counted(), (2, Some(ms(20))));

        metrics.no_audio_engine();
        metrics.picture_placed(16_000_000);
        assert_eq!(counted().0, 2);
    }

    #[test]
    fn a_source_leaving_the_plan_is_a_new_baseline_not_a_spike() {
        let metrics = MediaMetrics::new();
        metrics.observe_audio_engine(&engine(vec![source(1, 5, 0), source(2, 7, 0)], 0, 0));
        // Source 2 left: the sum went back from 12 to 6.
        metrics.observe_audio_engine(&engine(vec![source(1, 6, 0)], 0, 0));
        assert_eq!(metrics.snapshot().audio_underrun_blocks, 12);
        metrics.observe_audio_engine(&engine(vec![source(1, 9, 0)], 0, 0));
        assert_eq!(metrics.snapshot().audio_underrun_blocks, 15);
    }

    #[test]
    fn stream_readings_sum_destinations_and_measure_throughput() {
        let metrics = MediaMetrics::new();
        metrics.observe_streams(
            ms(0),
            &[destination(1, 0, 0, 0, 0), destination(2, 0, 0, 0, 0)],
        );
        assert_eq!(metrics.snapshot().network_bytes_per_second, None);
        // One second later: 750 KB and 250 KB sent, 3 + 2 frames and one
        // audio packet dropped.
        metrics.observe_streams(
            ms(1_000),
            &[
                destination(1, 750_000, 1, 2, 1),
                destination(2, 250_000, 0, 0, 0),
            ],
        );
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.network_bytes_sent, 1_000_000);
        assert_eq!(snapshot.network_frames_dropped, 3);
        assert_eq!(snapshot.network_audio_dropped, 1);
        assert_eq!(snapshot.network_bytes_per_second, Some(1_000_000.0));
        // Two seconds on, 1 MB more in each.
        metrics.observe_streams(
            ms(3_000),
            &[
                destination(1, 1_750_000, 1, 2, 1),
                destination(2, 1_250_000, 0, 0, 0),
            ],
        );
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.network_bytes_sent, 3_000_000);
        assert_eq!(snapshot.network_bytes_per_second, Some(1_000_000.0));
    }

    #[test]
    fn a_new_stream_starts_a_new_baseline() {
        let metrics = MediaMetrics::new();
        metrics.observe_streams(ms(0), &[destination(1, 500_000, 0, 4, 0)]);
        // A new stream: its counters start again near zero.
        metrics.observe_streams(ms(1_000), &[destination(1, 20_000, 0, 0, 0)]);
        metrics.observe_streams(ms(2_000), &[destination(1, 520_000, 0, 1, 0)]);
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.network_bytes_sent, 1_000_000);
        assert_eq!(snapshot.network_frames_dropped, 5);
        // 500 KB over the last two seconds, the restart counting nothing.
        assert_eq!(snapshot.network_bytes_per_second, Some(250_000.0));
    }

    #[test]
    fn render_latency_is_recorded_as_given() {
        let metrics = MediaMetrics::new();
        for millis in [2, 2, 3, 9] {
            metrics.record_render_latency(ms(millis));
        }
        let render = metrics.snapshot().render_latency;
        assert_eq!(render.count, 4);
        assert_eq!(render.p50, Some(ms(2)));
        assert_eq!(render.p99, Some(ms(9)));
    }

    #[test]
    fn the_figures_carry_no_identifier() {
        let metrics = MediaMetrics::new();
        metrics.observe_streams(ms(0), &[destination(987_654_321, 1_000, 0, 0, 0)]);
        metrics.observe_audio_engine(&engine(vec![source(123_456_789, 1, 0)], 0, 0));
        let printed = format!("{metrics:?} {:?}", metrics.snapshot());
        assert!(!printed.contains("987654321"), "{printed}");
        assert!(!printed.contains("123456789"), "{printed}");
    }
}
