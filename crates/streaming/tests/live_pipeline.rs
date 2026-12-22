//! Going live while recording, end to end over loopback (ADR-0072,
//! TASK.md 9.7a): the program pipeline of the application (fake capture,
//! pass-through canvas, a fake H.264 encoder) feeds a recording (a muxer
//! that keeps what it wrote) and a stream, through `StreamingService` and
//! `RtmpTransport`, to three in-process servers: one healthy, one that
//! stops reading for a while (throttled), and one port that refuses.
//!
//! The healthy server and the recording must get every frame; the
//! throttled destination drops whole groups of pictures, then resumes on
//! a keyframe once its server reads again, without reconnecting; the
//! refusing one fails; and ending the stream takes less than 2 s.
//!
//! A recording whose disk stops taking data while live is cut off after
//! the stall limit (ADR-0246), and the healthy server still gets every
//! frame.
#![allow(clippy::too_many_lines)]

mod support;

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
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
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, NalFraming, StreamFailure, StreamStatusPort,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::program_output::{
    ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate, RecordingEnd,
    RecordingTarget,
};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::streaming::{FixedJitter, StreamingConfig, StreamingService};
use openrecord_application::ApplicationError;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::recording::RecordingState;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, SystemMediaClock, VideoFrame};
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, closed_port, config, AVCC_TWO_BYTE_LENGTHS, KEY};

const HEALTHY: u64 = 1;
const THROTTLED: u64 = 2;
const REFUSING: u64 = 3;

/// Frames between scheduled keyframes: half a second at 30 fps.
const GOP: i64 = 15;

const CANVAS: CanvasFormat = CanvasFormat {
    width: 1280,
    height: 720,
    pixel_format: PixelFormat::Nv12,
    color_space: ColorSpace::BT709_SDR,
};

// --- capture: frames fed by the test, on the 30 fps grid -----------------

type FrameSender = Arc<Mutex<Option<Sender<CapturedVideoFrame>>>>;

#[derive(Debug, Default)]
struct ManualCapture {
    sender: FrameSender,
    next: AtomicI64,
    opens: AtomicUsize,
}

impl ManualCapture {
    /// Send one frame, blocking while the pipeline is full.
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
                source: CaptureSourceId::new("test:manual"),
                capture_pts: pts,
                dropped_since_last: 0,
            })
            .is_ok()
    }
}

fn descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test:manual"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "manual".into(),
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
        self.opens.fetch_add(1, Ordering::SeqCst);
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
    /// Rate switches made, shared with [`FakeEncoding`].
    switches: Arc<AtomicUsize>,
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
        self.switches.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(AVCC_TWO_BYTE_LENGTHS))
    }
}

#[derive(Debug, Default)]
struct FakeEncoding {
    opens: AtomicUsize,
    switches: Arc<AtomicUsize>,
}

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
        self.opens.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeH264 {
            config,
            pending: Vec::new(),
            frames: 0,
            requested: false,
            switches: Arc::clone(&self.switches),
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

// --- muxer: keeps (dts, keyframe) of every packet written ----------------

type Written = Arc<Mutex<Vec<(i64, bool)>>>;

#[derive(Debug)]
struct KeepingWriter(Written);

impl ContainerWriter for KeepingWriter {
    fn write_packet(&mut self, _track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.0
            .lock()
            .unwrap()
            .push((packet.dts.ticks, packet.is_keyframe));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary {
            samples: self.0.lock().unwrap().len() as u64,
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
struct KeepingMuxing(Written);

impl MuxingPort for KeepingMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(KeepingWriter(Arc::clone(&self.0))))
    }
}

/// A disk that stops taking data at packet `block_at` until released.
#[derive(Debug, Default)]
struct DiskGate {
    open: Mutex<bool>,
    changed: Condvar,
}

impl DiskGate {
    fn pass(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.changed.wait(open).unwrap();
        }
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

#[derive(Debug)]
struct StallingWriter {
    written: Written,
    block_at: usize,
    gate: Arc<DiskGate>,
}

impl ContainerWriter for StallingWriter {
    fn write_packet(&mut self, _track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        if self.written.lock().unwrap().len() >= self.block_at {
            self.gate.pass();
        }
        self.written
            .lock()
            .unwrap()
            .push((packet.dts.ticks, packet.is_keyframe));
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        Ok(MuxSummary {
            samples: self.written.lock().unwrap().len() as u64,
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
struct StallingMuxing {
    written: Written,
    block_at: usize,
    gate: Arc<DiskGate>,
}

impl MuxingPort for StallingMuxing {
    fn supported_containers(&self) -> Vec<Container> {
        vec![Container::FMp4]
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(StallingWriter {
            written: Arc::clone(&self.written),
            block_at: self.block_at,
            gate: Arc::clone(&self.gate),
        }))
    }
}

// --- the launcher of the composition root, over the fakes ----------------

/// The encoder's rate for `rate`, as the app's NVENC path sets it.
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
    rates: Mutex<Vec<ProgramRate>>,
}

impl ProgramLauncher for Launcher {
    fn setup(&self) -> Result<String, String> {
        Ok("Test pattern, 1280×720 at 30 fps.".into())
    }

    fn rate_control(&self, rate: ProgramRate) -> Option<RateControlMode> {
        Some(rate_of(rate))
    }

    fn launch(&self, rate: ProgramRate) -> Result<ProgramPipeline, String> {
        self.rates.lock().unwrap().push(rate);
        let rate_control = rate_of(rate);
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
                rate_control,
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

fn status_of(service: &StreamingService, destination: u64) -> DestinationStatus {
    service
        .statuses()
        .into_iter()
        .find(|status| status.destination.get() == destination)
        .unwrap()
}

/// Video messages carrying frames, not the sequence header.
fn coded(session: &Session) -> Vec<&Message> {
    session
        .of_type(9)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

fn wait_until(what: &str, timeout: Duration, done: impl Fn() -> bool) {
    let deadline = Instant::now() + timeout;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_throttled_destination_never_costs_the_recording_or_the_healthy_one_a_frame() {
    let healthy = FakeRtmp::start(vec![Behavior::default()]);
    let throttled = FakeRtmp::start(vec![Behavior {
        stall_after_publish: true,
        resume_after_stall: true,
        ..Behavior::default()
    }]);
    let (_refusing, refused_port) = closed_port();
    let service = Arc::new(
        StreamingService::new(
            Arc::new(RtmpTransport::new(RtmpConfig {
                // Far above the 900 ms drop level and the throttled
                // spell: the destination drops, it does not reconnect.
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
    );
    let launcher = Arc::new(Launcher::default());
    let muxing = Arc::new(KeepingMuxing::default());
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    );

    // Recording first, as a user who records and then goes live.
    outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    let resolved = vec![
        resolved(HEALTHY, healthy.url("rtmp", "127.0.0.1", "live")),
        resolved(THROTTLED, throttled.url("rtmp", "127.0.0.1", "live")),
        resolved(REFUSING, format!("rtmp://127.0.0.1:{refused_port}/live")),
    ];
    // Going live switches the encoder from the recording's constant
    // quality to the stream's bitrate between two frames (ADR-0090): a
    // capture delivers frames meanwhile. They are fed one at a time until
    // the switch lands, so the stream starts on the loop's first frame or
    // on one of these if it was a keyframe.
    let switches = Arc::clone(&launcher.encoding.switches);
    let joining = std::thread::scope(|scope| {
        let feeder = scope.spawn(|| {
            let mut fed = 0_u64;
            while switches.load(Ordering::SeqCst) == 0 {
                assert!(launcher.capture.feed_one(), "the capture is open");
                fed += 1;
                let waited = Instant::now();
                while switches.load(Ordering::SeqCst) == 0
                    && waited.elapsed() < Duration::from_millis(100)
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            fed
        });
        let service = &service;
        outputs
            .start_stream(Some(6_000), |layout| service.start(resolved, layout))
            .expect("the stream starts");
        feeder.join().expect("the feeder ends")
    });
    assert_eq!(launcher.encoding.switches.load(Ordering::SeqCst), 1);
    wait_until(
        "both servers to accept the stream",
        Duration::from_secs(10),
        || {
            [HEALTHY, THROTTLED]
                .iter()
                .all(|&id| matches!(status_of(&service, id).status, LinkStatus::Live { .. }))
        },
    );

    // 30 frames a second in real time, until the throttled destination has
    // dropped for a while, then its server reads again; then two more
    // seconds.
    let started = Instant::now();
    let deadline = started + Duration::from_secs(30);
    let mut frames = 0_u64;
    let mut slowest = Duration::ZERO;
    let mut released_at: Option<u64> = None;
    let mut dropped_before_release = None;
    loop {
        let throttled_status = status_of(&service, THROTTLED);
        if released_at.is_none() && throttled_status.counters.dropped_gop >= 2 * 14 {
            dropped_before_release = Some(throttled_status.counters);
            throttled.release();
            released_at = Some(frames);
        }
        // A refused connection takes about 2 s on Windows (SYN retries),
        // so the refusing destination may fail only after its retry.
        let refused = matches!(
            status_of(&service, REFUSING).status,
            LinkStatus::Failed { .. }
        );
        if refused && released_at.is_some_and(|at| frames >= at + 60) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "after {frames} frames: {:#?}",
            service.statuses()
        );
        let before = Instant::now();
        assert!(launcher.capture.feed_one(), "the capture is open");
        slowest = slowest.max(before.elapsed());
        frames += 1;
        let next = started + Duration::from_millis(frames * 1_000 / 30);
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    let fed_for = started.elapsed();
    // The recording has every frame, those fed while going live too.
    let total = frames + joining;
    let total_len = usize::try_from(total).unwrap();
    wait_until(
        "every frame in the recording",
        Duration::from_secs(10),
        || muxing.0.lock().unwrap().len() == total_len,
    );

    let recording = outputs.stop_recording().expect("the recording stops");
    assert!(outputs.is_streaming(), "the stream goes on");
    let stopping = Instant::now();
    let report = outputs.stop_stream().expect("the stream stops");
    let stop_took = stopping.elapsed();
    let dropped = dropped_before_release.expect("the throttled destination dropped");
    println!(
        "fed {frames} frames in {fed_for:?} (slowest capture hand-off {slowest:?}); \
         throttled destination before its server read again: {dropped:?}; \
         the stream stopped in {stop_took:?}"
    );

    // The recording: every frame, from 0, in order.
    assert_eq!(recording.state, RecordingState::Stopped);
    assert_eq!(recording.sent, total);
    let written = muxing.0.lock().unwrap().clone();
    assert_eq!(written.len(), total_len);
    assert!(written[0].1, "the file starts with a keyframe");
    assert!(written
        .iter()
        .enumerate()
        .all(|(index, &(dts, _))| dts == i64::try_from(index).unwrap()));

    let status = |id: u64| {
        *report
            .destinations
            .iter()
            .find(|status| status.destination.get() == id)
            .unwrap()
    };
    // Healthy: every frame the pipeline made since it went live, no drop:
    // the loop's frames, and any fed while going live from a keyframe on.
    let healthy_status = status(HEALTHY);
    assert_eq!(healthy_status.status, LinkStatus::Stopped);
    assert_eq!(healthy_status.counters.dropped_frames(), 0);
    let sent = healthy_status.counters.video_frames_sent;
    assert!(
        (frames..=total).contains(&sent),
        "{sent} of {frames}..={total}"
    );
    let sessions = healthy.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    assert_eq!(coded(&sessions[0]).len(), usize::try_from(sent).unwrap());
    let names = sessions[0].command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);

    // Throttled: dropped groups of pictures, no disposable frame (the
    // encoder marks none), resumed on the same connection.
    assert!(dropped.dropped_gop > 0, "{dropped:?}");
    assert!(dropped.congestion_events > 0, "{dropped:?}");
    assert_eq!(dropped.dropped_disposable, 0);
    let throttled_status = status(THROTTLED);
    assert_eq!(throttled_status.status, LinkStatus::Stopped);
    assert_eq!(throttled_status.counters.reconnects, 0);
    let sessions = throttled.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    let received = coded(&sessions[0]);
    let released_ms = u32::try_from(released_at.unwrap() * 1_000 / 30).unwrap();
    let after: Vec<&&Message> = received
        .iter()
        .filter(|message| message.timestamp >= released_ms)
        .collect();
    assert!(
        after.len() >= 30,
        "{} frames after the release",
        after.len()
    );
    println!(
        "throttled destination: {} of {frames} frames received, {} of them after its server read again",
        received.len(),
        after.len()
    );
    assert!(received.len() < total_len, "it dropped some");
    // Wherever frames are missing, the next one is a keyframe (FLV tag
    // 0x17), so a player never decodes past a gap.
    let mut gaps = 0;
    for pair in received.windows(2) {
        if pair[1].timestamp > pair[0].timestamp + 34 {
            gaps += 1;
            assert_eq!(pair[1].payload[0], 0x17, "a gap ends on a keyframe");
        }
    }
    assert!(gaps > 0, "the drops left a gap");

    // Refusing: failed, after its one retry.
    assert_eq!(
        status(REFUSING).status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionRefused
        }
    );

    // One capture and one encoder for everything; the recording started it.
    assert_eq!(launcher.capture.opens.load(Ordering::SeqCst), 1);
    assert_eq!(launcher.encoding.opens.load(Ordering::SeqCst), 1);
    assert_eq!(*launcher.rates.lock().unwrap(), [ProgramRate::Recording]);
    assert!(stop_took < Duration::from_secs(2), "{stop_took:?}");
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
}

#[test]
fn a_recording_whose_disk_stalls_is_cut_off_and_the_rtmp_stream_keeps_every_frame() {
    let healthy = FakeRtmp::start(vec![Behavior::default()]);
    let service = StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
        StreamingConfig {
            status_interval: Duration::from_millis(100),
            idle_interval: Duration::from_millis(50),
            ..StreamingConfig::DEFAULT
        },
    );
    let launcher = Arc::new(Launcher::default());
    let muxing = Arc::new(StallingMuxing {
        block_at: 10,
        ..StallingMuxing::default()
    });
    // A short limit keeps the frames the stall holds back, which reach
    // the server in one burst once the recording is cut off, well under
    // the lane's drop level.
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::clone(&muxing) as Arc<dyn MuxingPort>,
    )
    .with_recording_stall(Duration::from_millis(300));

    // Live first, then Record joins the stream's encoder.
    let target = vec![resolved(HEALTHY, healthy.url("rtmp", "127.0.0.1", "live"))];
    outputs
        .start_stream(Some(6_000), |layout| service.start(target, layout))
        .expect("the stream starts");
    wait_until("the server to accept", Duration::from_secs(10), || {
        matches!(status_of(&service, HEALTHY).status, LinkStatus::Live { .. })
    });
    let recording = outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");

    // In real time: the file takes 10 packets, then its queue fills, the
    // fan-out waits the stall limit and cuts the recording off.
    let started = Instant::now();
    let mut frames = 0_u64;
    while recording.ended().is_none() || frames < 150 {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "after {frames} frames the recording still runs"
        );
        assert!(launcher.capture.feed_one(), "the capture is open");
        frames += 1;
        let next = started + Duration::from_millis(frames * 1_000 / 30);
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    assert_eq!(recording.ended(), Some(RecordingEnd::Stalled));
    assert_eq!(
        status_of(&service, HEALTHY).counters.dropped_frames(),
        0,
        "the stream never noticed"
    );

    // The disk comes back: the file keeps what its queue held, in order.
    muxing.gate.release();
    let report = outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Failed, "{report:?}");
    let written = muxing.written.lock().unwrap().clone();
    assert!(written.len() > 10, "{} packets written", written.len());
    assert!(written.len() < usize::try_from(frames).unwrap());
    assert!(written[0].1, "the file starts with a keyframe");
    let first = written[0].0;
    assert!(written
        .iter()
        .enumerate()
        .all(|(index, &(dts, _))| dts == first + i64::try_from(index).unwrap()));

    // The stream: every frame fed, none dropped, on one connection.
    let stream = outputs.stop_stream().expect("the stream stops");
    let status = stream.destinations[0];
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.dropped_frames(), 0);
    assert_eq!(status.counters.reconnects, 0);
    assert_eq!(status.counters.video_frames_sent, frames);
    let sessions = healthy.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    assert_eq!(coded(&sessions[0]).len(), usize::try_from(frames).unwrap());
    assert_eq!(launcher.encoding.opens.load(Ordering::SeqCst), 1);
}
