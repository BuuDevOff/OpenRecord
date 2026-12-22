//! Soak and leak tests of recording and streaming together (TASK.md
//! section 14, ADR-0216).
//!
//! The program pipeline of the application (fake capture, pass-through
//! canvas, a fake H.264 encoder) feeds a recording (a muxer that counts
//! and checks what it is given, and keeps nothing) and a stream, through
//! `StreamingService` and `RtmpTransport`, to in-process loopback servers
//! that count the media they receive and keep none of it
//! ([`Behavior::discard_media`]). The fakes keep no growing state, so what
//! the process holds is what the pipeline, the transport and the service
//! hold.
//!
//! The process memory comes from the resource monitor of
//! `openrecord-platform` ([`SystemResourceMonitor`]), the handle count from
//! its [`SystemResourceMonitor::open_handles`]. A reading the system does
//! not give is reported and its bound skipped, never passed silently.
//!
//! - The steady run feeds 30 frames a second in real time to a recording
//!   and two destinations, samples once a second and checks that memory
//!   and handles stay within a slack of what they were once warm, and
//!   that the recording and both destinations got every frame, in order.
//!   The CI variant runs 15 seconds; the ignored one runs
//!   `OPENRECORD_SOAK_MINUTES` minutes (30 by default).
//! - The leak run goes live, records, stops both and starts again, and
//!   checks after each cycle that memory and handles came back near where
//!   they were after the warm-up cycles. The CI variant runs 12 cycles;
//!   the ignored one runs `OPENRECORD_SOAK_CYCLES` (500 by default).
//!
//! No assertion depends on timing: the machine may be shared.
#![allow(clippy::too_many_lines)]

mod support;

use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Sender};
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
    EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig,
    TrackIndex,
};
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::ports::streaming::{LinkStatus, NalFraming, StreamStatusPort};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingTarget,
};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::streaming::{FixedJitter, StreamingConfig, StreamingService};
use openrecord_application::ApplicationError;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock, VideoFrame};
use openrecord_platform::SystemResourceMonitor;
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Session};
use support::{annex_b_frame, config, AVCC_TWO_BYTE_LENGTHS, KEY};

/// Frames between scheduled keyframes: half a second at 30 fps.
const GOP: i64 = 15;

/// Memory the process may grow by, once warm, before the run counts as
/// leaking. Encoder packets are 64 KiB keyframes and 8 KiB frames, and
/// queues of a few hundred packets are allowed between the stages.
const MEMORY_SLACK: u64 = 32 * 1024 * 1024;

/// Handles (or descriptors) the steady run may gain once warm: a thread
/// or a socket that the system closes a little later than the test looks.
const HANDLE_SLACK: u64 = 12;

/// Handles the leak run may gain over all its cycles once warm: a handle
/// lost per cycle shows within a few cycles, and the run waits for each
/// server session to end before it reads.
const CYCLE_HANDLE_SLACK: u64 = 4;

const CANVAS: CanvasFormat = CanvasFormat {
    width: 1280,
    height: 720,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

/// The soak tests measure the whole process: one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

// --- capture: frames fed by the test, on the 30 fps grid -----------------

type FrameSender = Arc<Mutex<Option<Sender<CapturedVideoFrame>>>>;

#[derive(Debug, Default)]
struct ManualCapture {
    sender: FrameSender,
    next: AtomicI64,
}

impl ManualCapture {
    /// Send one frame, blocking while the pipeline is full. False once no
    /// pipeline holds the capture.
    fn feed_one(&self) -> bool {
        let Some(sender) = self.sender.lock().unwrap().clone() else {
            return false;
        };
        let index = self.next.fetch_add(1, Ordering::SeqCst);
        let pts = FrameRate::FPS_30.pts(index);
        let frame = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0_u8; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts,
        };
        sender
            .send(CapturedVideoFrame {
                frame,
                source: CaptureSourceId::new("test:soak"),
                capture_pts: pts,
                dropped_since_last: 0,
            })
            .is_ok()
    }
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test:soak"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "soak".into(),
        native_resolution: Some((CANVAS.width, CANVAS.height)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

#[derive(Debug)]
struct ManualSession {
    descriptor: VideoCaptureSourceDescriptor,
    sender: FrameSender,
}

impl VideoCaptureSession for ManualSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.sender.lock().unwrap().take();
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

#[async_trait]
impl VideoCapturePort for ManualCapture {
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
        // Each pipeline starts its picture times again from zero.
        self.next.store(0, Ordering::SeqCst);
        let (frames_tx, frames) = bounded(config.frame_queue_capacity);
        let (_events_tx, events) = bounded(config.event_queue_capacity);
        *self.sender.lock().unwrap() = Some(frames_tx);
        Ok(VideoCaptureOpenResult {
            session: Box::new(ManualSession {
                descriptor: source.clone(),
                sender: Arc::clone(&self.sender),
            }),
            frames,
            events,
        })
    }
}

#[derive(Debug)]
struct PassThrough;

impl FrameConverter for PassThrough {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        Ok(frame.clone())
    }
}

// --- encoder: Annex B H.264 access units, 64 KiB keyframes ---------------

#[derive(Debug)]
struct FakeH264 {
    config: VideoEncoderConfig,
    pending: Vec<EncodedPacket>,
    frames: i64,
    requested: bool,
}

impl VideoEncoder for FakeH264 {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let keyframe = self.frames % GOP == 0 || self.requested;
        self.requested = false;
        self.frames += 1;
        let size = if keyframe { 64 * 1024 } else { 8 * 1024 };
        self.pending.push(EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(annex_b_frame(keyframe, size, 0x5A)),
            pts: frame.pts(),
            dts: frame.pts(),
            is_keyframe: keyframe,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn request_keyframe(&mut self) {
        self.requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn switch_rate(&mut self, mode: RateControlMode, keyframe: bool) -> Result<(), EncoderError> {
        self.config.rate_control = mode;
        self.requested |= keyframe;
        Ok(())
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(AVCC_TWO_BYTE_LENGTHS))
    }
}

#[derive(Debug, Default)]
struct FakeEncoding;

#[async_trait]
impl EncodingPort for FakeEncoding {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        Ok(Box::new(FakeH264 {
            config,
            pending: Vec::new(),
            frames: 0,
            requested: false,
        }))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::UnsupportedConfig("no audio".into()))
    }
}

// --- muxer: counts what it is given and checks the order -----------------

/// What one recording received.
#[derive(Debug, Default)]
struct Received {
    packets: AtomicU64,
    keyframes: AtomicU64,
    /// Decode times that did not follow the previous one by one frame.
    out_of_order: AtomicU64,
    /// Whether the first packet was a keyframe; 0 unknown, 1 yes, 2 no.
    first_keyframe: AtomicUsize,
}

#[derive(Debug)]
struct CountingWriter {
    received: Arc<Received>,
    previous: Option<i64>,
}

impl ContainerWriter for CountingWriter {
    fn write_packet(&mut self, _track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        let received = &self.received;
        if self.previous.is_none() {
            received
                .first_keyframe
                .store(if packet.is_keyframe { 1 } else { 2 }, Ordering::SeqCst);
        }
        if self
            .previous
            .is_some_and(|previous| packet.dts.ticks != previous + 1)
        {
            received.out_of_order.fetch_add(1, Ordering::SeqCst);
        }
        self.previous = Some(packet.dts.ticks);
        received.packets.fetch_add(1, Ordering::SeqCst);
        if packet.is_keyframe {
            received.keyframes.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary {
            samples: self.received.packets.load(Ordering::SeqCst),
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

/// Opens one counting writer per recording; the last one's counts stay
/// readable.
#[derive(Debug, Default)]
struct CountingMuxing(Mutex<Arc<Received>>);

impl CountingMuxing {
    fn last(&self) -> Arc<Received> {
        Arc::clone(&self.0.lock().unwrap())
    }
}

impl MuxingPort for CountingMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        let received = Arc::new(Received::default());
        *self.0.lock().unwrap() = Arc::clone(&received);
        Ok(Box::new(CountingWriter {
            received,
            previous: None,
        }))
    }
}

// --- the launcher of the composition root, over the fakes ----------------

fn rate_of(rate: ProgramRate) -> RateControlMode {
    match rate {
        ProgramRate::Recording => RateControlMode::ConstantQuality { quality: 23 },
        ProgramRate::Stream { max_kbps } => RateControlMode::ConstantBitrate {
            bitrate_kbps: max_kbps.unwrap_or(6_000),
            buffer_ms: 2_000,
        },
    }
}

#[derive(Debug, Default)]
struct Launcher {
    capture: Arc<ManualCapture>,
    encoding: Arc<FakeEncoding>,
}

impl ProgramLauncher for Launcher {
    fn setup(&self) -> Result<String, String> {
        Ok("Test pattern, 1280×720 at 30 fps.".into())
    }

    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        Some(rate_of(rate))
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        let plan = ProgramPlan {
            source: descriptor(),
            capture: VideoCaptureConfig {
                frame_rate: FrameRate::FPS_30,
                frame_queue_capacity: 8,
                ..VideoCaptureConfig::default()
            },
            encoder_backend: BackendId::new("fake"),
            encoder: VideoEncoderConfig {
                codec: VideoCodec::H264,
                input_pixel_format: CANVAS.pixel_format,
                width: CANVAS.width,
                height: CANVAS.height,
                frame_rate: FrameRate::FPS_30,
                color_space: CANVAS.color_space,
                rate_control: rate_of(rate),
                gop: GopConfig {
                    keyframe_interval_frames: 15,
                    max_b_frames: 0,
                    scene_cut_detection: false,
                },
                preset: QualityPreset::Balanced,
                latency: LatencyMode::LowLatency,
            },
            repeat_after: None,
            nal_framing: NalFraming::AnnexB,
            packet_queue_capacity: 64,
            drain_timeout: Duration::from_secs(5),
        };
        block_on(ProgramPipeline::start(
            plan,
            Arc::new(SystemMediaClock::new()),
            self.capture.as_ref(),
            self.encoding.as_ref(),
            Box::new(PassThrough),
        ))
        .map_err(|error| error.to_string())
    }
}

// --- what is measured ------------------------------------------------------

/// One reading of the process.
#[derive(Debug, Clone, Copy)]
struct Reading {
    memory: Option<u64>,
    handles: Option<u64>,
}

fn read(monitor: &SystemResourceMonitor) -> Reading {
    Reading {
        memory: monitor.sample().process_memory_bytes,
        handles: monitor.open_handles(),
    }
}

/// Whether `series`, after its first `warm` values, stays within `slack`
/// of the highest of them. `Ok` names the growth seen.
fn check_bounded(what: &str, series: &[u64], warm: usize, slack: u64) -> Result<String, String> {
    if series.len() <= warm || warm == 0 {
        return Err(format!(
            "{what}: {} readings, {warm} needed to warm up and one more to check",
            series.len()
        ));
    }
    let baseline = series[..warm].iter().copied().max().unwrap_or_default();
    let (worst_index, worst) = series[warm..]
        .iter()
        .copied()
        .enumerate()
        .max_by_key(|&(_, value)| value)
        .unwrap_or_default();
    let growth = worst.saturating_sub(baseline);
    let summary = format!(
        "{what}: {baseline} once warm, {worst} at most (reading {}), last {}, growth {growth} \
         of {slack} allowed",
        warm + worst_index,
        series.last().copied().unwrap_or_default()
    );
    if growth > slack {
        Err(summary)
    } else {
        Ok(summary)
    }
}

/// Check the readings that the system gave, memory within
/// [`MEMORY_SLACK`] and handles within `handle_slack`; print the ones it
/// did not give.
fn check_readings(readings: &[Reading], warm: usize, handle_slack: u64) {
    let mut failures = Vec::new();
    let memory: Vec<u64> = readings.iter().filter_map(|r| r.memory).collect();
    let handles: Vec<u64> = readings.iter().filter_map(|r| r.handles).collect();
    for (what, series, slack) in [
        ("process memory (bytes)", memory, MEMORY_SLACK),
        ("open handles", handles, handle_slack),
    ] {
        if series.len() < readings.len() {
            println!(
                "{what}: the system gave {} of {} readings; not checked",
                series.len(),
                readings.len()
            );
            continue;
        }
        match check_bounded(what, &series, warm, slack) {
            Ok(summary) => println!("{summary}"),
            Err(summary) => failures.push(summary),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// --- helpers ---------------------------------------------------------------

fn resolved(destination: u64, url: String) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: url,
            stream_key: Some(Secret::new(KEY)),
            srt_passphrase: None,
        }),
    )
}

fn counting_server() -> FakeRtmp {
    FakeRtmp::start(vec![Behavior {
        discard_media: true,
        ..Behavior::default()
    }])
}

fn service() -> Arc<StreamingService> {
    Arc::new(
        StreamingService::new(
            Arc::new(RtmpTransport::new(RtmpConfig {
                stall_timeout: Duration::from_secs(20),
                ..config(TlsTrust::Platform)
            })),
            StreamingConfig {
                reconnect: ReconnectPolicy {
                    initial_delay: Duration::from_millis(50),
                    max_delay: Duration::from_millis(100),
                    max_attempts: 1,
                },
                status_interval: Duration::from_millis(100),
                idle_interval: Duration::from_millis(50),
                ..StreamingConfig::DEFAULT
            },
        )
        .with_jitter(Arc::new(FixedJitter(u16::MAX))),
    )
}

fn wait_until(what: &str, timeout: Duration, done: impl Fn() -> bool) {
    let deadline = Instant::now() + timeout;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn env_number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(default)
}

/// The outputs of the app over the fakes, with the servers they stream to.
struct Rig {
    launcher: Arc<Launcher>,
    muxing: Arc<CountingMuxing>,
    outputs: ProgramOutputs,
    service: Arc<StreamingService>,
    servers: Vec<FakeRtmp>,
}

impl Rig {
    fn new(destinations: usize) -> Self {
        let launcher = Arc::new(Launcher::default());
        let muxing = Arc::new(CountingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        Self {
            launcher,
            muxing,
            outputs,
            service: service(),
            servers: (0..destinations).map(|_| counting_server()).collect(),
        }
    }

    /// Go live to every server, then record.
    fn start(&self) {
        let resolved: Vec<ResolvedTarget> = self
            .servers
            .iter()
            .zip(1_u64..)
            .map(|(server, id)| resolved(id, server.url("rtmp", "127.0.0.1", "live")))
            .collect();
        let count = resolved.len();
        let service = &self.service;
        self.outputs
            .start_stream(Some(6_000), |layout| service.start(resolved, layout))
            .expect("the stream starts");
        wait_until(
            "every server to accept the stream",
            Duration::from_secs(10),
            || {
                let statuses = service.statuses();
                statuses.len() == count
                    && statuses
                        .iter()
                        .all(|status| matches!(status.status, LinkStatus::Live { .. }))
            },
        );
        self.outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::Never,
                output: RecordingOutput {
                    // The counting writer writes nothing to it.
                    sink: Box::new(Vec::<u8>::new()),
                    journal: None,
                },
            })
            .expect("the recording starts");
    }

    /// Feed `frames` frames at 30 a second in real time, calling `each`
    /// after each one with the number fed so far.
    fn feed(&self, frames: u64, mut each: impl FnMut(u64)) {
        let started = Instant::now();
        for fed in 1..=frames {
            assert!(self.launcher.capture.feed_one(), "the capture is open");
            each(fed);
            let next = started + Duration::from_millis(fed * 1_000 / 30);
            if let Some(wait) = next.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
        }
    }

    /// Stop recording and streaming, and check that the recording and
    /// every server got every frame since each started, in order.
    fn stop_and_check(&self) {
        let recording = self.outputs.stop_recording().expect("the recording stops");
        let report = self.outputs.stop_stream().expect("the stream stops");
        assert_eq!(recording.state, RecordingState::Stopped);
        let received = self.muxing.last();
        assert_eq!(received.packets.load(Ordering::SeqCst), recording.sent);
        assert!(recording.sent > 0, "the recording got frames");
        assert_eq!(received.out_of_order.load(Ordering::SeqCst), 0);
        assert_eq!(
            received.first_keyframe.load(Ordering::SeqCst),
            1,
            "the recording starts on a keyframe"
        );
        for (server, id) in self.servers.iter().zip(1_u64..) {
            let status = report
                .destinations
                .iter()
                .find(|status| status.destination.get() == id)
                .expect("a status per destination");
            assert_eq!(status.status, LinkStatus::Stopped, "destination {id}");
            assert_eq!(status.counters.dropped_frames(), 0, "destination {id}");
            assert_eq!(status.counters.reconnects, 0, "destination {id}");
            let sent = status.counters.video_frames_sent;
            let sessions = server.wait_until(Duration::from_secs(10), |sessions| {
                sessions.last().is_some_and(|session| session.ended)
            });
            let session: &Session = sessions.last().expect("a session");
            let discarded = session.discarded;
            assert_eq!(discarded.video_frames, sent, "destination {id}");
            assert_eq!(discarded.video_out_of_order, 0, "destination {id}");
            assert!(discarded.keyframes > 0, "destination {id}");
        }
    }
}

// --- the bound checker -------------------------------------------------------

#[test]
fn the_bound_check_passes_a_flat_series_and_fails_a_leaking_one() {
    let flat = [100, 104, 101, 103, 102, 104, 103, 101];
    assert!(check_bounded("flat", &flat, 3, 4).is_ok());
    // One more each reading: within the slack early, past it later.
    let leaking: Vec<u64> = (0..40).map(|i| 1_000 + i).collect();
    let error = check_bounded("leaking", &leaking, 5, 16).unwrap_err();
    assert!(error.contains("growth 35"), "{error}");
    // A spike counts as much as a trend.
    let spike = [10, 10, 10, 10, 80, 10];
    assert!(check_bounded("spike", &spike, 2, 20).is_err());
    // One handle lost per cycle over the CI leak run's 12 cycles.
    let one_per_cycle: Vec<u64> = (0..12).map(|i| 180 + i).collect();
    assert!(check_bounded("one per cycle", &one_per_cycle, 2, CYCLE_HANDLE_SLACK).is_err());
    // Too few readings to say anything is an error, not a pass.
    assert!(check_bounded("short", &[1, 2], 2, 10).is_err());
    assert!(check_bounded("none", &[], 0, 10).is_err());
}

// --- the steady run ------------------------------------------------------------

fn steady_run(duration: Duration) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let monitor = SystemResourceMonitor::new();
    // The first sample sets up the system's counters (PDH and DXGI on
    // Windows), which hold handles of their own.
    let _ = monitor.sample();
    let rig = Rig::new(2);
    rig.start();
    let frames = duration.as_secs() * 30;
    let mut readings = Vec::new();
    let started = Instant::now();
    rig.feed(frames, |fed| {
        if fed % 30 == 0 {
            readings.push(read(&monitor));
        }
    });
    let fed_for = started.elapsed();
    rig.stop_and_check();
    println!(
        "fed {frames} frames in {fed_for:?} to a recording and {} destinations; {} readings",
        rig.servers.len(),
        readings.len()
    );
    // Five seconds to warm up: queues filled, threads started, the
    // allocator's pools made.
    check_readings(&readings, 5, HANDLE_SLACK);
}

#[test]
fn recording_and_streaming_stay_bounded_for_a_short_run() {
    steady_run(Duration::from_secs(15));
}

/// `OPENRECORD_SOAK_MINUTES` minutes, 30 by default.
#[test]
#[ignore = "long: runs for minutes; set OPENRECORD_SOAK_MINUTES"]
fn recording_and_streaming_stay_bounded_for_minutes() {
    steady_run(Duration::from_secs(
        env_number("OPENRECORD_SOAK_MINUTES", 30) * 60,
    ));
}

// --- the leak run --------------------------------------------------------------

fn cycles(count: u64) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let monitor = SystemResourceMonitor::new();
    let _ = monitor.sample();
    // One service and one set of outputs for every cycle, as the app keeps
    // them while it runs. The server is new each cycle: a server keeps a
    // few kilobytes of each session (handshake, commands), which would
    // count as the app's.
    let mut rig = Rig::new(1);
    let mut readings = Vec::new();
    for _ in 0..count {
        rig.start();
        rig.feed(20, |_| {});
        rig.stop_and_check();
        rig.servers = vec![counting_server()];
        readings.push(read(&monitor));
    }
    println!(
        "{count} cycles of going live, recording and stopping; {} readings",
        readings.len()
    );
    // Two cycles to warm up.
    check_readings(&readings, 2, CYCLE_HANDLE_SLACK);
}

#[test]
fn starting_and_stopping_again_leaks_no_memory_or_handles() {
    cycles(12);
}

/// `OPENRECORD_SOAK_CYCLES` cycles, 500 by default.
#[test]
#[ignore = "long: hundreds of cycles; set OPENRECORD_SOAK_CYCLES"]
fn starting_and_stopping_many_times_leaks_no_memory_or_handles() {
    cycles(env_number("OPENRECORD_SOAK_CYCLES", 500));
}
