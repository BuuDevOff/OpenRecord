//! FLAC and PCM tracks in whole recordings (TASK.md 7.4b, ADR-0226):
//! the routing's codec choice, the recording plan, the in-repo FLAC and
//! PCM encoders, rav1e AV1 and the Matroska writer.
//!
//! - `flac_and_pcm_tracks_are_recorded_sample_for_sample` (every
//!   platform): five recorded tracks, FLAC of 16 and 24-bit samples and
//!   PCM of 16 and 24-bit integers and 32-bit floats, in mono, stereo
//!   and 5.1, go into one MKV file next to the video. A test engine
//!   delivers a known signal on every tap, stamped on the media clock.
//!   The file is read back with the crate's Matroska reader and FLAC
//!   decoder: every track spans the video to the sample and holds the
//!   signal from the video's first frame on, sample for sample, in its
//!   format. FFmpeg decodes the same samples when it is on `PATH` (else
//!   `SKIPPED`, unless `OPENRECORD_REQUIRE_FFMPEG=1`).
//! - `lossless_tracks_are_refused_by_name_outside_matroska` (every
//!   platform): the same routing in fragmented MP4 or WebM is refused
//!   with the sentence that names FLAC, before a capture, an encoder or
//!   a writer opens and before a byte is written.
//!
//! The file goes to the Cargo target temporary directory and is deleted
//! at the end.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::{bounded, Sender};
use futures::executor::block_on;
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MeterReading, MixPlan, TapConfig, TapId,
};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, CapturedAudioFrame, CapturedVideoFrame,
    PermissionKind, PermissionState, VideoCaptureConfig, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor,
    VideoSourceKind,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::encoding::{
    AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, EncoderError, EncodingPort,
    GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    Container, ContainerWriter, MuxError, MuxSink, MuxingPort, TrackConfig,
};
use openrecord_application::services::audio_encode_hub::AudioEncodeHub;
use openrecord_application::services::mux_loop::SyncPolicy;
use openrecord_application::services::recording::{
    Recording, RecordingError, RecordingOutput, RecordingPlan,
};
use openrecord_application::services::recording_audio::{AudioRecordingPlan, RecordingAudio};
use openrecord_application::ApplicationError;
use openrecord_audio_codecs::flac::decode::{decode_frame, read_stream_info};
use openrecord_audio_codecs::pcm::{PcmSample, I24};
use openrecord_audio_codecs::{AudioCodecRegistry, MF_AAC_BACKEND};
use openrecord_compositor::CpuConverter;
use openrecord_domain::audio_routing::{
    default_document, validate, AudioCodecChoice, RoutingDocument, TrackEncoding,
};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_encoding::Rav1eBackend;
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, MediaClock, PixelFormat, SampleFormat,
    SystemMediaClock, Timestamp, VideoFrame, NANOSECOND_TIME_BASE,
};
use openrecord_muxing::{scan_matroska, MatroskaScan, Muxer};
use openrecord_recovery::create_recording_file;

const RATE: u32 = 48_000;
const SIZE: (u32, u32) = (160, 90);
/// Samples per channel of a tap block: 10 ms.
const BLOCK: i64 = 480;
/// How far behind the media clock the test engine renders, in samples:
/// 30 ms, the audio engine's default latency.
const LATENCY: i64 = 1_440;

/// The recorded tracks: codec and layout, in file order.
const TRACKS: [(AudioCodecChoice, ChannelLayout); 5] = [
    (AudioCodecChoice::Flac16, ChannelLayout::Stereo),
    (AudioCodecChoice::Flac24, ChannelLayout::FivePointOne),
    (AudioCodecChoice::Pcm16, ChannelLayout::Mono),
    (AudioCodecChoice::Pcm24, ChannelLayout::Stereo),
    (AudioCodecChoice::PcmF32, ChannelLayout::Stereo),
];

/// The signal every tap carries: sample `n` of the media clock (at
/// 48 kHz) of `channel`, a tone of its own per channel plus a small
/// deterministic noise, so that every bit of a 24-bit sample matters.
fn signal(n: i64, channel: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let t = n as f64 / f64::from(RATE);
    #[allow(clippy::cast_precision_loss)]
    let freq = 220.0 + 110.0 * channel as f64;
    let mut hash = n.cast_unsigned().wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (channel as u64);
    hash ^= hash >> 29;
    hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash ^= hash >> 32;
    #[allow(clippy::cast_precision_loss)]
    let noise = ((hash % 20_001) as f64 - 10_000.0) * 1e-7;
    #[allow(clippy::cast_possible_truncation)]
    let value = (0.5 * (std::f64::consts::TAU * freq * t).sin() + noise) as f32;
    value
}

// ---------------------------------------------------------------------------
// A test engine: every tap carries the signal, stamped on the media clock
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct SignalEngine {
    clock: Arc<dyn MediaClock>,
    layouts: Vec<(TapId, ChannelLayout)>,
    feeders: Mutex<Vec<JoinHandle<()>>>,
    stop: Arc<AtomicBool>,
    opened: AtomicUsize,
}

impl SignalEngine {
    fn new(clock: &Arc<dyn MediaClock>, layouts: Vec<(TapId, ChannelLayout)>) -> Self {
        Self {
            clock: Arc::clone(clock),
            layouts,
            feeders: Mutex::new(Vec::new()),
            stop: Arc::new(AtomicBool::new(false)),
            opened: AtomicUsize::new(0),
        }
    }

    fn now_samples(clock: &dyn MediaClock) -> i64 {
        let ns = clock.now().as_nanos().unwrap();
        i64::try_from(i128::from(ns) * i128::from(RATE) / 1_000_000_000).unwrap()
    }
}

impl Drop for SignalEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for feeder in self.feeders.lock().unwrap().drain(..) {
            let _ = feeder.join();
        }
    }
}

/// Sends one block of the signal from sample `start` each time its end
/// is [`LATENCY`] old, until the tap is closed. `start` is read when the
/// tap opens: a feeder thread that a slow machine starts late would
/// otherwise begin its track after the video's first frame.
fn feed(
    mut start: i64,
    clock: &Arc<dyn MediaClock>,
    layout: ChannelLayout,
    sender: &Sender<CapturedAudioFrame>,
    stop: &AtomicBool,
) {
    let channels = usize::from(layout.channel_count());
    while !stop.load(Ordering::Acquire) {
        while start + BLOCK + LATENCY <= SignalEngine::now_samples(clock.as_ref()) {
            let mut data = Vec::with_capacity(usize::try_from(BLOCK).unwrap() * channels * 4);
            for n in start..start + BLOCK {
                for channel in 0..channels {
                    data.extend_from_slice(&signal(n, channel).to_le_bytes());
                }
            }
            let pts = Timestamp::new(start, RATE);
            let frame = CapturedAudioFrame {
                frame: AudioFrame {
                    format: SampleFormat::F32Interleaved,
                    layout,
                    sample_rate: RATE,
                    samples_per_channel: u32::try_from(BLOCK).unwrap(),
                    data: Arc::from(data),
                    pts,
                },
                source: CaptureSourceId::new("test.signal"),
                capture_pts: pts,
                dropped_since_last: 0,
            };
            if sender.send(frame).is_err() {
                return;
            }
            start += BLOCK;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[derive(Debug)]
struct Silent;

impl AudioMeterSource for Silent {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

impl AudioEnginePort for SignalEngine {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(&self, tap: TapId, _config: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        let layout = self
            .layouts
            .iter()
            .find(|(known, _)| *known == tap)
            .map(|(_, layout)| *layout)
            .ok_or(AudioEngineError::UnknownTap(tap))?;
        self.opened.fetch_add(1, Ordering::SeqCst);
        let (sender, frames) = bounded(100_000);
        let clock = Arc::clone(&self.clock);
        let stop = Arc::clone(&self.stop);
        // As the audio engine does, a tap starts with the block due next,
        // which began at least the latency before the tap opened. The
        // video's origin is its first frame's time rounded to the frame
        // grid, up to half a frame earlier: a tap that started at the
        // present would miss the origin when the first frame came at once.
        let start = (Self::now_samples(clock.as_ref()) - LATENCY).div_euclid(BLOCK) * BLOCK;
        self.feeders
            .lock()
            .unwrap()
            .push(std::thread::spawn(move || {
                feed(start, &clock, layout, &sender, &stop);
            }));
        Ok(AudioTapStream {
            tap,
            sample_rate: RATE,
            layout,
            frames,
        })
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(Silent)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }
}

/// The default document recording its first five tracks in [`TRACKS`].
fn lossless_document() -> RoutingDocument {
    let mut document = default_document();
    for (index, (codec, layout)) in TRACKS.into_iter().enumerate() {
        let track = document.tracks[index].id;
        if document.tracks[index].layout != layout {
            let command = document.set_track_layout_command(track, layout).unwrap();
            command.apply(&mut document).unwrap();
        }
        let entry = document
            .routes
            .recording
            .iter_mut()
            .find(|entry| entry.track == track)
            .expect("the default routing records its first tracks");
        entry.encoding = TrackEncoding {
            codec,
            bitrate_kbps: codec.default_bitrate_kbps(layout).unwrap(),
        };
    }
    let kept: Vec<_> = document.tracks[..TRACKS.len()]
        .iter()
        .map(|t| t.id)
        .collect();
    document
        .routes
        .recording
        .retain(|entry| kept.contains(&entry.track));
    assert_eq!(document.routes.recording.len(), TRACKS.len());
    document.routes.streaming = None;
    validate(&document).expect("the lossless routing is valid");
    document
}

/// The recording's audio: the recorded tracks of `document`, lossless
/// ones through the registry's encoder of their sample format.
fn audio(
    document: &RoutingDocument,
    engine: Arc<SignalEngine>,
    encoders: Arc<dyn EncodingPort>,
) -> RecordingAudio {
    let routing = validate(document).unwrap();
    let mut plan = AudioRecordingPlan::from_routing_with(
        &routing,
        BackendId::new(MF_AAC_BACKEND),
        &AudioCodecRegistry::lossless_backend,
    )
    .unwrap();
    // A debug build converts video slower than real time: hold enough
    // audio that every track is still cut at the video's last frame.
    plan.hold_blocks = 30_000;
    RecordingAudio {
        plan,
        engine: engine as Arc<dyn AudioEnginePort>,
        hub: Arc::new(AudioEncodeHub::new(encoders)),
    }
}

fn tap_layouts(document: &RoutingDocument) -> Vec<(TapId, ChannelLayout)> {
    document
        .tracks
        .iter()
        .map(|track| (TapId::Track(track.id), track.layout))
        .collect()
}

// ---------------------------------------------------------------------------
// Video: a moving pattern paced by the media clock
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct PacedSource {
    frames: i64,
    clock: Arc<dyn MediaClock>,
    opened: AtomicUsize,
    /// Set when the last frame was sent.
    finished: Arc<AtomicBool>,
}

impl PacedSource {
    fn new(frames: i64, clock: &Arc<dyn MediaClock>) -> Self {
        Self {
            frames,
            clock: Arc::clone(clock),
            opened: AtomicUsize::new(0),
            finished: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Wait (up to two minutes) until every frame was sent.
    fn wait_finished(&self) {
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        while !self.finished.load(Ordering::Acquire) {
            assert!(
                std::time::Instant::now() < deadline,
                "the source never ended"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[derive(Debug)]
struct PacedSession {
    frames: i64,
    clock: Arc<dyn MediaClock>,
    descriptor: VideoCaptureSourceDescriptor,
    sender: Option<Sender<CapturedVideoFrame>>,
    producer: Option<JoinHandle<()>>,
    finished: Arc<AtomicBool>,
}

fn pattern(index: i64, pts: Timestamp) -> VideoFrame {
    let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
    let shift = usize::try_from(index).unwrap() * 3;
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let blue = if ((x + shift) / 20) % 2 == 0 { 220 } else { 30 };
            data.extend_from_slice(&[blue, u8::try_from(y % 256).unwrap(), 90, 255]);
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: SIZE.0,
        height: SIZE.1,
        stride: SIZE.0 * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts,
    }
}

impl VideoCaptureSession for PacedSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        let sender = self.sender.take().ok_or(CaptureError::SourceClosed)?;
        let source = self.descriptor.id.clone();
        let frames = self.frames;
        let clock = Arc::clone(&self.clock);
        let finished = Arc::clone(&self.finished);
        self.producer = Some(std::thread::spawn(move || {
            let start = clock.now().as_nanos().unwrap();
            for index in 0..frames {
                let offset = FrameRate::FPS_30
                    .pts(index)
                    .rescale(NANOSECOND_TIME_BASE)
                    .unwrap()
                    .ticks;
                let at = start + offset;
                loop {
                    let wait = at - clock.now().as_nanos().unwrap();
                    if wait <= 0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_nanos(wait.unsigned_abs()));
                }
                let frame = pattern(index, Timestamp::from_nanos(at));
                let captured = CapturedVideoFrame {
                    capture_pts: frame.pts(),
                    frame,
                    source: source.clone(),
                    dropped_since_last: 0,
                };
                if sender.send(captured).is_err() {
                    break;
                }
            }
            finished.store(true, Ordering::Release);
        }));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if let Some(producer) = self.producer.take() {
            let _ = producer.join();
        }
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot::default()
    }
}

fn pattern_descriptor() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("test.paced-pattern"),
        kind: VideoSourceKind::SyntheticTest,
        display_name: "Paced pattern".into(),
        native_resolution: Some(SIZE),
        max_frame_rate: Some(FrameRate::FPS_30),
        supports_hdr: false,
        has_audio: false,
    }
}

#[async_trait]
impl VideoCapturePort for PacedSource {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(vec![pattern_descriptor()])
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
        self.opened.fetch_add(1, Ordering::SeqCst);
        let (frames_tx, frames_rx) = bounded(config.frame_queue_capacity);
        let (_events_tx, events_rx) = bounded::<CaptureEvent>(1);
        Ok(VideoCaptureOpenResult {
            session: Box::new(PacedSession {
                frames: self.frames,
                clock: Arc::clone(&self.clock),
                descriptor: source.clone(),
                sender: Some(frames_tx),
                producer: None,
                finished: Arc::clone(&self.finished),
            }),
            frames: frames_rx,
            events: events_rx,
        })
    }
}

fn canvas() -> CanvasFormat {
    CanvasFormat {
        width: SIZE.0,
        height: SIZE.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    }
}

fn video_plan(container: Container) -> RecordingPlan {
    RecordingPlan {
        id: RecordingSessionId::from_raw(74),
        title: "lossless".into(),
        source: pattern_descriptor(),
        capture: VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 8,
            ..VideoCaptureConfig::default()
        },
        encoder_backend: BackendId::new(openrecord_encoding::RAV1E_BACKEND_ID),
        encoder: VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: SIZE.0,
            height: SIZE.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 40 },
            gop: GopConfig {
                keyframe_interval_frames: 15,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::ZeroLatency,
        },
        repeat_after: None,
        sync_policy: SyncPolicy::Never,
        container,
        packet_queue_capacity: 64,
        drain_timeout: Duration::from_secs(300),
    }
}

// ---------------------------------------------------------------------------
// Reading the tracks back
// ---------------------------------------------------------------------------

/// The interleaved samples of the file's audio track `index` (0 for the
/// first audio track), as integers of their depth, or as float bits for
/// float PCM; and its codec identifier.
fn track_samples(data: &[u8], scan: &MatroskaScan, index: usize) -> (String, Vec<i64>) {
    let track = &scan.tracks[index + 1];
    let payloads = scan
        .blocks
        .iter()
        .filter(|block| block.track == track.number)
        .map(|block| &data[block.payload.clone()]);
    let mut samples = Vec::new();
    match track.codec_id.as_str() {
        "A_FLAC" => {
            let record = track.codec_private.as_ref().expect("a FLAC record");
            let (info, _) = read_stream_info(record).unwrap();
            for payload in payloads {
                let frame = decode_frame(payload, &info).unwrap();
                assert_eq!(frame.len, payload.len(), "one FLAC frame per block");
                samples.extend(frame.samples.iter().map(|&s| i64::from(s)));
            }
        }
        "A_PCM/INT/LIT" => {
            let bytes = usize::try_from(track.bit_depth.unwrap() / 8).unwrap();
            for payload in payloads {
                for sample in payload.chunks_exact(bytes) {
                    let mut wide = [0_u8; 4];
                    wide[4 - bytes..].copy_from_slice(sample);
                    let shift = 32 - 8 * u32::try_from(bytes).unwrap();
                    samples.push(i64::from(i32::from_le_bytes(wide) >> shift));
                }
            }
        }
        "A_PCM/FLOAT/IEEE" => {
            for payload in payloads {
                for sample in payload.as_chunks::<4>().0 {
                    let bits = u32::from_le_bytes(*sample);
                    samples.push(i64::from(bits));
                }
            }
        }
        other => panic!("unexpected codec {other}"),
    }
    (track.codec_id.clone(), samples)
}

/// What track `index` must hold: the signal from sample `origin` on,
/// `count` samples per channel, in the track's sample format.
fn expected(index: usize, origin: i64, count: usize) -> Vec<i64> {
    let (codec, layout) = TRACKS[index];
    let channels = usize::from(layout.channel_count());
    let mut out = Vec::with_capacity(count * channels);
    for n in origin..origin + i64::try_from(count).unwrap() {
        for channel in 0..channels {
            let value = signal(n, channel);
            out.push(match codec.sample_bits() {
                Some(16) => i64::from(i16::from_f32(value).0),
                Some(24) => i64::from(I24::from_f32(value).0 .0),
                _ => i64::from(value.to_bits()),
            });
        }
    }
    out
}

/// FFmpeg's samples of audio stream `index` of `path`: integers of
/// `bits` bits, or float bits when `bits` is 32.
fn ffmpeg_samples(path: &Path, index: usize, bits: u32) -> Vec<i64> {
    let (format, codec) = if bits == 32 {
        ("f32le", "pcm_f32le")
    } else {
        ("s32le", "pcm_s32le")
    };
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-xerror"])
        .args(["-err_detect", "crccheck+bitstream+buffer+explode"])
        .arg("-i")
        .arg(path)
        .args([
            "-map",
            &format!("0:a:{index}"),
            "-f",
            format,
            "-c:a",
            codec,
            "-",
        ])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "ffmpeg failed on stream {index}");
    assert!(
        stderr.trim().is_empty(),
        "ffmpeg reported on stream {index}"
    );
    output
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&raw| {
            if bits == 32 {
                i64::from(u32::from_le_bytes(raw))
            } else {
                i64::from(i32::from_le_bytes(raw) >> (32 - bits))
            }
        })
        .collect()
}

fn ffmpeg_available() -> bool {
    let found = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !found {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_FFMPEG=1 but ffmpeg is not on PATH"
        );
        println!("SKIPPED ffmpeg checks: ffmpeg is not on PATH");
    }
    found
}

#[test]
fn flac_and_pcm_tracks_are_recorded_sample_for_sample() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let document = lossless_document();
    let engine = Arc::new(SignalEngine::new(&clock, tap_layouts(&document)));
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lossless-tracks.mkv");
    let _ = std::fs::remove_file(&path);
    let file = create_recording_file(&path).unwrap();
    let video = PacedSource::new(45, &clock);
    let recording = block_on(Recording::start_with_audio(
        video_plan(Container::Mkv),
        Some(audio(
            &document,
            Arc::clone(&engine),
            Arc::new(AudioCodecRegistry::new()),
        )),
        Arc::clone(&clock),
        &video,
        &Rav1eBackend,
        Box::new(CpuConverter::new(canvas()).unwrap()),
        &Muxer::new(Duration::from_millis(500)),
        RecordingOutput {
            sink: Box::new(file),
            journal: None,
        },
    ))
    .expect("a recording with FLAC and PCM tracks starts in MKV");
    video.wait_finished();
    let report = recording.stop().expect("recording stops");
    let data = std::fs::read(&path).unwrap();

    let audio = report.audio.as_ref().expect("an audio report");
    let origin = audio.gate.origin.expect("the video's first frame");
    let video_span = audio.gate.end.unwrap() - origin;
    assert!(video_span > i64::from(RATE), "{video_span} samples");
    for track in &audio.tracks {
        assert_eq!(
            i64::try_from(track.gate.samples_forwarded).unwrap(),
            video_span,
            "{}: exactly the video's span",
            track.name
        );
        assert!(track.gate.reached_end, "{}", track.name);
        assert!(track.packets > 0, "{}", track.name);
    }

    let scan = scan_matroska(&data).unwrap();
    assert_eq!(scan.tracks.len(), 1 + TRACKS.len());
    let count = usize::try_from(video_span).unwrap();
    let mut ours = Vec::new();
    for (index, (codec, layout)) in TRACKS.into_iter().enumerate() {
        let track = &scan.tracks[index + 1];
        assert_eq!(track.channels, Some(u64::from(layout.channel_count())));
        let rate = track.sampling_frequency.unwrap();
        assert!((rate - f64::from(RATE)).abs() < 0.5, "{rate} Hz");
        let (codec_id, samples) = track_samples(&data, &scan, index);
        let want = match codec {
            AudioCodecChoice::Flac16 | AudioCodecChoice::Flac24 => "A_FLAC",
            AudioCodecChoice::PcmF32 => "A_PCM/FLOAT/IEEE",
            _ => "A_PCM/INT/LIT",
        };
        assert_eq!(codec_id, want, "track {index}");
        let expected = expected(index, origin, count);
        assert_eq!(samples.len(), expected.len(), "{codec:?}: sample count");
        let first_wrong = samples.iter().zip(&expected).position(|(a, b)| a != b);
        assert_eq!(first_wrong, None, "{codec:?}: first sample that differs");
        println!(
            "{codec:?} {layout:?}: {count} samples per channel, {} bytes of blocks",
            scan.blocks
                .iter()
                .filter(|b| b.track == track.number)
                .map(|b| b.payload.len())
                .sum::<usize>()
        );
        ours.push(samples);
    }

    if ffmpeg_available() {
        for (index, (codec, _)) in TRACKS.into_iter().enumerate() {
            let bits = codec.sample_bits().unwrap();
            let theirs = ffmpeg_samples(&path, index, bits);
            assert!(
                theirs == ours[index],
                "{codec:?}: FFmpeg decodes other samples"
            );
        }
        println!("FFmpeg decodes every track to the same samples");
    }
    drop(engine);
    std::fs::remove_file(&path).unwrap();
}

// ---------------------------------------------------------------------------
// Another container: refused by name before anything opens
// ---------------------------------------------------------------------------

/// Counts what a refused recording would have opened.
#[derive(Debug, Default)]
struct Counting {
    encoders: AtomicUsize,
    writers: AtomicUsize,
}

#[async_trait]
impl EncodingPort for Counting {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        Ok(Vec::new())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        _config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        self.encoders.fetch_add(1, Ordering::SeqCst);
        Err(EncoderError::UnsupportedConfig("counted".into()))
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        self.encoders.fetch_add(1, Ordering::SeqCst);
        Err(EncoderError::UnsupportedConfig("counted".into()))
    }
}

impl MuxingPort for Counting {
    fn supported_containers(&self) -> Vec<Container> {
        Container::ALL.to_vec()
    }

    fn open(
        &self,
        _container: Container,
        _tracks: Vec<TrackConfig>,
        _sink: MuxSink,
    ) -> Result<Box<dyn ContainerWriter>, MuxError> {
        self.writers.fetch_add(1, Ordering::SeqCst);
        Err(MuxError::Unsupported("counted".into()))
    }
}

/// A sink whose bytes the test can read after the recording is gone.
#[derive(Debug, Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl openrecord_application::ports::muxing::SyncWrite for Shared {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn lossless_tracks_are_refused_by_name_outside_matroska() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let document = lossless_document();
    for container in [Container::FMp4, Container::WebM] {
        let engine = Arc::new(SignalEngine::new(&clock, tap_layouts(&document)));
        let counting = Arc::new(Counting::default());
        let video = PacedSource::new(30, &clock);
        let sink = Shared::default();
        let started = block_on(Recording::start_with_audio(
            video_plan(container),
            Some(audio(
                &document,
                Arc::clone(&engine),
                Arc::clone(&counting) as Arc<dyn EncodingPort>,
            )),
            Arc::clone(&clock),
            &video,
            counting.as_ref(),
            Box::new(CpuConverter::new(canvas()).unwrap()),
            counting.as_ref(),
            RecordingOutput {
                sink: Box::new(sink.clone()),
                journal: None,
            },
        ));
        let Err(RecordingError::InvalidPlan(message)) = started else {
            panic!("{container:?} took FLAC tracks: {started:?}");
        };
        println!("{container:?} refused: {message}");
        assert!(message.contains("FLAC"), "{message}");
        assert_eq!(video.opened.load(Ordering::SeqCst), 0, "capture opened");
        assert_eq!(
            counting.encoders.load(Ordering::SeqCst),
            0,
            "encoder opened"
        );
        assert_eq!(counting.writers.load(Ordering::SeqCst), 0, "muxer opened");
        assert_eq!(engine.opened.load(Ordering::SeqCst), 0, "tap opened");
        assert!(sink.0.lock().unwrap().is_empty(), "bytes written");
    }
}
