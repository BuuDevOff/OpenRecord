//! Soak of the whole recording path: capture, canvas, encoder, fan-out,
//! two sound tracks, a file split into parts with its recovery journal,
//! and the replay buffer, over hours of simulated time.
//!
//! The stages are the application's own ([`ProgramOutputs`], the audio
//! gate and the encode hub, the replay on the pipeline's packet store),
//! with the shipped FLAC encoder, the Matroska writer, the recording
//! files and the journals. The test stands in for the devices: a capture
//! and an audio engine fed by hand on a simulated timeline, as fast as the
//! pipeline takes it, and an H.264 encoder that keeps 13 pictures back as
//! rav1e's look-ahead does.
//!
//! - The long run records [`MINUTES`] simulated minutes in parts of one
//!   minute, saves the replay between two readings, and reads the live
//!   heap (counted by the allocator), the private memory, the handles and
//!   the threads of the process [`READINGS`] times, each time once the
//!   file and the replay have what was fed. Once the replay has let its
//!   first pictures go, none may go above what the first minutes held by
//!   more than a small slack. The ignored variant simulates
//!   `OPENRECORD_SOAK_SIMULATED_MINUTES` (240 by default).
//! - The stalled run blocks the file's writes while the source goes on:
//!   the pictures and the packets alive at once stay under the sum of the
//!   queues' capacities, and the source drops the rest.
//!
//! No assertion depends on the machine's speed: every wait is for the
//! thing it counts.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MeterReading, MixPlan, TapConfig, TapId,
};
use openrecord_application::ports::capture::{
    CaptureError, CaptureSourceId, CapturedAudioFrame, CapturedVideoFrame, PermissionKind,
    PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncodedPacket,
    EncoderError, EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Checkpoint, Container, ContainerWriter, DataSync, MuxError, MuxSink, MuxSummary, MuxingPort,
    SyncWrite, TrackConfig, TrackIndex,
};
use openrecord_application::ports::packet_store::{
    MediumError, PacketMedium, PacketMediumSource, StoreNeeds,
};
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::ports::streaming::NalFraming;
use openrecord_application::services::audio_encode_hub::AudioEncodeHub;
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::packet_store::hook::{HookSettings, StoreHook};
use openrecord_application::services::packet_store::MemoryMedium;
use openrecord_application::services::program_output::{
    ProgramAudio, ProgramLauncher, ProgramOutputs, ProgramPipeline, ProgramPlan, ProgramRate,
    RecordingSplit, RecordingTarget,
};

use openrecord_application::services::recording::{
    RecordingOutput, SplitLimits, CANVAS_QUEUE_CAPACITY,
};
use openrecord_application::services::recording_audio::{
    AudioRecordingPlan, AudioTrackPlan, RecordingAudio,
};
use openrecord_application::services::replay_buffer::{ReplayBuffer, ReplaySettings};
use openrecord_application::ApplicationError;
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::ids::AudioTrackId;
use openrecord_domain::recording::RecordingState;
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat,
    SampleFormat, Timestamp, VideoFrame,
};
use openrecord_muxing::Muxer;
use openrecord_platform::SystemResourceMonitor;
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_container, journal_path_for, JournalHeader,
};

// --- the counting allocator ------------------------------------------------

struct CountingAllocator;

static LIVE_BYTES: AtomicI64 = AtomicI64::new(0);

fn count(bytes: usize, sign: i64) {
    LIVE_BYTES.fetch_add(
        sign * i64::try_from(bytes).unwrap_or(i64::MAX),
        Ordering::Relaxed,
    );
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches an atomic, which never allocates.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size(), 1);
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size(), 1);
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(layout.size(), -1);
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(layout.size(), -1);
        count(new_size, 1);
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// The tests measure the whole process: one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

// --- what is recorded ------------------------------------------------------

/// Simulated minutes of the run in every CI job.
const MINUTES: i64 = 10;
/// Readings over a run, whatever its length.
const READINGS: i64 = 10;
/// Readings at the start that say what the pipeline holds once warm.
const WARM: usize = 3;

const FPS: i64 = 30;
const RATE: u32 = 48_000;
/// Samples per channel of an engine block: 10 ms.
const BLOCK: i64 = 480;
const BLOCKS_PER_SECOND: i64 = 100;
/// Frames between keyframes: two seconds, as the app records.
const GOP: i64 = 2 * FPS;
/// Pictures the encoder keeps back, as rav1e's look-ahead does.
const HELD_PICTURES: usize = 13;
const PACKET_QUEUE: usize = 64;
/// The replay's memory: small enough for it to wrap within a few minutes.
const REPLAY_BYTES: u64 = ReplaySettings::MIN_BYTES;

/// Live heap allowed above the warm readings, which are taken with nothing
/// on its way: five sound packets of 24 KB each, as how many play after the
/// newest video packet depends on where their edges fall; and one segment
/// of the replay's memory, 128 KB, which a reading may find in use or not.
const HEAP_SLACK: u64 = 2 * 128 * 1024;
/// What the recording's own list keeps of each part it closed.
const BYTES_PER_PART: u64 = 512;
/// Private memory allowed above the warm readings: what the system's
/// allocator keeps for itself.
const MEMORY_SLACK: u64 = 16 * 1024 * 1024;
/// Handles and threads allowed above the warm readings: the part being
/// closed while the next one is open.
const HANDLE_SLACK: u64 = 6;
const THREAD_SLACK: u64 = 2;

const CANVAS: CanvasFormat = CanvasFormat {
    width: 16,
    height: 16,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

const AVCC: &[u8] = &[
    0x01, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0x00, 0x04, 0x67, 0x42, 0xC0, 0x1E, 0x01, 0x00, 0x02, 0x68,
    0xCE,
];

// --- capture ---------------------------------------------------------------

type FrameSender = Arc<Mutex<Option<Sender<CapturedVideoFrame>>>>;

#[derive(Debug, Default)]
struct ManualCapture {
    sender: FrameSender,
    next: AtomicI64,
}

impl ManualCapture {
    fn next_frame(&self) -> CapturedVideoFrame {
        let pts = FrameRate::FPS_30.pts(self.next.fetch_add(1, Ordering::SeqCst));
        CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 1,
                height: 1,
                stride: 4,
                data: Arc::from([0_u8; 4]),
                color_space: ColorSpace::SRGB,
                pts,
            },
            source: CaptureSourceId::new("test:soak"),
            capture_pts: pts,
            dropped_since_last: 0,
        }
    }

    fn sender(&self) -> Sender<CapturedVideoFrame> {
        self.sender.lock().unwrap().clone().expect("captured")
    }

    /// Send one frame, waiting for room.
    fn feed(&self) {
        self.sender()
            .send(self.next_frame())
            .expect("the pipeline takes frames");
    }

    /// Offer one frame as a live source does; whether it was taken.
    fn offer(&self) -> bool {
        self.sender().try_send(self.next_frame()).is_ok()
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

// --- canvas: a new picture for each frame, counted while it is alive -------

/// The canvas pictures alive, and the most there were at once.
#[derive(Debug, Default)]
struct Pictures {
    alive: Mutex<VecDeque<Weak<[u8]>>>,
    peak: AtomicUsize,
}

impl Pictures {
    fn add(&self, picture: &Arc<[u8]>) {
        let mut alive = self.alive.lock().unwrap();
        alive.push_back(Arc::downgrade(picture));
        alive.retain(|picture| picture.strong_count() > 0);
        self.peak.fetch_max(alive.len(), Ordering::SeqCst);
    }
}

#[derive(Debug)]
struct NewPicture(Arc<Pictures>);

impl FrameConverter for NewPicture {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let data: Arc<[u8]> = Arc::from([16_u8; 16 * 16 * 3 / 2]);
        self.0.add(&data);
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data,
            color_space: CANVAS.color_space,
            pts: frame.pts(),
        })
    }
}

// --- encoders ---------------------------------------------------------------

/// The video packets alive, and the most there were at once.
#[derive(Debug, Default)]
struct Packets {
    alive: AtomicUsize,
    peak: AtomicUsize,
}

/// A payload that is counted until its last reference is gone.
struct Payload {
    data: Vec<u8>,
    packets: Arc<Packets>,
}

impl Payload {
    fn bytes(data: Vec<u8>, packets: &Arc<Packets>) -> Bytes {
        let alive = packets.alive.fetch_add(1, Ordering::SeqCst) + 1;
        packets.peak.fetch_max(alive, Ordering::SeqCst);
        Bytes::from_owner(Self {
            data,
            packets: Arc::clone(packets),
        })
    }
}

impl AsRef<[u8]> for Payload {
    fn as_ref(&self) -> &[u8] {
        &self.data
    }
}

impl Drop for Payload {
    fn drop(&mut self) {
        self.packets.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

/// H.264 packets of plausible sizes, [`HELD_PICTURES`] pictures late.
#[derive(Debug)]
struct LateEncoder {
    config: VideoEncoderConfig,
    held: VecDeque<(VideoFrame, bool)>,
    since_keyframe: i64,
    requested: bool,
    packets: Arc<Packets>,
    fed: Arc<AtomicI64>,
}

impl LateEncoder {
    fn take(&mut self, keep: usize, out: &mut Vec<EncodedPacket>) {
        while self.held.len() > keep {
            let Some((picture, keyframe)) = self.held.pop_front() else {
                return;
            };
            let size: u32 = if keyframe { 4_000 } else { 300 };
            let mut data = size.to_be_bytes().to_vec();
            data.push(if keyframe { 0x65 } else { 0x41 });
            data.resize(size as usize + 4, 0x5A);
            out.push(EncodedPacket {
                video_codec: Some(VideoCodec::H264),
                framing: PacketFraming::LengthPrefixed4,
                data: Payload::bytes(data, &self.packets),
                pts: picture.pts(),
                dts: picture.pts(),
                is_keyframe: keyframe,
            });
        }
    }
}

impl VideoEncoder for LateEncoder {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        let keyframe = self.requested || self.since_keyframe % GOP == 0;
        self.since_keyframe = if keyframe { 1 } else { self.since_keyframe + 1 };
        self.requested = false;
        self.held.push_back((frame.clone(), keyframe));
        self.fed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.take(HELD_PICTURES, out);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.take(0, out);
        Ok(())
    }

    fn request_keyframe(&mut self) {
        self.requested = true;
    }

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(AVCC))
    }
}

/// What went through the stages behind the video encoder.
#[derive(Debug, Default)]
struct Passed {
    /// Samples per channel the sound encoders took, every track together,
    /// counted once the packets they made are.
    samples: AtomicI64,
    /// Packets the sound encoders made.
    sound: AtomicI64,
    /// Packets written into containers.
    written: AtomicI64,
}

/// One of the app's own sound encoders, counted.
struct CountedEncoder {
    inner: Box<dyn AudioEncoder + Send>,
    passed: Arc<Passed>,
    /// Samples taken since the last packets were counted.
    taken: i64,
}

impl std::fmt::Debug for CountedEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CountedEncoder").finish_non_exhaustive()
    }
}

impl CountedEncoder {
    /// Count the packets among `made`, then the samples behind them.
    fn count(&mut self, made: usize) {
        let made = i64::try_from(made).unwrap();
        self.passed.sound.fetch_add(made, Ordering::SeqCst);
        let taken = std::mem::take(&mut self.taken);
        self.passed.samples.fetch_add(taken, Ordering::SeqCst);
    }
}

impl AudioEncoder for CountedEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        self.inner.feed(frame)?;
        self.taken += i64::from(frame.samples_per_channel);
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        self.inner.drain(out)?;
        self.count(out.len() - before);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        let before = out.len();
        self.inner.flush(out)?;
        self.count(out.len() - before);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        self.inner.config()
    }

    fn codec_config(&self) -> Option<Bytes> {
        self.inner.codec_config()
    }

    fn delay_samples(&self) -> u32 {
        self.inner.delay_samples()
    }
}

/// The app's own containers, counting what is written.
struct CountedMuxer {
    inner: Muxer,
    passed: Arc<Passed>,
}

impl MuxingPort for CountedMuxer {
    fn supported_containers(&self) -> Vec<Container> {
        self.inner.supported_containers()
    }

    fn open(
        &self,
        container: Container,
        tracks: Vec<TrackConfig>,
        sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        Ok(Box::new(CountedWriter {
            inner: self.inner.open(container, tracks, sink)?,
            passed: Arc::clone(&self.passed),
        }))
    }
}

#[derive(Debug)]
struct CountedWriter {
    inner: Box<dyn ContainerWriter>,
    passed: Arc<Passed>,
}

impl ContainerWriter for CountedWriter {
    fn write_packet(&mut self, track: TrackIndex, packet: &EncodedPacket) -> Result<(), MuxError> {
        self.inner.write_packet(track, packet)?;
        self.passed.written.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn finish(&mut self) -> Result<MuxSummary, MuxError> {
        self.inner.finish()
    }

    fn checkpoint(&self) -> Checkpoint {
        self.inner.checkpoint()
    }

    fn sync(&mut self) -> Result<(), MuxError> {
        self.inner.sync()
    }

    fn sync_handle(&self) -> Result<Option<Box<dyn DataSync>>, MuxError> {
        self.inner.sync_handle()
    }
}

/// [`LateEncoder`]s for the video, the app's own encoders for the sound.
struct Encoding {
    audio: AudioCodecRegistry,
    packets: Arc<Packets>,
    fed: Arc<AtomicI64>,
    passed: Arc<Passed>,
}

#[async_trait]
impl EncodingPort for Encoding {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        Ok(Box::new(LateEncoder {
            config,
            held: VecDeque::new(),
            since_keyframe: 0,
            requested: false,
            packets: Arc::clone(&self.packets),
            fed: Arc::clone(&self.fed),
        }))
    }

    async fn open_audio_encoder(
        &self,
        backend: &BackendId,
        config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Ok(Box::new(CountedEncoder {
            inner: self.audio.open_audio_encoder(backend, config).await?,
            passed: Arc::clone(&self.passed),
            taken: 0,
        }))
    }
}

// --- the audio engine -------------------------------------------------------

/// Taps that deliver the blocks the test feeds: a quiet ramp, stamped on
/// the simulated timeline.
#[derive(Debug, Default)]
struct ManualEngine {
    taps: Mutex<Vec<Sender<CapturedAudioFrame>>>,
    fed: AtomicI64,
}

impl ManualEngine {
    /// Feed every tap `blocks` blocks, waiting for room.
    fn feed(&self, blocks: i64) {
        #[allow(clippy::cast_precision_loss)]
        let data: Vec<u8> = (0..BLOCK)
            .flat_map(|n| [n as f32 / 9_600.0; 2])
            .flat_map(f32::to_le_bytes)
            .collect();
        let taps = self.taps.lock().unwrap();
        for _ in 0..blocks {
            let at = self.fed.fetch_add(BLOCK, Ordering::SeqCst);
            let pts = Timestamp::new(at, RATE);
            // New memory for each block, as an engine gives.
            let data: Arc<[u8]> = Arc::from(data.as_slice());
            for tap in taps.iter() {
                let block = CapturedAudioFrame {
                    frame: AudioFrame {
                        format: SampleFormat::F32Interleaved,
                        layout: ChannelLayout::Stereo,
                        sample_rate: RATE,
                        samples_per_channel: u32::try_from(BLOCK).unwrap(),
                        data: Arc::clone(&data),
                        pts,
                    },
                    source: CaptureSourceId::new("test:tap"),
                    capture_pts: pts,
                    dropped_since_last: 0,
                };
                tap.send(block).expect("the tap is read");
            }
        }
    }

    fn drained(&self) -> bool {
        self.taps.lock().unwrap().iter().all(Sender::is_empty)
    }
}

#[derive(Debug)]
struct NoMeters;

impl AudioMeterSource for NoMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

impl AudioEnginePort for ManualEngine {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(&self, tap: TapId, config: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        let (sender, frames) = bounded(config.queue_blocks);
        self.taps.lock().unwrap().push(sender);
        Ok(AudioTapStream {
            tap,
            sample_rate: RATE,
            layout: ChannelLayout::Stereo,
            frames,
        })
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(NoMeters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }
}

/// The recording's and the replay's: the one container that takes FLAC.
const CONTAINER: Container = Container::Mkv;

/// Two stereo FLAC tracks, both recorded.
fn sound(engine: &Arc<ManualEngine>, encoding: &Arc<Encoding>) -> ProgramAudio {
    let (backend, frame_samples) =
        AudioCodecRegistry::lossless_backend(AudioCodec::Flac, 16).expect("FLAC");
    let tracks: Vec<AudioTrackPlan> = (1..=2_u64)
        .map(|number| AudioTrackPlan {
            tap: TapId::Track(AudioTrackId::from_raw(number)),
            name: format!("Track {number}"),
            language: *b"und",
            default: number == 1,
            encoder: AudioEncoderConfig {
                codec: AudioCodec::Flac,
                sample_rate: RATE,
                channels: 2,
                bitrate_kbps: 0,
            },
            frame_samples,
        })
        .collect();
    ProgramAudio {
        recorded: tracks.len(),
        audio: RecordingAudio {
            plan: AudioRecordingPlan::new(backend, tracks),
            engine: Arc::clone(engine) as Arc<dyn AudioEnginePort>,
            hub: Arc::new(AudioEncodeHub::new(
                Arc::clone(encoding) as Arc<dyn EncodingPort>
            )),
        },
        streamed: None,
        routed: None,
        kept: Vec::new(),
    }
}

// --- the outputs ------------------------------------------------------------

/// Where the pipeline's packet store keeps the replay: its cap, in memory,
/// as the app gives it.
#[derive(Debug)]
struct ReplayMemory;

impl PacketMediumSource for ReplayMemory {
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError> {
        Err(MediumError::Failed("asked without needs".into()))
    }

    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        let replay = needs
            .replay
            .ok_or_else(|| MediumError::Failed("only a replay is on".into()))?;
        Ok(Box::new(MemoryMedium::new(replay.max_bytes)))
    }
}

struct Launcher {
    capture: Arc<ManualCapture>,
    encoding: Arc<Encoding>,
    engine: Option<Arc<ManualEngine>>,
    clock: Arc<ManualMediaClock>,
    pictures: Arc<Pictures>,
}

impl ProgramLauncher for Launcher {
    fn setup(&self) -> Result<String, String> {
        Ok("Soak".into())
    }

    fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
        let plan = ProgramPlan {
            source: descriptor(),
            capture: VideoCaptureConfig {
                frame_rate: FrameRate::FPS_30,
                frame_queue_capacity: 4,
                ..VideoCaptureConfig::default()
            },
            encoder_backend: BackendId::new("late"),
            encoder: VideoEncoderConfig {
                codec: VideoCodec::H264,
                input_pixel_format: CANVAS.pixel_format,
                width: CANVAS.width,
                height: CANVAS.height,
                frame_rate: FrameRate::FPS_30,
                color_space: CANVAS.color_space,
                rate_control: RateControlMode::ConstantQuality { quality: 23 },
                gop: GopConfig {
                    keyframe_interval_frames: u32::try_from(GOP).unwrap(),
                    max_b_frames: 0,
                    scene_cut_detection: false,
                },
                preset: QualityPreset::Balanced,
                latency: LatencyMode::LowLatency,
            },
            repeat_after: None,
            nal_framing: NalFraming::LengthPrefixed,
            packet_queue_capacity: PACKET_QUEUE,
            drain_timeout: Duration::from_secs(60),
        };
        let sound = self
            .engine
            .as_ref()
            .map(|engine| sound(engine, &self.encoding));
        block_on(ProgramPipeline::start_with_audio(
            plan,
            sound,
            Arc::clone(&self.clock) as Arc<dyn MediaClock>,
            self.capture.as_ref(),
            self.encoding.as_ref(),
            Box::new(NewPicture(Arc::clone(&self.pictures))),
        ))
        .map_err(|error| error.to_string())
    }
}

/// The app's outputs over the stand-ins.
struct Rig {
    capture: Arc<ManualCapture>,
    engine: Arc<ManualEngine>,
    clock: Arc<ManualMediaClock>,
    fed: Arc<AtomicI64>,
    pictures: Arc<Pictures>,
    packets: Arc<Packets>,
    passed: Arc<Passed>,
    outputs: ProgramOutputs,
}

impl Rig {
    fn new(with_sound: bool) -> Self {
        let capture = Arc::new(ManualCapture::default());
        let engine = Arc::new(ManualEngine::default());
        let clock = Arc::new(ManualMediaClock::new());
        let fed = Arc::new(AtomicI64::new(0));
        let pictures = Arc::new(Pictures::default());
        let packets = Arc::new(Packets::default());
        let passed = Arc::new(Passed::default());
        let launcher = Launcher {
            capture: Arc::clone(&capture),
            encoding: Arc::new(Encoding {
                audio: AudioCodecRegistry::new(),
                packets: Arc::clone(&packets),
                fed: Arc::clone(&fed),
                passed: Arc::clone(&passed),
            }),
            engine: with_sound.then(|| Arc::clone(&engine)),
            clock: Arc::clone(&clock),
            pictures: Arc::clone(&pictures),
        };
        let outputs = ProgramOutputs::new(
            Arc::new(launcher),
            Arc::new(CountedMuxer {
                inner: Muxer::default(),
                passed: Arc::clone(&passed),
            }) as Arc<dyn MuxingPort>,
        );
        Self {
            capture,
            engine,
            clock,
            fed,
            pictures,
            packets,
            passed,
            outputs,
        }
    }

    /// Record one simulated second, and wait until the encoders have
    /// taken it.
    fn second(&self) {
        self.engine.feed(BLOCKS_PER_SECOND);
        for _ in 0..FPS {
            self.capture.feed();
        }
        self.clock.advance(Duration::from_secs(1));
        self.taken();
    }

    /// [`Self::second`], and wait until nothing fed is on its way. The last
    /// picture comes once all the rest is through: the pipeline keeps the
    /// sound that comes after the pictures it plays with until the next one
    /// (ADR-0340), up to a second of it here when the sound encoders are
    /// late.
    fn second_at_rest(&self, store: &StoreHook) {
        self.engine.feed(BLOCKS_PER_SECOND);
        for _ in 1..FPS {
            self.capture.feed();
        }
        self.clock.advance(Duration::from_secs(1));
        self.settle(store);
        self.capture.feed();
        self.settle(store);
    }

    /// Wait until the video encoder has taken the pictures sent and the
    /// pipeline the sound.
    fn taken(&self) {
        let sent = self.capture.next.load(Ordering::SeqCst);
        wait_until("the encoders to take what was fed", || {
            self.fed.load(Ordering::SeqCst) >= sent && self.engine.drained()
        });
    }

    /// Wait until nothing fed so far is on its way: the sound encoders took
    /// the sound of every picture the video encoder took, and each packet
    /// made is in the file and in the replay's store, or was refused by the
    /// store. What a late writer leaves in the queues is bounded, but not
    /// what the readings are for.
    fn settle(&self, store: &StoreHook) {
        self.taken();
        let pictures = self.fed.load(Ordering::SeqCst);
        let tracks = i64::try_from(self.engine.taps.lock().unwrap().len()).unwrap();
        let samples = tracks * pictures * i64::from(RATE) / FPS;
        wait_until("the sound to be encoded", || {
            self.passed.samples.load(Ordering::SeqCst) >= samples
        });
        let made = pictures - i64::try_from(HELD_PICTURES).unwrap()
            + self.passed.sound.load(Ordering::SeqCst);
        wait_until("the file to have every packet", || {
            self.passed.written.load(Ordering::SeqCst) >= made
        });
        let written = self.passed.written.load(Ordering::SeqCst);
        assert_eq!(written, made, "each packet written once");
        wait_until("the replay to have every packet", || {
            let status = store.status();
            let stored = status.store.map_or(0, |store| store.packets);
            i64::try_from(stored + status.dropped).unwrap() >= made
        });
    }

    /// The canvas pictures alive at once: those in the queue to the
    /// encoder, those the encoder keeps, and one each in the hands of the
    /// canvas's pacer, its converter and the encode loop.
    fn check_pictures(&self) {
        let peak = self.pictures.peak.load(Ordering::SeqCst);
        let bound = CANVAS_QUEUE_CAPACITY + HELD_PICTURES + 3;
        println!("pictures alive at once: {peak} of {bound}");
        assert!(peak <= bound, "{peak} pictures alive at once, {bound} fit");
    }
}

/// Wait until `done` holds. The limit is only there for a pipeline that
/// is stuck.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// A temporary folder of this process, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("openrecord-soak-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn part(folder: &Path, number: u32) -> PathBuf {
    folder.join(format!("part-{number}.mkv"))
}

/// Part `number` of the recording with its journal, as the app opens it.
fn output(folder: &Path, number: u32) -> io::Result<RecordingOutput> {
    let path = part(folder, number);
    let file = create_recording_file(&path)?;
    let journal = create_journal_file(
        &path,
        &JournalHeader {
            session: 1,
            media: format!("part-{number}.mkv"),
            container: journal_container(CONTAINER).to_owned(),
        },
    )?;
    Ok(RecordingOutput {
        sink: Box::new(file),
        journal: Some(Box::new(journal)),
    })
}

// --- what is measured -------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Reading {
    heap: u64,
    memory: Option<u64>,
    handles: Option<u64>,
    threads: Option<u64>,
}

/// The system's counters, and the heap they take to read: on Windows a
/// buffer for the GPU counters of every process of the machine, which
/// grows when others start.
struct Monitor {
    system: SystemResourceMonitor,
    held: i64,
}

impl Monitor {
    fn new() -> Self {
        let mut monitor = Self {
            system: SystemResourceMonitor::new(),
            held: 0,
        };
        // The first sample opens the system's own counters.
        let _ = monitor.memory();
        monitor
    }

    /// The private memory of the process.
    fn memory(&mut self) -> Option<u64> {
        let before = LIVE_BYTES.load(Ordering::Relaxed);
        let memory = self.system.sample().process_memory_bytes;
        self.held += LIVE_BYTES.load(Ordering::Relaxed) - before;
        memory
    }

    /// What the process holds, the monitor aside. Nothing else may be at
    /// work meanwhile.
    fn read(&mut self) -> Reading {
        let heap = LIVE_BYTES.load(Ordering::Relaxed) - self.held;
        Reading {
            heap: u64::try_from(heap).unwrap_or(0),
            memory: self.memory(),
            handles: self.system.open_handles(),
            threads: threads(),
        }
    }
}

/// Threads of this process.
#[cfg(windows)]
fn threads() -> Option<u64> {
    use std::ffi::c_void;

    /// `THREADENTRY32`.
    #[repr(C)]
    #[derive(Default)]
    struct ThreadEntry {
        size: u32,
        usage: u32,
        thread: u32,
        process: u32,
        base_priority: i32,
        delta_priority: i32,
        flags: u32,
    }

    /// `TH32CS_SNAPTHREAD`.
    const THREADS: u32 = 4;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> *mut c_void;
        fn Thread32First(snapshot: *mut c_void, entry: *mut ThreadEntry) -> i32;
        fn Thread32Next(snapshot: *mut c_void, entry: *mut ThreadEntry) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    let mut entry = ThreadEntry {
        size: u32::try_from(size_of::<ThreadEntry>()).ok()?,
        ..ThreadEntry::default()
    };
    // SAFETY: takes no pointer; the snapshot it returns is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(THREADS, 0) };
    if snapshot.addr() == usize::MAX {
        return None;
    }
    let own = std::process::id();
    let mut found = 0;
    // SAFETY: `snapshot` is open and `entry` is a live `THREADENTRY32`
    // whose size is set.
    let mut more = unsafe { Thread32First(snapshot, &raw mut entry) } != 0;
    while more {
        found += u64::from(entry.process == own);
        // SAFETY: as above.
        more = unsafe { Thread32Next(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: `snapshot` is open and used no more.
    unsafe { CloseHandle(snapshot) };
    Some(found)
}

#[cfg(target_os = "linux")]
fn threads() -> Option<u64> {
    let tasks = std::fs::read_dir("/proc/self/task").ok()?;
    u64::try_from(tasks.count()).ok()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn threads() -> Option<u64> {
    None
}

/// Whether `series`, after its [`WARM`] first values, stays within `slack`
/// of the highest of them; both answers name the growth.
fn check_bounded(what: &str, series: &[u64], slack: u64) -> Result<String, String> {
    if series.len() <= WARM {
        return Err(format!("{what}: only {} readings", series.len()));
    }
    let (warm, later) = series.split_at(WARM);
    let warm = warm.iter().max().copied().unwrap_or_default();
    let worst = later.iter().max().copied().unwrap_or_default();
    let growth = worst.saturating_sub(warm);
    let summary = format!(
        "{what}: {warm} once warm, {worst} at most, growth {growth} of {slack} allowed; {series:?}"
    );
    if growth > slack {
        Err(summary)
    } else {
        Ok(summary)
    }
}

fn check(readings: &[Reading], parts: u64) {
    let of = |figure: fn(&Reading) -> Option<u64>| -> Vec<u64> {
        readings.iter().filter_map(figure).collect()
    };
    let mut failures = Vec::new();
    for (what, series, slack) in [
        (
            "live heap (bytes)",
            of(|reading| Some(reading.heap)),
            HEAP_SLACK + parts * BYTES_PER_PART,
        ),
        (
            "private memory (bytes)",
            of(|reading| reading.memory),
            MEMORY_SLACK,
        ),
        ("open handles", of(|reading| reading.handles), HANDLE_SLACK),
        ("threads", of(|reading| reading.threads), THREAD_SLACK),
    ] {
        if series.len() < readings.len() {
            println!("{what}: not read on this system, not checked");
            continue;
        }
        match check_bounded(what, &series, slack) {
            Ok(summary) => println!("{summary}"),
            Err(summary) => failures.push(summary),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// --- the tests ---------------------------------------------------------------

#[test]
fn the_check_passes_a_flat_series_and_fails_a_growing_one() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(check_bounded("flat", &[9, 10, 9, 10, 11, 9, 10], 1).is_ok());
    let growing: Vec<u64> = (0..12).map(|i| 100 + i).collect();
    let error = check_bounded("growing", &growing, 6).unwrap_err();
    assert!(error.contains("growth 9 of 6"), "{error}");
    assert!(check_bounded("short", &[1, 1, 1], 5).is_err());
}

fn long_run(minutes: i64) {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = Folder::new();
    let rig = Rig::new(true);
    let hook = Arc::new(StoreHook::new(
        Arc::new(ReplayMemory),
        HookSettings::default(),
    ));
    let replay = Arc::new(ReplayBuffer::new(
        ReplaySettings::new(5, REPLAY_BYTES).unwrap(),
    ));
    rig.outputs.set_store_hook(Some(Arc::clone(&hook)));
    rig.outputs.set_replay(Some(Arc::clone(&replay)));
    let next = {
        let folder = folder.0.clone();
        move |number: u32| {
            // The disk is not what is measured: only the last parts stay.
            if let Some(old) = number.checked_sub(2) {
                let _ = std::fs::remove_file(journal_path_for(&part(&folder, old)));
                let _ = std::fs::remove_file(part(&folder, old));
            }
            output(&folder, number)
        }
    };
    let mut monitor = Monitor::new();
    let started = Instant::now();
    rig.outputs
        .start_split_recording(
            RecordingTarget {
                container: CONTAINER,
                sync_policy: SyncPolicy::EveryCheckpoint,
                output: output(&folder.0, 1).unwrap(),
            },
            RecordingSplit {
                limits: SplitLimits {
                    max_bytes: None,
                    max_duration: Some(Duration::from_secs(60)),
                },
                next: Box::new(next),
            },
        )
        .expect("the recording starts");

    let every = minutes * 60 / READINGS;
    let mut readings = Vec::new();
    for second in 1..=minutes * 60 {
        if second % every == 0 {
            rig.second_at_rest(&hook);
            readings.push(monitor.read());
        } else {
            rig.second();
        }
        if second % every == every / 2 {
            let clip = folder.0.join("replay.mkv");
            let summary = rig
                .outputs
                .save_replay(CONTAINER, Box::new(std::fs::File::create(&clip).unwrap()))
                .expect("the save starts")
                .join()
                .expect("no panic")
                .expect("saved");
            assert!(summary.samples >= 150, "five seconds: {summary:?}");
            // The clip's packets are not the recording's.
            let clip_packets = i64::try_from(summary.samples).unwrap();
            rig.passed.written.fetch_sub(clip_packets, Ordering::SeqCst);
            std::fs::remove_file(&clip).unwrap();
        }
    }
    let ran = started.elapsed();
    let held = replay.status();
    let report = rig.outputs.stop_recording().expect("the recording stops");
    println!("{minutes} simulated minutes in {ran:?}; replay {held:?}");

    // It recorded what it was given, in parts of a minute.
    assert_eq!(report.state, RecordingState::Stopped);
    let frames = u64::try_from(minutes * 60 * FPS).unwrap();
    assert_eq!(report.sent, frames, "every frame recorded");
    let log = report.split.expect("a split recording lists its parts");
    let parts = log.files.len() as u64;
    assert!(
        parts >= u64::try_from(minutes).unwrap() - 1,
        "{parts} parts"
    );
    assert_eq!(log.open_failures, 0);
    assert_eq!(
        log.files.iter().map(|file| file.video_packets).sum::<u64>(),
        frames
    );
    assert!(log.files.iter().all(|file| file.audio_packets > 0));
    // Far more than its limit went through the replay.
    assert!(held.memory > 0 && held.memory <= REPLAY_BYTES, "{held:?}");
    check(&readings, parts);
    rig.check_pictures();
}

#[test]
fn a_long_split_recording_with_sound_and_a_replay_holds_no_more_at_the_end() {
    long_run(MINUTES);
}

/// `OPENRECORD_SOAK_SIMULATED_MINUTES` simulated minutes, 240 by default.
#[test]
#[ignore = "long: hours of simulated time; set OPENRECORD_SOAK_SIMULATED_MINUTES"]
fn hours_of_a_split_recording_with_sound_and_a_replay_hold_no_more_at_the_end() {
    let minutes = std::env::var("OPENRECORD_SOAK_SIMULATED_MINUTES")
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(240);
    long_run(minutes);
}

/// A disk whose writes wait while it is stalled.
#[derive(Debug, Default)]
struct Disk {
    stalled: Mutex<bool>,
    goes_on: Condvar,
    /// Whether a write waited.
    waited: AtomicBool,
}

impl Disk {
    fn set_stalled(&self, stalled: bool) {
        *self.stalled.lock().unwrap() = stalled;
        self.goes_on.notify_all();
    }
}

#[derive(Debug)]
struct StallingFile(Arc<Disk>);

impl Write for StallingFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut stalled = self.0.stalled.lock().unwrap();
        while *stalled {
            self.0.waited.store(true, Ordering::SeqCst);
            stalled = self.0.goes_on.wait(stalled).unwrap();
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for StallingFile {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_stalled_disk_fills_the_queues_and_no_more() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let rig = Rig::new(false);
    let disk = Arc::new(Disk::default());
    rig.outputs
        .start_recording(RecordingTarget {
            container: CONTAINER,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(StallingFile(Arc::clone(&disk))),
                journal: None,
            },
        })
        .expect("the recording starts");
    for _ in 0..GOP {
        rig.capture.feed();
    }
    disk.set_stalled(true);
    // A live source goes on: once every queue is full it can only drop,
    // so the frames refused in a row say when nothing moves any more.
    let (mut offered, mut refused) = (0_usize, 0_usize);
    let deadline = Instant::now() + Duration::from_secs(120);
    while refused < 1_000 {
        assert!(Instant::now() < deadline, "the queues never filled");
        offered += 1;
        if rig.capture.offer() {
            refused = 0;
        } else {
            refused += 1;
            std::thread::sleep(Duration::from_micros(200));
        }
    }
    assert!(disk.waited.load(Ordering::SeqCst), "a write waits");
    let packets = rig.packets.peak.load(Ordering::SeqCst);
    // The two queues, the fragment being written and the one being
    // gathered, and one packet in the hands of each of the three threads.
    let bound = 2 * PACKET_QUEUE + 2 * usize::try_from(GOP).unwrap() + 3;
    println!("{offered} offered; packets alive at once: {packets} of {bound}");
    assert!(
        packets <= bound,
        "{packets} packets alive at once, {bound} fit"
    );
    rig.check_pictures();

    disk.set_stalled(false);
    let report = rig.outputs.stop_recording().expect("the recording stops");
    assert_eq!(report.state, RecordingState::Stopped);
    assert_eq!(rig.packets.alive.load(Ordering::SeqCst), 0, "all let go");
}
