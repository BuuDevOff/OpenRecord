//! The Stats panel's reader of the media figures (ADR-0240).
//!
//! [`MediaMeterReader`] is a [`MediaMeters`]: each sample first reads the
//! running totals the pipeline keeps on its own (the audio engine's
//! counters, the stream destinations' counters) into the shared
//! [`MediaMetrics`], then answers its figures. The frames lost by the
//! video pipeline still running are added to those of the stopped ones
//! at each reading, never stored: the stop report adds them for good, so
//! they are never counted twice. Between a stop and its report reaching
//! [`MediaMetrics::observe_pipeline`], one reading may count them in
//! neither.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio_engine::AudioEngineMetrics;
use openrecord_application::ports::resources::{FrameDrops, MediaMeters, MediaSnapshot};
use openrecord_application::ports::streaming::DestinationStatus;
use openrecord_application::services::encode_loop::LatencyHistogram;

use super::MediaMetrics;

/// Reads the audio engine's counters; `None` while no engine runs. Must
/// not wait for an engine to start.
pub type AudioEngineReading = dyn Fn() -> Option<AudioEngineMetrics> + Send + Sync;

/// Reads the latest status of every stream destination, as the stream
/// status port's `statuses` does. Must not block on a stream worker.
pub type StreamReading = dyn Fn() -> Vec<DestinationStatus> + Send + Sync;

/// Reads the frames lost so far by the video pipeline running now, by
/// stage; `None` while none runs. Must not wait on a start or a stop.
pub type LiveVideoDrops = dyn Fn() -> Option<FrameDrops> + Send + Sync;

/// Reads the encode latency so far of the video pipeline running now;
/// `None` while none runs, or while it stops (its report then adds it).
/// Must not wait on a start or a stop.
pub type LiveEncodeLatency = dyn Fn() -> Option<LatencyHistogram> + Send + Sync;

/// What the Stats panel reads: the shared [`MediaMetrics`], fed at each
/// sample from the sources given.
pub struct MediaMeterReader {
    metrics: Arc<MediaMetrics>,
    audio: Option<Arc<AudioEngineReading>>,
    streams: Option<Arc<StreamReading>>,
    video: Option<Arc<LiveVideoDrops>>,
    encode: Option<Arc<LiveEncodeLatency>>,
    /// The origin of the stream readings' times.
    epoch: Instant,
}

impl std::fmt::Debug for MediaMeterReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaMeterReader")
            .field("metrics", &self.metrics)
            .field("audio", &self.audio.is_some())
            .field("streams", &self.streams.is_some())
            .field("video", &self.video.is_some())
            .field("encode", &self.encode.is_some())
            .finish_non_exhaustive()
    }
}

impl MediaMeterReader {
    /// A reader of `metrics` alone.
    #[must_use]
    pub fn new(metrics: Arc<MediaMetrics>) -> Self {
        Self {
            metrics,
            audio: None,
            streams: None,
            video: None,
            encode: None,
            epoch: Instant::now(),
        }
    }

    /// The same reader, adding the audio engine's underruns read by
    /// `audio` at each sample.
    #[must_use]
    pub fn with_audio(mut self, audio: Arc<AudioEngineReading>) -> Self {
        self.audio = Some(audio);
        self
    }

    /// The same reader, adding the bytes sent and frames dropped by the
    /// destinations `streams` reads at each sample.
    #[must_use]
    pub fn with_streams(mut self, streams: Arc<StreamReading>) -> Self {
        self.streams = Some(streams);
        self
    }

    /// The same reader, adding at each sample the frames lost so far by
    /// the video pipeline `video` reports as running.
    #[must_use]
    pub fn with_live_video(mut self, video: Arc<LiveVideoDrops>) -> Self {
        self.video = Some(video);
        self
    }

    /// The same reader, adding at each sample the encode latency so far
    /// of the video pipeline `encode` reports as running (ADR-0263), so
    /// the figure moves while a stream or a recording runs.
    #[must_use]
    pub fn with_live_encode(mut self, encode: Arc<LiveEncodeLatency>) -> Self {
        self.encode = Some(encode);
        self
    }

    /// Read the sources at `at`, time since this reader was made.
    fn sample_at(&self, at: Duration) -> MediaSnapshot {
        if let Some(metrics) = self.audio.as_ref().and_then(|audio| audio()) {
            self.metrics.observe_audio_engine(&metrics);
        } else if self.audio.is_some() {
            self.metrics.no_audio_engine();
        }
        if let Some(streams) = &self.streams {
            self.metrics.observe_streams(at, &streams());
        }
        let live = self.video.as_ref().and_then(|video| video());
        let mut snapshot = self.metrics.snapshot();
        if let Some(running) = self.encode.as_ref().and_then(|encode| encode()) {
            snapshot.encode_latency = self.metrics.encode_latency_with(&running);
        }
        snapshot.for_panel(live)
    }
}

impl MediaMeters for MediaMeterReader {
    fn sample(&self) -> MediaSnapshot {
        self.sample_at(self.epoch.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use openrecord_application::ports::audio::AudioStreamMetrics;
    use openrecord_application::ports::audio_engine::{
        SourceKey, SourceMetrics, SourceStatus, SourceSyncMetrics,
    };
    use openrecord_application::ports::resources::RenderMetrics;
    use openrecord_application::ports::streaming::{LinkStatus, OutputCounters};
    use openrecord_application::services::canvas_loop::PacingStats;
    use openrecord_application::services::encode_loop::{
        EncodeLoopExit, EncodeLoopReport, EncodeOutput, LatencyHistogram,
    };
    use openrecord_domain::ids::DestinationId;

    use super::*;
    use crate::media::video_drops;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// Statuses set by the test.
    type Statuses = Arc<Mutex<Vec<DestinationStatus>>>;

    fn reading(statuses: &Statuses) -> Arc<StreamReading> {
        let statuses = Arc::clone(statuses);
        Arc::new(move || statuses.lock().unwrap().clone())
    }

    fn sent(bytes: u64, dropped: u64) -> DestinationStatus {
        DestinationStatus {
            destination: DestinationId::from_raw(1),
            status: LinkStatus::Connecting,
            counters: OutputCounters {
                bytes_sent: bytes,
                dropped_gop: dropped,
                ..OutputCounters::default()
            },
            live_for: None,
        }
    }

    fn underruns(blocks: u64) -> AudioEngineMetrics {
        AudioEngineMetrics {
            sources: vec![SourceMetrics {
                key: SourceKey(1),
                status: SourceStatus::Running,
                endpoint: None,
                matched_by_name: false,
                format: None,
                device: AudioStreamMetrics::default(),
                packets: 0,
                frames: 0,
                overrun_frames: 0,
                underrun_blocks: blocks,
                idle_blocks: 0,
                idle_resumes: 0,
                gap_frames: 0,
                discontinuities: 0,
                timestamp_errors: 0,
                resyncs: 0,
                reopens: 0,
                open_failures: 0,
                sync: SourceSyncMetrics::default(),
            }],
            ..AudioEngineMetrics::default()
        }
    }

    #[test]
    fn a_reader_of_nothing_reads_empty_figures() {
        let reader = MediaMeterReader::new(Arc::new(MediaMetrics::new()));
        assert_eq!(reader.sample(), MediaSnapshot::default());
    }

    #[test]
    fn each_sample_reads_the_audio_engine_and_the_streams_first() {
        let metrics = Arc::new(MediaMetrics::new());
        let streams = Statuses::default();
        let blocks = Arc::new(Mutex::new(0_u64));
        let read = Arc::clone(&blocks);
        let reader = MediaMeterReader::new(Arc::clone(&metrics))
            .with_streams(reading(&streams))
            .with_audio(Arc::new(move || Some(underruns(*read.lock().unwrap()))));
        assert_eq!(reader.sample_at(ms(0)).audio_underruns, 0);
        *blocks.lock().unwrap() = 4;
        *streams.lock().unwrap() = vec![sent(500_000, 2)];
        let snapshot = reader.sample_at(ms(1_000));
        assert_eq!(snapshot.audio_underruns, 4);
        assert_eq!(snapshot.drops.network, 2);
        assert_eq!(snapshot.upload_bytes_per_second, Some(500_000.0));
        // Read again, nothing grew: the figures stay.
        assert_eq!(reader.sample_at(ms(1_000)), snapshot);
    }

    #[test]
    fn frames_lost_by_the_running_pipeline_count_once_it_stops_too() {
        let metrics = Arc::new(MediaMetrics::new());
        let live = Arc::new(Mutex::new(Some(FrameDrops {
            capture: 1,
            canvas: 2,
            ..FrameDrops::default()
        })));
        let read = Arc::clone(&live);
        let reader = MediaMeterReader::new(Arc::clone(&metrics))
            .with_live_video(Arc::new(move || *read.lock().unwrap()));
        let running = reader.sample_at(ms(0)).drops;
        assert_eq!(
            (running.capture, running.canvas, running.encoder),
            (1, 2, 0)
        );
        // It stops: its report adds what it lost, busy encoder included,
        // and the live reading ends.
        *live.lock().unwrap() = None;
        let capture = openrecord_application::ports::capture::VideoCaptureMetricsSnapshot {
            frames_delivered: 100,
            frames_dropped: 1,
            signal_losses: 0,
        };
        let pacing = PacingStats {
            frames_late: 2,
            ..PacingStats::default()
        };
        let encode = EncodeLoopReport {
            frames_encoded: 0,
            frames_skipped_busy: 3,
            frames_paused: 0,
            packets_forwarded: 0,
            feed_to_packet: LatencyHistogram::default(),
            frames_over_budget: 0,
            output: EncodeOutput::default(),
            exit: EncodeLoopExit::InputClosed,
        };
        metrics.observe_video_stages(&capture, &pacing, &encode);
        let stopped = reader.sample_at(ms(1_000)).drops;
        assert_eq!(stopped, video_drops(&capture, &pacing, 3));
        assert_eq!(
            (stopped.capture, stopped.canvas, stopped.encoder),
            (1, 2, 3)
        );
    }

    /// The encode latency moves while a pipeline runs, and its stop
    /// report adds it for good once the running reading has ended, so
    /// no packet counts twice (ADR-0263).
    #[test]
    fn the_running_encode_latency_shows_before_the_stop() {
        let metrics = Arc::new(MediaMetrics::new());
        let mut first = LatencyHistogram::default();
        for latency in [ms(4), ms(5), ms(6)] {
            first.record(latency);
        }
        metrics.observe_encode(&EncodeLoopReport {
            frames_encoded: 3,
            frames_skipped_busy: 0,
            frames_paused: 0,
            packets_forwarded: 3,
            feed_to_packet: first,
            frames_over_budget: 0,
            output: EncodeOutput::default(),
            exit: EncodeLoopExit::InputClosed,
        });
        let running = Arc::new(Mutex::new(None::<LatencyHistogram>));
        let read = Arc::clone(&running);
        let reader = MediaMeterReader::new(Arc::clone(&metrics))
            .with_live_encode(Arc::new(move || *read.lock().unwrap()));
        assert_eq!(reader.sample_at(ms(0)).encode.count, 3, "stopped only");
        let mut so_far = LatencyHistogram::default();
        so_far.record(ms(40));
        so_far.record(ms(45));
        *running.lock().unwrap() = Some(so_far);
        let live = reader.sample_at(ms(1_000)).encode;
        assert_eq!(live.count, 5, "the running pipeline's packets added");
        assert_eq!(live.max, Some(ms(45)));
        // Read again: nothing is stored from the running pipeline.
        assert_eq!(reader.sample_at(ms(2_000)).encode, live);
        // It stops: the reading ends and its report adds the same packets.
        *running.lock().unwrap() = None;
        metrics.observe_encode(&EncodeLoopReport {
            frames_encoded: 2,
            frames_skipped_busy: 0,
            frames_paused: 0,
            packets_forwarded: 2,
            feed_to_packet: so_far,
            frames_over_budget: 0,
            output: EncodeOutput::default(),
            exit: EncodeLoopExit::InputClosed,
        });
        assert_eq!(reader.sample_at(ms(3_000)).encode, live);
    }

    #[test]
    fn render_timings_reach_the_panel_figures() {
        let metrics = Arc::new(MediaMetrics::new());
        let sink: Arc<dyn RenderMetrics> = Arc::clone(&metrics) as _;
        for millis in [3, 4, 4, 12] {
            sink.frame_composed(ms(millis));
        }
        sink.capture_composed(ms(20));
        sink.capture_presented(ms(45));
        let snapshot = MediaMeterReader::new(metrics).sample();
        assert_eq!(snapshot.frame_time.count, 4);
        assert_eq!(snapshot.frame_time.p50, Some(ms(4)));
        assert_eq!(snapshot.frame_time.p99, Some(ms(12)));
        assert_eq!(snapshot.capture_to_output.p50, Some(ms(20)));
        assert_eq!(snapshot.capture_to_preview.max, Some(ms(45)));
        assert_eq!(snapshot.encode.count, 0);
    }

    #[test]
    fn the_reader_prints_no_identifier() {
        let streams = Statuses::default();
        *streams.lock().unwrap() = vec![DestinationStatus {
            destination: DestinationId::from_raw(987_654_321),
            ..sent(1_000, 0)
        }];
        let reader =
            MediaMeterReader::new(Arc::new(MediaMetrics::new())).with_streams(reading(&streams));
        let printed = format!("{reader:?} {:?}", reader.sample());
        assert!(!printed.contains("987654321"), "{printed}");
    }
}
