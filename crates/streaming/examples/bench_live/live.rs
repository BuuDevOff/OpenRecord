//! One trial of a Live scenario: the program pipeline, the stream to
//! loopback ingest servers and, when asked, the recording, with what each
//! stage did inside the measured window.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex,
};
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, NalFraming, StreamStatusPort,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingTarget,
};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_application::ApplicationError;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Protocol as WireProtocol, ReconnectPolicy};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};
use serde_json::{json, Value};

use crate::fake_rtmp::{Behavior, FakeRtmp};
use crate::sampler::Sampler;
use crate::stats::{kbps, FrameTimes, Summary};
use crate::{LiveScenario, Protocol};

const CANVAS: CanvasFormat = CanvasFormat {
    width: 1280,
    height: 720,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};
const RATE: FrameRate = FrameRate::FPS_30;
const FPS: u32 = 30;
const STREAM_KBPS: u32 = 2500;
/// Distinct source frames.
const SOURCE_FRAMES: usize = 8;
const SOURCE_KEY: &str = "bench:synthetic-i420";
/// A key for the loopback servers, which accept any.
const KEY: &str = "bench";

// --- the source: I420 frames at the canvas size, paced in real time -------

/// `count` I420 frames: a luma ramp with bright bars scrolling 12 pixels
/// a frame, flat chroma.
fn i420_frames(count: usize) -> Vec<Arc<[u8]>> {
    let (width, height) = (CANVAS.width as usize, CANVAS.height as usize);
    (0..count)
        .map(|index| {
            let mut data = vec![128_u8; width * height * 3 / 2];
            for y in 0..height {
                for x in 0..width {
                    let bar = ((x + index * 12) / 64).is_multiple_of(2);
                    data[y * width + x] = if bar {
                        200
                    } else {
                        u8::try_from((x / 2 + y) % 160 + 16).unwrap_or(16)
                    };
                }
            }
            Arc::from(data.into_boxed_slice())
        })
        .collect()
}

#[derive(Debug, Default)]
struct CaptureCounters {
    delivered: AtomicU64,
    dropped: AtomicU64,
}

struct SyntheticCapture {
    frames: Arc<Vec<Arc<[u8]>>>,
    clock: Arc<dyn MediaClock>,
    counters: Arc<CaptureCounters>,
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new(SOURCE_KEY),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "Synthetic".into(),
        native_resolution: Some((CANVAS.width, CANVAS.height)),
        max_frame_rate: Some(RATE),
        supports_hdr: false,
        has_audio: false,
    }
}

#[derive(Debug)]
struct SyntheticSession {
    descriptor: VideoCaptureSourceDescriptor,
    stop: Arc<AtomicBool>,
    counters: Arc<CaptureCounters>,
    thread: Option<JoinHandle<()>>,
}

impl VideoCaptureSession for SyntheticSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.counters.delivered.load(Ordering::SeqCst),
            frames_dropped: self.counters.dropped.load(Ordering::SeqCst),
            ..VideoCaptureMetricsSnapshot::default()
        }
    }
}

#[async_trait]
impl VideoCapturePort for SyntheticCapture {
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
        let (frames_tx, frames) = crossbeam_channel::bounded(config.frame_queue_capacity);
        let (_events_tx, events) = crossbeam_channel::bounded(config.event_queue_capacity);
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            let counters = Arc::clone(&self.counters);
            let pictures = Arc::clone(&self.frames);
            let clock = Arc::clone(&self.clock);
            std::thread::spawn(move || {
                let interval = RATE.frame_duration().unwrap_or(Duration::from_millis(33));
                let mut next = Instant::now();
                let mut index = 0_usize;
                while !stop.load(Ordering::SeqCst) {
                    let pts = clock.now();
                    let frame = VideoFrame::Cpu {
                        format: PixelFormat::I420,
                        width: CANVAS.width,
                        height: CANVAS.height,
                        stride: CANVAS.width,
                        data: Arc::clone(&pictures[index % pictures.len()]),
                        color_space: CANVAS.color_space,
                        pts,
                    };
                    let captured = CapturedVideoFrame {
                        capture_pts: pts,
                        frame,
                        source: CaptureSourceId::new(SOURCE_KEY),
                        dropped_since_last: 0,
                    };
                    if frames_tx.try_send(captured).is_ok() {
                        counters.delivered.fetch_add(1, Ordering::SeqCst);
                    } else {
                        counters.dropped.fetch_add(1, Ordering::SeqCst);
                    }
                    index = index.wrapping_add(1);
                    next += interval;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            })
        };
        Ok(VideoCaptureOpenResult {
            session: Box::new(SyntheticSession {
                descriptor: source.clone(),
                stop,
                counters: Arc::clone(&self.counters),
                thread: Some(thread),
            }),
            frames,
            events,
        })
    }
}

// --- the canvas: the source is already the canvas; frames are timed -------

/// Hands the frame on as it is, and counts when each one came: the
/// canvas's pace.
#[derive(Debug)]
struct TimedPassThrough {
    times: Arc<Mutex<FrameTimes>>,
}

impl FrameConverter for TimedPassThrough {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let at = Instant::now();
        let out = frame.clone();
        lock(&self.times).record(at, at.elapsed());
        Ok(out)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// --- the encoder: rav1e, each feed and each frame's latency timed ----------

#[derive(Debug)]
struct EncoderTimes {
    /// How long each accepted feed took.
    feed: FrameTimes,
    /// From the start of a frame's feed to its packet coming out.
    latency: FrameTimes,
}

#[derive(Debug)]
struct TimedEncoder {
    inner: Box<dyn VideoEncoder + Send>,
    times: Arc<Mutex<EncoderTimes>>,
    /// Feed start of each frame whose packet has not come out, by
    /// presentation time, in feed order (no B-frames).
    pending: VecDeque<(i64, Instant)>,
}

impl TimedEncoder {
    fn observe(&mut self, out: &[EncodedPacket]) {
        let now = Instant::now();
        let mut times = lock(&self.times);
        for packet in out {
            while let Some(&(pts, fed)) = self.pending.front() {
                if pts > packet.pts.ticks {
                    break;
                }
                self.pending.pop_front();
                if pts == packet.pts.ticks {
                    times
                        .latency
                        .record(fed, now.saturating_duration_since(fed));
                    break;
                }
            }
        }
    }
}

impl VideoEncoder for TimedEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let at = Instant::now();
        let fed = self.inner.feed(frame);
        if fed.is_ok() {
            lock(&self.times).feed.record(at, at.elapsed());
            self.pending.push_back((frame.pts().ticks, at));
        }
        fed
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        let drained = self.inner.drain(out);
        self.observe(&out[before..]);
        drained
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        let flushed = self.inner.flush(out);
        self.observe(&out[before..]);
        flushed
    }

    fn request_keyframe(&mut self) {
        self.inner.request_keyframe();
    }

    fn config(&self) -> &VideoEncoderConfig {
        self.inner.config()
    }

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        self.inner.switch_rate(mode, keyframe)
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }
}

#[derive(Debug)]
struct TimedEncoding {
    times: Arc<Mutex<EncoderTimes>>,
}

#[async_trait]
impl EncodingPort for TimedEncoding {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Rav1eBackend.describe_backends().await
    }

    async fn open_video_encoder(
        &self,
        backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        let inner = Rav1eBackend.open_video_encoder(backend, config).await?;
        Ok(Box::new(TimedEncoder {
            inner,
            times: Arc::clone(&self.times),
            pending: VecDeque::new(),
        }))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Rav1eBackend.open_audio_encoder(backend, config).await
    }
}

// --- the launcher of the composition root, over these ports --------------

fn rate_of(rate: ProgramRate) -> RateControlMode {
    match rate {
        ProgramRate::Recording => RateControlMode::VariableBitrate {
            average_kbps: STREAM_KBPS,
            max_kbps: STREAM_KBPS,
        },
        ProgramRate::Stream { max_kbps } => RateControlMode::ConstantBitrate {
            bitrate_kbps: max_kbps.unwrap_or(STREAM_KBPS),
            buffer_ms: 2_000,
        },
    }
}

struct Launcher {
    capture: SyntheticCapture,
    encoding: TimedEncoding,
    canvas: Arc<Mutex<FrameTimes>>,
}

impl ProgramLauncher for Launcher {
    fn setup(&self) -> Result<String, String> {
        Ok("Synthetic 1280×720 at 30 fps.".into())
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        let plan = ProgramPlan {
            source: descriptor(),
            capture: VideoCaptureConfig {
                frame_rate: RATE,
                frame_queue_capacity: 4,
                ..VideoCaptureConfig::default()
            },
            encoder_backend: BackendId::new(RAV1E_BACKEND_ID),
            encoder: VideoEncoderConfig {
                codec: VideoCodec::Av1,
                input_pixel_format: CANVAS.pixel_format,
                width: CANVAS.width,
                height: CANVAS.height,
                frame_rate: RATE,
                color_space: CANVAS.color_space,
                rate_control: rate_of(rate),
                gop: GopConfig {
                    keyframe_interval_frames: FPS * 2,
                    max_b_frames: 0,
                    scene_cut_detection: false,
                },
                preset: QualityPreset::UltraFast,
                latency: LatencyMode::LowLatency,
            },
            repeat_after: None,
            nal_framing: NalFraming::LengthPrefixed,
            packet_queue_capacity: 16,
            drain_timeout: Duration::from_secs(60),
        };
        block_on(ProgramPipeline::start(
            plan,
            Arc::new(SystemMediaClock::new()),
            &self.capture,
            &self.encoding,
            Box::new(TimedPassThrough {
                times: Arc::clone(&self.canvas),
            }),
        ))
        .map_err(|error| error.to_string())
    }
}

// --- the recording: packets written as they come ---------------------------

#[derive(Debug, Default)]
struct Written {
    packets: AtomicU64,
    bytes: AtomicU64,
}

struct RawWriter {
    sink: MuxSink,
    written: Arc<Written>,
}

impl std::fmt::Debug for RawWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawWriter")
            .field("written", &self.written)
            .finish_non_exhaustive()
    }
}

impl ContainerWriter for RawWriter {
    fn write_packet(&mut self, _track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.sink.write_all(&packet.data)?;
        self.written.packets.fetch_add(1, Ordering::SeqCst);
        self.written
            .bytes
            .fetch_add(packet.data.len() as u64, Ordering::SeqCst);
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        self.sink.flush()?;
        Ok(MuxSummary {
            bytes_written: self.written.bytes.load(Ordering::SeqCst),
            samples: self.written.packets.load(Ordering::SeqCst),
            ..MuxSummary::default()
        })
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::default()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        Ok(())
    }
}

#[derive(Debug, Default)]
struct RawMuxing {
    written: Arc<Written>,
}

impl MuxingPort for RawMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(RawWriter {
            sink,
            written: Arc::clone(&self.written),
        }))
    }
}

/// A temporary folder of this process, removed on drop.
struct TempFolder(std::path::PathBuf);

impl TempFolder {
    fn new() -> Result<Self, String> {
        let path =
            std::env::temp_dir().join(format!("openrecord-bench-live-{}", std::process::id()));
        std::fs::create_dir_all(&path).map_err(|error| format!("temporary folder: {error}"))?;
        Ok(Self(path))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// --- the trial ---------------------------------------------------------------

fn summary_json(summary: Option<Summary>) -> Value {
    summary.map_or(Value::Null, |summary| {
        json!({
            "count": summary.count,
            "min": summary.min,
            "p50": summary.p50,
            "p95": summary.p95,
            "p99": summary.p99,
            "max": summary.max,
            "mean": summary.mean,
            "variance": summary.variance,
            "std_dev": summary.std_dev,
        })
    })
}

/// A stage's frames in the measured window, as the `bench` harness
/// writes them.
fn frame_times_json(times: &FrameTimes) -> Value {
    json!({
        "frames": times.frames(),
        "per_second": times.per_second(),
        "took_ms": summary_json(times.took()),
        "interval_ms": summary_json(times.intervals()),
    })
}

fn target(index: u64, url: String) -> ResolvedTarget {
    let id = DestinationId::from_raw(index);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: WireProtocol::Rtmp,
            server_url: url,
            stream_key: Some(Secret::new(KEY)),
            srt_passphrase: None,
        }),
    )
}

fn service() -> Arc<StreamingService> {
    Arc::new(StreamingService::new(
        Arc::new(RtmpTransport::new(RtmpConfig {
            trust: TlsTrust::Platform,
            ..RtmpConfig::default()
        })),
        StreamingConfig {
            // A destination that fails is counted, not retried for long.
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(100),
                max_delay: Duration::from_millis(500),
                max_attempts: 3,
            },
            ..StreamingConfig::DEFAULT
        },
    ))
}

/// Bytes and frames each destination had sent, in destination order.
fn sent(statuses: &[DestinationStatus]) -> Vec<(u64, u64)> {
    let mut sorted: Vec<&DestinationStatus> = statuses.iter().collect();
    sorted.sort_by_key(|status| status.destination.get());
    sorted
        .iter()
        .map(|status| {
            (
                status.counters.bytes_sent,
                status.counters.video_frames_sent,
            )
        })
        .collect()
}

/// Run one trial of `scenario` and return its samples and media figures.
#[allow(clippy::too_many_lines)] // one trial, read top to bottom
pub fn run_trial(scenario: LiveScenario, protocol: Protocol) -> Result<Value, String> {
    let warmup = Duration::from_secs(protocol.warmup);
    let measured = Duration::from_secs(protocol.seconds);
    let sampler = Sampler::start(protocol.interval, warmup);
    let started = Instant::now();
    let window = (started + warmup, started + warmup + measured);

    let counters = Arc::new(CaptureCounters::default());
    let canvas = Arc::new(Mutex::new(FrameTimes::new(window.0, window.1)));
    let encoder = Arc::new(Mutex::new(EncoderTimes {
        feed: FrameTimes::new(window.0, window.1),
        latency: FrameTimes::new(window.0, window.1),
    }));
    let launcher = Arc::new(Launcher {
        capture: SyntheticCapture {
            frames: Arc::new(i420_frames(SOURCE_FRAMES)),
            clock: Arc::new(SystemMediaClock::new()),
            counters: Arc::clone(&counters),
        },
        encoding: TimedEncoding {
            times: Arc::clone(&encoder),
        },
        canvas: Arc::clone(&canvas),
    });
    let muxing = Arc::new(RawMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );
    let servers: Vec<FakeRtmp> = (0..scenario.destinations)
        .map(|_| {
            FakeRtmp::start(vec![Behavior {
                discard_media: true,
                ..Behavior::default()
            }])
        })
        .collect();
    let service = service();
    let resolved: Vec<ResolvedTarget> = servers
        .iter()
        .zip(1_u64..)
        .map(|(server, index)| target(index, server.url("rtmp", "127.0.0.1", "live")))
        .collect();
    outputs
        .start_stream(Some(STREAM_KBPS), |layout| service.start(resolved, layout))
        .map_err(|error| format!("the stream did not start: {error}"))?;
    let folder = TempFolder::new()?;
    if scenario.record {
        let file = std::fs::File::create(folder.0.join("recording.av1"))
            .map_err(|error| format!("cannot create the recording: {error}"))?;
        outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    sink: Box::new(file),
                    journal: None,
                },
            })
            .map_err(|error| format!("the recording did not start: {error}"))?;
    }

    std::thread::sleep(window.0.saturating_duration_since(Instant::now()));
    let at_start = service.statuses();
    let live_at_start = at_start
        .iter()
        .filter(|status| matches!(status.status, LinkStatus::Live { .. }))
        .count();
    let recorded_at_start = muxing.written.bytes.load(Ordering::SeqCst);
    std::thread::sleep(window.1.saturating_duration_since(Instant::now()));
    let at_end = service.statuses();
    let recorded_at_end = muxing.written.bytes.load(Ordering::SeqCst);
    let measured_seconds = measured.as_secs_f64();
    // Half an interval past the end, so the sample at the end is taken.
    std::thread::sleep(
        (window.1 + protocol.interval / 2).saturating_duration_since(Instant::now()),
    );
    let resources = sampler.finish();

    let recording = if scenario.record {
        let report = outputs
            .stop_recording()
            .map_err(|error| format!("the recording did not stop: {error}"))?;
        Some(json!({
            "packets_sent": report.sent,
            "packets_written": muxing.written.packets.load(Ordering::SeqCst),
            "bytes_written": muxing.written.bytes.load(Ordering::SeqCst),
            "write_kbps_measured": kbps(
                recorded_at_end.saturating_sub(recorded_at_start),
                measured_seconds,
            ),
        }))
    } else {
        None
    };
    let report = outputs
        .stop_stream()
        .map_err(|error| format!("the stream did not stop: {error}"))?;
    drop(folder);

    let (start, end) = (sent(&at_start), sent(&at_end));
    let mut destinations = serde_json::Map::new();
    let mut total_bytes = 0_u64;
    let mut sorted = report.destinations.clone();
    sorted.sort_by_key(|status| status.destination.get());
    for (index, status) in sorted.iter().enumerate() {
        let (bytes_0, frames_0) = start.get(index).copied().unwrap_or_default();
        let (bytes_1, frames_1) = end.get(index).copied().unwrap_or_default();
        let bytes = bytes_1.saturating_sub(bytes_0);
        total_bytes += bytes;
        destinations.insert(
            format!("{}", index + 1),
            json!({
                "upload_kbps_measured": kbps(bytes, measured_seconds),
                "video_frames_sent_measured": frames_1.saturating_sub(frames_0),
                "bytes_sent_total": status.counters.bytes_sent,
                "dropped_frames_total": status.counters.dropped_frames(),
                "reconnects_total": status.counters.reconnects,
            }),
        );
    }
    let canvas = lock(&canvas).clone();
    let encoder = lock(&encoder);
    let media = json!({
        "window": "measured, except the *_total figures (whole run, stop included)",
        "canvas": [CANVAS.width, CANVAS.height],
        "frame_rate": FPS,
        "encoder": format!(
            "rav1e speed 10, CBR {STREAM_KBPS} kb/s with a 2 s buffer, low latency, 2 s GOP"
        ),
        "destinations_live_at_measure_start": live_at_start,
        "destination": destinations,
        "upload_kbps_all_destinations": kbps(total_bytes, measured_seconds),
        "capture_frames_delivered_total": counters.delivered.load(Ordering::SeqCst),
        "capture_frames_dropped_total": counters.dropped.load(Ordering::SeqCst),
        "canvas_frames": frame_times_json(&canvas),
        "encode_feed": frame_times_json(&encoder.feed),
        "encode_latency": frame_times_json(&encoder.latency),
        "recording": recording,
    });
    drop(servers);
    Ok(json!({ "samples": resources, "media": media }))
}
