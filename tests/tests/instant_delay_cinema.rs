//! Instant Delay's stored content played at another speed through the real
//! codecs (TASK.md 17.7a, 17.7d; ADR-0301): Media Foundation's software
//! H.264 encoder and AAC encoder make a stream, the packet store holds it,
//! a run reads it back, decodes it, plays it faster or slower, draws the
//! REPLAY sign and encodes it again with the stream's own settings. What
//! comes out is decoded once more and compared with the content: every
//! picture carries its number in its samples, and the sound is a tone.
//!
//! Two more tests run the app's Instant Delay whole on the same codecs, to a
//! channel that keeps what it is sent: the slate and the user's picture
//! while a delay builds, an encoder that restarts behind it, a replay in
//! slow motion and a decrease at twice the speed.
//!
//! No hardware codec and no GPU is used. Without Microsoft's H.264 encoder
//! a test prints `SKIPPED`.
//!
//! `the_cost_of_a_second_of_1080p60` measures the work of the chain and is
//! ignored by default:
//!
//! ```text
//! cargo test -p openrecord-tests --release --test instant_delay_cinema -- --ignored --nocapture
//! ```
#![cfg(windows)]

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::decoding::{AudioDecoding, DecodedVideo, VideoDecoding};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncodingPort,
    GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_application::ports::instant_delay::{
    DelayCommand, InstantDelayControl, LoweringChoice,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::ports::preferences::{
    DelayEffectsPreferences, DelayFiller, DelayPolicyPreferences, DelayPreferences, DelayProfile,
    PreferencesStore,
};
use openrecord_application::ports::program::{StillImageLoader, VideoFileReader, VideoFileStream};
use openrecord_application::ports::streaming::{StreamPacket, Track as SentTrack};
use openrecord_application::services::delay_cinema::marker::{Sign, LETTER_LUMA};
use openrecord_application::services::delay_cinema::retimer::{Retimed, Retiming};
use openrecord_application::services::delay_cinema::run::{Cinema, Next, RunEnd, RunSpec, Until};
use openrecord_application::services::delay_cinema::Speed;
use openrecord_application::services::delay_fillers::FillerMedia;
use openrecord_application::services::delay_multistream::Exposure;
use openrecord_application::services::delay_protection::clip::{
    ClipAudio, ClipEncoders, ClipVideoParts,
};
use openrecord_application::services::delay_protection::slate::EmergencySlate;
use openrecord_application::services::delay_timeline::feed::FedLane;
use openrecord_application::services::delay_timeline::Track;
use openrecord_application::services::live::delay::fillers::{EffectPorts, CLIPS_THREAD};
use openrecord_application::services::live::delay::plan::StreamedDestination;
use openrecord_application::services::live::delay::pumps::PlannedLane;
use openrecord_application::services::live::delay::{
    InstantDelay, SchedulerThread, SchedulerThreads, SlateSource, StreamShape,
};
use openrecord_application::services::packet_store::hook::{
    Holder, NamedThreads, StoreHold, StoreTap,
};
use openrecord_application::services::packet_store::Cursor;
use openrecord_application::services::packet_store::{
    KeyframeEntry, MemoryMedium, PacketStore, StoreSettings,
};
use openrecord_audio_codecs::{AudioCodecRegistry, MfAacDecoding, MfAacEncoder, MF_AAC_BACKEND};
use openrecord_compositor::CpuConverter;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_encoding::media_foundation::{
    software_choice, MediaFoundationBackend, MediaFoundationDecoding, MF_SOFTWARE_BACKEND_ID,
};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat,
    SampleFormat, Timestamp, VideoFrame,
};

const RATE: u32 = 48_000;
const TONE_HZ: f32 = 440.0;
/// Bits of a picture's number, in columns under the REPLAY sign.
const BITS: u32 = 10;
const WAIT: Duration = Duration::from_secs(120);

/// The size and rate of a stream.
#[derive(Debug, Clone, Copy)]
struct Shape {
    width: u32,
    height: u32,
    fps: u32,
    kbps: u32,
}

const SMALL: Shape = Shape {
    width: 320,
    height: 240,
    fps: 30,
    kbps: 2_000,
};

impl Shape {
    fn config(self) -> VideoEncoderConfig {
        VideoEncoderConfig {
            codec: VideoCodec::H264,
            input_pixel_format: PixelFormat::Nv12,
            width: self.width,
            height: self.height,
            frame_rate: FrameRate {
                num: self.fps,
                den: 1,
            },
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantBitrate {
                bitrate_kbps: self.kbps,
                buffer_ms: 1_000,
            },
            gop: GopConfig {
                keyframe_interval_frames: self.fps,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::Fast,
            latency: LatencyMode::LowLatency,
        }
    }

    fn canvas(self) -> CanvasFormat {
        CanvasFormat {
            width: self.width,
            height: self.height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        }
    }

    /// Picture `number`: its bits as light and dark columns in the lower
    /// half, a moving bar above.
    fn picture(self, number: u32) -> VideoFrame {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut data = vec![128_u8; w * h * 3 / 2];
        let bar = (number as usize * 6) % w;
        for y in 0..h {
            for x in 0..w {
                data[y * w + x] = if y >= h / 2 {
                    let bit = u32::try_from(x * BITS as usize / w).unwrap();
                    if number >> bit & 1 == 1 {
                        210
                    } else {
                        40
                    }
                } else if (bar..bar + 16).contains(&x) {
                    180
                } else {
                    90
                };
            }
        }
        VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: self.width,
            height: self.height,
            stride: self.width,
            data: Arc::from(data),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(i64::from(number), self.fps),
        }
    }

    /// The number a decoded picture carries.
    fn number(self, picture: &VideoFrame) -> u32 {
        let luma = luma(picture);
        let (w, h) = (self.width as usize, self.height as usize);
        (0..BITS).fold(0, |number, bit| {
            let x = (bit as usize * 2 + 1) * w / (BITS as usize * 2);
            number | u32::from(luma[h * 3 / 4 * w + x] > 125) << bit
        })
    }
}

fn luma(picture: &VideoFrame) -> &[u8] {
    let VideoFrame::Cpu { data, .. } = picture else {
        panic!("a CPU picture")
    };
    data
}

const fn audio_config() -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels: 2,
        bitrate_kbps: 160,
    }
}

/// A second session of the encoders of a stream of `shape`.
fn encoders(shape: Shape) -> ClipEncoders {
    ClipEncoders::new(
        Arc::new(move || {
            Ok(ClipVideoParts {
                encoding: Arc::new(MediaFoundationBackend::new()),
                converter: Box::new(
                    CpuConverter::new(shape.canvas()).map_err(|error| error.to_string())?,
                ),
            })
        }),
        BackendId::new(MF_SOFTWARE_BACKEND_ID),
        shape.config(),
        Some(ClipAudio {
            encoding: Arc::new(AudioCodecRegistry::new()),
            backend: BackendId::new(MF_AAC_BACKEND),
            config: audio_config(),
        }),
    )
}

/// A stream of `seconds`, held by a packet store.
struct Stream {
    shape: Shape,
    store: PacketStore,
    video: VideoTrackConfig,
    sound: AudioTrackConfig,
    keyframes: Vec<KeyframeEntry>,
    _writer: openrecord_application::services::packet_store::StoreWriter,
    _held: Cursor,
}

fn open_h264(shape: Shape) -> Box<dyn VideoEncoder + Send> {
    block_on(
        MediaFoundationBackend::new()
            .open_video_encoder(&BackendId::new(MF_SOFTWARE_BACKEND_ID), shape.config()),
    )
    .expect("the software H.264 encoder opens")
}

fn skipped(test: &str) -> bool {
    let entries = MediaFoundationBackend::new()
        .inventory()
        .expect("Media Foundation lists its encoder MFTs");
    if software_choice(&entries, VideoCodec::H264).is_some() {
        return false;
    }
    println!("SKIPPED {test}: no Microsoft software H.264 encoder MFT is registered");
    true
}

#[allow(clippy::cast_precision_loss)]
fn tone(first: i64, frames: u32) -> Vec<u8> {
    (0..i64::from(frames))
        .flat_map(|at| {
            let phase = (first + at) as f32 / RATE as f32 * TONE_HZ * std::f32::consts::TAU;
            let sample = 0.4 * phase.sin();
            [sample.to_le_bytes(), sample.to_le_bytes()].concat()
        })
        .collect()
}

impl Stream {
    /// Encode `seconds` and store them, captured when they are shown.
    fn new(shape: Shape, seconds: u32) -> Self {
        let mut encoder = open_h264(shape);
        let mut pictures = Vec::new();
        for number in 0..seconds * shape.fps {
            encoder
                .feed(&shape.picture(number))
                .expect("feed a picture");
            encoder.drain(&mut pictures).expect("drain");
        }
        encoder.flush(&mut pictures).expect("flush");
        let mut aac = MfAacEncoder::open(audio_config()).expect("the AAC encoder opens");
        let mut sounds = Vec::new();
        for block in 0..i64::from(seconds * RATE / 480) {
            aac.feed(&AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Stereo,
                sample_rate: RATE,
                samples_per_channel: 480,
                data: Arc::from(tone(block * 480, 480)),
                pts: Timestamp::new(block * 480, RATE),
            })
            .expect("feed sound");
            aac.drain(&mut sounds).expect("drain sound");
        }
        aac.flush(&mut sounds).expect("flush sound");

        let video = VideoTrackConfig {
            codec: VideoCodec::H264,
            width: shape.width,
            height: shape.height,
            frame_rate: shape.config().frame_rate,
            timescale: 90_000,
            codec_config: encoder.codec_config(),
            color_space: ColorSpace::BT709_SDR,
        };
        let sound = AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels: 2,
            timescale: RATE,
            codec_config: aac.codec_config(),
            priming_samples: aac.delay_samples(),
            frame_samples: 1024,
            name: String::new(),
            language: *b"und",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        };
        let (store, mut writer) = PacketStore::new(
            Box::new(MemoryMedium::new(256 * 1024 * 1024)),
            StoreSettings::default(),
        );
        writer
            .begin_epoch(vec![
                TrackConfig::Video(video.clone()),
                TrackConfig::Audio(sound.clone()),
            ])
            .unwrap();
        let held = store.open_cursor(StreamDelay::MAX).unwrap();
        let mut packets: Vec<(usize, EncodedPacket)> = pictures
            .into_iter()
            .map(|packet| (0, packet))
            .chain(sounds.into_iter().map(|packet| (1, packet)))
            .filter(|(_, packet)| packet.pts.ticks >= 0)
            .collect();
        packets.sort_by_key(|(_, packet)| packet.dts.as_nanos().unwrap());
        for (track, packet) in packets {
            let capture = Timestamp::from_nanos(packet.pts.as_nanos().unwrap());
            writer.append(track, &packet, capture).unwrap();
        }
        let mut keyframes = Vec::new();
        store.held_keyframes(&mut keyframes);
        Self {
            shape,
            store,
            video,
            sound,
            keyframes,
            _writer: writer,
            _held: held,
        }
    }

    fn cinema(&self) -> Cinema {
        Cinema::new(
            encoders(self.shape),
            Arc::new(MediaFoundationDecoding),
            Arc::new(MfAacDecoding),
            Arc::new(SchedulerThread),
        )
    }

    /// Play the content from keyframe `from` until `until`; what came out
    /// and how the run ended.
    fn play(&self, from: usize, until: Until, retiming: Retiming) -> (Vec<Arc<Retimed>>, RunEnd) {
        let cinema = self.cinema();
        let spec = RunSpec {
            start: self.keyframes[from],
            until,
            retiming,
            audio: 1,
        };
        let mut reader = cinema
            .start(&self.store, spec, StreamDelay::MAX)
            .expect("a run starts");
        let deadline = Instant::now() + WAIT;
        while !reader
            .ready()
            .unwrap_or_else(|| panic!("the run failed: {:?}", reader.problem()))
        {
            assert!(Instant::now() < deadline, "the run was never ready");
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut made = Vec::new();
        // The clock follows what is made, however slow this machine is.
        let mut played_ns = 0;
        loop {
            match reader.next(played_ns) {
                Next::Packet(packet) => made.push(packet),
                Next::Wait => {
                    // The last picture is shown for a frame after it.
                    if played_ns < reader.made_ns() + 50_000_000 {
                        played_ns += 10_000_000;
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
                Next::Ended(end) => return (made, end),
                Next::Failed => panic!(
                    "the run failed after {} packets: {:?}",
                    made.len(),
                    reader.problem()
                ),
            }
            assert!(Instant::now() < deadline, "the run never ended");
        }
    }
}

/// The pictures of `made`, decoded with the headers the connection had.
fn decode_pictures(stream: &Stream, made: &[Arc<Retimed>]) -> Vec<VideoFrame> {
    let mut decoder = MediaFoundationDecoding
        .open(&DecodedVideo {
            codec: VideoCodec::H264,
            width: stream.video.width,
            height: stream.video.height,
            frame_rate: stream.video.frame_rate,
            color_space: stream.video.color_space,
            codec_config: stream.video.codec_config.clone(),
        })
        .expect("the H.264 decoder opens");
    let mut pictures = Vec::new();
    for packet in made.iter().filter(|made| made.track == Track::Video) {
        decoder.feed(&packet.packet).expect("decode a picture");
        decoder.drain(&mut pictures).expect("drain pictures");
    }
    decoder.flush(&mut pictures).expect("flush pictures");
    pictures
}

/// One channel of the sound of `made`, decoded.
fn decode_sound(stream: &Stream, made: &[Arc<Retimed>]) -> Vec<f32> {
    let mut decoder = MfAacDecoding
        .open(&audio_config(), stream.sound.codec_config.as_ref())
        .expect("the AAC decoder opens");
    let mut samples = Vec::new();
    for packet in made.iter().filter(|made| made.track == Track::Audio(0)) {
        decoder
            .decode(&packet.packet.data, &mut samples)
            .expect("decode sound");
    }
    samples.iter().step_by(2).copied().collect()
}

#[allow(clippy::cast_precision_loss)]
fn hertz(samples: &[f32]) -> f32 {
    let rising: Vec<usize> = samples
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0] < 0.0 && pair[1] >= 0.0)
        .map(|(at, _)| at)
        .collect();
    let (first, last) = (rising[0], rising[rising.len() - 1]);
    (rising.len() - 1) as f32 * RATE as f32 / (last - first) as f32
}

fn retiming(percent: u16, marked: bool) -> Retiming {
    Retiming {
        speed: Speed::from_percent(percent).unwrap(),
        marked,
    }
}

#[test]
fn a_catch_up_plays_every_moment_faster_at_the_tones_own_pitch() {
    if skipped("a_catch_up_plays_every_moment_faster_at_the_tones_own_pitch") {
        return;
    }
    let stream = Stream::new(SMALL, 9);
    for percent in [105, 125, 200] {
        // From 4 s behind to at least 2 s behind, as far as the content
        // goes.
        let until = if percent == 105 {
            Until::Position(stream.keyframes[3].position)
        } else {
            Until::Lag {
                lag_ns: 4_000_000_000,
                target_ns: if percent == 125 {
                    3_000_000_000
                } else {
                    2_000_000_000
                },
            }
        };
        let (made, end) = stream.play(1, until, retiming(percent, false));
        let first = 30;
        let last = u32::try_from(end.resume.pts.as_nanos().unwrap() * 30 / 1_000_000_000).unwrap();
        let content_ns = end.resume.capture.ticks - stream.keyframes[1].capture.ticks;
        assert!(
            (end.length_ns - content_ns * 100 / i64::from(percent)).abs() < 40_000_000,
            "{percent} %: {content_ns} ns of content in {} ns",
            end.length_ns
        );
        let pictures = decode_pictures(&stream, &made);
        assert_eq!(
            pictures.len(),
            usize::try_from(end.length_ns * 30 / 1_000_000_000 + 1).unwrap()
                - usize::from((end.length_ns * 30) % 1_000_000_000 < 100),
            "{percent} %"
        );
        for (index, picture) in (0_u32..).zip(&pictures) {
            let shown = SMALL.number(picture);
            let wanted = first + index * u32::from(percent) / 100;
            assert!(
                shown.abs_diff(wanted) <= 1,
                "{percent} %: picture {index} shows {shown}, not {wanted}"
            );
            assert!(shown < last, "nothing of the content that follows");
        }
        let sound = decode_sound(&stream, &made);
        let heard = hertz(&sound[RATE as usize / 2..sound.len() - RATE as usize / 4]);
        assert!(
            (heard - TONE_HZ).abs() < TONE_HZ * 0.01,
            "{percent} %: the tone sounds at {heard} Hz"
        );
        // Each packet carries when its content was captured.
        for packet in made.iter().filter(|made| made.track == Track::Video) {
            let from_start = packet.capture_ns - stream.keyframes[1].capture.ticks;
            let wanted = packet.at_ns * i64::from(percent) / 100;
            assert!(
                (from_start - wanted).abs() <= 40_000_000,
                "{from_start} {wanted}"
            );
        }
    }
}

#[test]
fn a_slow_replay_carries_the_sign_and_the_streams_own_headers() {
    if skipped("a_slow_replay_carries_the_sign_and_the_streams_own_headers") {
        return;
    }
    let stream = Stream::new(SMALL, 5);
    let until = Until::Position(stream.keyframes[3].position);
    let (made, end) = stream.play(1, until, retiming(50, true));
    assert_eq!(end.length_ns, 4_000_000_000);
    assert_eq!(end.resume, stream.keyframes[3]);
    let pictures = decode_pictures(&stream, &made);
    assert_eq!(pictures.len(), 120);
    for (index, picture) in (0_u32..).zip(&pictures) {
        assert!(SMALL.number(picture).abs_diff(30 + index / 2) <= 1);
        let (letters, around) = sign_luma(luma(picture));
        assert!(
            letters > around + 60 && letters <= u32::from(LETTER_LUMA) + 5,
            "picture {index}: letters {letters}, box {around}"
        );
    }
    let sound = decode_sound(&stream, &made);
    let heard = hertz(&sound[RATE as usize / 2..sound.len() - RATE as usize / 4]);
    assert!((heard - TONE_HZ).abs() < TONE_HZ * 0.01, "{heard} Hz");
    assert_eq!(
        open_h264(SMALL).codec_config(),
        stream.video.codec_config,
        "a second session writes the same headers"
    );
}

/// Wall time and processor time of the chain, for a stream of the size
/// people play at. Measured, not judged.
#[test]
#[ignore = "measures the cost of the chain; run in release by hand"]
fn the_cost_of_a_second_of_1080p60() {
    let shape = Shape {
        width: 1_920,
        height: 1_080,
        fps: 60,
        kbps: 6_000,
    };
    if skipped("the_cost_of_a_second_of_1080p60") {
        return;
    }
    let stream = Stream::new(shape, 6);
    for (name, percent, marked) in [
        ("catch-up at 1.10", 110, false),
        ("catch-up at 2.00", 200, false),
        ("slow motion at 0.50 with the sign", 50, true),
    ] {
        let until = Until::Position(stream.keyframes[4].position);
        let begun = Instant::now();
        let before = process_time();
        let (made, end) = stream.play(1, until, retiming(percent, marked));
        let (wall, cpu) = (begun.elapsed(), process_time().saturating_sub(before));
        #[allow(clippy::cast_precision_loss)]
        let played = end.length_ns as f64 / 1e9;
        println!(
            "{name}: {} pictures, {played:.2} s of output in {:.2} s, {:.2} s of processor \
             time: {:.2} cores while it plays",
            made.iter()
                .filter(|made| made.track == Track::Video)
                .count(),
            wall.as_secs_f64(),
            cpu.as_secs_f64(),
            cpu.as_secs_f64() / played,
        );
    }
}

/// Processor time this process used so far.
fn process_time() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the current process's pseudo handle and four structures
    // valid for the call.
    #[allow(unsafe_code)]
    unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }
        .expect("process times");
    let hundred_ns =
        |time: &FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Duration::from_nanos((hundred_ns(kernel) + hundred_ns(user)) * 100)
}

// ------------------------------------------- the whole of Instant Delay

/// What a delayed channel was sent, and the media clock then.
#[derive(Debug)]
struct Sent {
    packets: Mutex<Vec<(i64, StreamPacket)>>,
    clock: Arc<ManualMediaClock>,
}

#[derive(Debug)]
struct Lane(Arc<Sent>);

impl FedLane for Lane {
    fn push(&self, packet: StreamPacket) {
        let now = self.0.clock.now().as_nanos().unwrap();
        self.0.packets.lock().unwrap().push((now, packet));
    }

    fn wants_seek(&self) -> bool {
        false
    }
}

/// Makes the slate as the app does: a second session, its picture through
/// the converter.
struct Slates;

impl SlateSource for Slates {
    fn slate(&self) -> Option<EmergencySlate> {
        let canvas = SMALL.canvas();
        let mut converter = CpuConverter::new(canvas).ok()?;
        let mut aac = MfAacEncoder::open(audio_config()).ok()?;
        EmergencySlate::prepare_through(open_h264(SMALL).as_mut(), &mut converter, &mut aac).ok()
    }
}

/// Named threads that say when the clips are prepared.
#[derive(Debug, Default)]
struct Threads {
    prepared: Arc<AtomicBool>,
}

impl SchedulerThreads for Threads {
    fn spawn(&self, work: Box<dyn FnOnce() + Send>) -> std::io::Result<JoinHandle<()>> {
        SchedulerThread.spawn(work)
    }

    fn spawn_named(
        &self,
        name: &str,
        work: Box<dyn FnOnce() + Send>,
    ) -> std::io::Result<JoinHandle<()>> {
        if name != CLIPS_THREAD {
            return SchedulerThread.spawn_named(name, work);
        }
        let prepared = Arc::clone(&self.prepared);
        SchedulerThread.spawn_named(
            name,
            Box::new(move || {
                work();
                prepared.store(true, Ordering::Release);
            }),
        )
    }
}

#[derive(Debug)]
struct Memory;

impl DelayStorage for Memory {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        Ok(Box::new(MemoryMedium::new(64 * 1024 * 1024)))
    }
}

/// Luma of the picture the user chose.
const CLIP_LUMA: u8 = 150;

/// One flat picture, and no video.
struct Pictures;

impl StillImageLoader for Pictures {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        let (w, h) = (SMALL.width as usize, SMALL.height as usize);
        // A grey whose luma is CLIP_LUMA in limited range.
        let grey = u8::try_from((u32::from(CLIP_LUMA) - 16) * 255 / 219).unwrap();
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: SMALL.width,
            height: SMALL.height,
            stride: SMALL.width * 4,
            data: Arc::from(vec![grey; w * h * 4]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        })
    }
}

impl VideoFileReader for Pictures {
    fn open(&self, _path: &Path) -> Result<Box<dyn VideoFileStream>, String> {
        Err("no video in this test".to_owned())
    }
}

const CHANNEL: u64 = 5;
const FPS: i64 = 30;

fn frame_ns(frame: i64) -> i64 {
    Timestamp::new(frame, 30).as_nanos().unwrap()
}

/// A stream encoded as it goes, delayed by the app's Instant Delay to one
/// channel that keeps what it was sent.
struct Live {
    clock: Arc<ManualMediaClock>,
    delay: InstantDelay,
    sent: Arc<Sent>,
    prepared: Arc<AtomicBool>,
    tap: StoreTap,
    video: Box<dyn VideoEncoder + Send>,
    aac: MfAacEncoder,
    frame: i64,
    /// How long a frame takes in real time.
    pace: Duration,
}

fn seconds(delay: u32) -> StreamDelay {
    StreamDelay::from_seconds(delay).unwrap()
}

impl Live {
    fn start(delay_seconds: u32, profile: DelayProfile, effects: &DelayEffectsPreferences) -> Self {
        let preferences = InMemoryPreferencesStore::default();
        preferences
            .save_delay_policy(DelayPolicyPreferences {
                profile,
                ..DelayPolicyPreferences::DEFAULT
            })
            .unwrap();
        preferences.save_delay_effects(effects).unwrap();
        preferences
            .save_delay_preferences(&DelayPreferences {
                target: seconds(delay_seconds),
                confirm_large_drop: false,
                ..DelayPreferences::DEFAULT
            })
            .unwrap();
        let clock = Arc::new(ManualMediaClock::new());
        let threads = Threads::default();
        let prepared = Arc::clone(&threads.prepared);
        let delay = InstantDelay::with_threads(
            Arc::new(Memory),
            Arc::new(preferences),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
            Arc::new(NamedThreads),
            Arc::new(threads),
        )
        .with_slates(Arc::new(Slates))
        .with_effects(EffectPorts {
            media: Some(FillerMedia {
                images: Arc::new(Pictures),
                videos: Arc::new(Pictures),
                sounds: None,
                scenes: None,
            }),
            video: Some(Arc::new(MediaFoundationDecoding)),
            audio: Some(Arc::new(MfAacDecoding)),
        });
        let destination = DestinationId::from_raw(CHANNEL);
        delay.streams_to(&[StreamedDestination {
            destination,
            exposure: Exposure::Public,
            relay: false,
        }]);
        delay.encodes_clips_with(Some(encoders(SMALL)));
        let sent = Arc::new(Sent {
            packets: Mutex::default(),
            clock: Arc::clone(&clock),
        });
        let sizing = DelaySizing {
            delay: seconds(delay_seconds),
            video_kbps: SMALL.kbps,
            audio_kbps: 160,
            frames_per_second: SMALL.fps,
        };
        delay
            .start_delayed_with(
                StreamShape { sizing, audio: 1 },
                vec![PlannedLane {
                    destination,
                    delay: seconds(delay_seconds),
                    lane: Lane(Arc::clone(&sent)),
                }],
                Vec::new(),
            )
            .expect("the delay starts");
        let video = open_h264(SMALL);
        let aac = MfAacEncoder::open(audio_config()).expect("the AAC encoder opens");
        let tap = StoreTap::new(
            delay.hook(),
            tracks(video.as_ref(), &aac),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        Self {
            clock,
            delay,
            sent,
            prepared,
            tap,
            video,
            aac,
            frame: 0,
            pace: Duration::from_millis(12),
        }
    }

    /// Encode and store `frames` pictures with their sound, the delay's
    /// scheduler running after each.
    fn run(&mut self, frames: i64) {
        for _ in 0..frames {
            let began = Instant::now();
            self.clock
                .set(Timestamp::from_nanos(frame_ns(self.frame)))
                .unwrap();
            let before = self.stored();
            let mut packets = Vec::new();
            let picture = SMALL.picture(u32::try_from(self.frame).unwrap());
            self.video.feed(&picture).expect("feed a picture");
            self.video.drain(&mut packets).expect("drain");
            let mut sounds = Vec::new();
            let samples = i64::from(RATE) / FPS;
            self.aac
                .feed(&AudioFrame {
                    format: SampleFormat::F32Interleaved,
                    layout: ChannelLayout::Stereo,
                    sample_rate: RATE,
                    samples_per_channel: 1_600,
                    data: Arc::from(tone(self.frame * samples, 1_600)),
                    pts: Timestamp::new(self.frame * samples, RATE),
                })
                .expect("feed sound");
            self.aac.drain(&mut sounds).expect("drain sound");
            sounds.retain(|packet| packet.pts.ticks >= 0);
            let offered = (packets.len() + sounds.len()) as u64;
            for packet in &sounds {
                self.tap.offer_audio(0, packet);
            }
            for packet in &packets {
                self.tap.offer_video(packet);
            }
            wait("the store to take the frame", || {
                self.stored() >= before + offered
            });
            self.frame += 1;
            std::thread::sleep(self.pace.saturating_sub(began.elapsed()));
        }
    }

    /// Keep `kept` seconds of content in the store, as the replay buffer
    /// does on the same one.
    fn keep(&self, kept: u32) -> (StoreHold, Cursor) {
        let hold = self
            .delay
            .hook()
            .hold(Holder::Replay)
            .expect("the store is held");
        let store = hold.store().expect("it is awake");
        let cursor = store.open_cursor(seconds(kept)).expect("a cursor");
        (hold, cursor)
    }

    fn stored(&self) -> u64 {
        self.delay
            .hook()
            .status()
            .store
            .map_or(0, |stats| stats.packets)
    }

    /// The encoder restarts: a new pipeline begins a new epoch.
    fn restart(&mut self) {
        self.video = open_h264(SMALL);
        self.tap = StoreTap::new(
            self.delay.hook(),
            tracks(self.video.as_ref(), &self.aac),
            Arc::clone(&self.clock) as Arc<dyn MediaClock>,
        );
    }

    fn command(&self, target: u32) {
        self.delay
            .command(DelayCommand::Target(seconds(target)), true)
            .expect("the delay changes");
    }

    /// Every picture sent, decoded with the headers of the connection, and
    /// the clock then. The times of the connection only grow.
    fn pictures(&self) -> Vec<(i64, VideoFrame)> {
        let sent = self.sent.packets.lock().unwrap();
        let video: Vec<_> = sent
            .iter()
            .filter(|(_, packet)| packet.track == SentTrack::Video)
            .collect();
        for pair in video.windows(2) {
            assert!(pair[1].1.packet.dts.ticks > pair[0].1.packet.dts.ticks);
        }
        let mut decoder = MediaFoundationDecoding
            .open(&DecodedVideo {
                codec: VideoCodec::H264,
                width: SMALL.width,
                height: SMALL.height,
                frame_rate: FrameRate::FPS_30,
                color_space: ColorSpace::BT709_SDR,
                codec_config: open_h264(SMALL).codec_config(),
            })
            .expect("the H.264 decoder opens");
        let mut pictures = Vec::new();
        for (_, packet) in &video {
            decoder.feed(&packet.packet).expect("decode a picture");
        }
        decoder.flush(&mut pictures).expect("flush pictures");
        assert_eq!(pictures.len(), video.len(), "one picture per packet");
        video.iter().map(|(at, _)| *at).zip(pictures).collect()
    }
}

fn tracks(video: &dyn VideoEncoder, aac: &MfAacEncoder) -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: SMALL.width,
            height: SMALL.height,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: video.codec_config(),
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels: 2,
            timescale: RATE,
            codec_config: aac.codec_config(),
            priming_samples: 0,
            frame_samples: 1024,
            name: String::new(),
            language: *b"und",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }),
    ]
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The mean luma of the letters of the REPLAY sign's place, and of the box
/// around them: the letters are lighter when the sign is drawn.
fn sign_luma(luma: &[u8]) -> (u32, u32) {
    let (w, h) = (SMALL.width as usize, SMALL.height as usize);
    let sign = Sign::of(w, h).unwrap();
    let mean = |letters: bool| {
        let (mut sum, mut count) = (0_u32, 0_u32);
        for y in sign.top..sign.top + sign.height {
            for x in sign.left..sign.left + sign.width {
                if sign.on_letter(x, y) == letters {
                    sum += u32::from(luma[y * w + x]);
                    count += 1;
                }
            }
        }
        sum / count
    };
    (mean(true), mean(false))
}

/// What a decoded picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Slate,
    Clip,
    /// The content's picture of this number, with the REPLAY sign or not.
    Content(i64, bool),
}

fn shows(picture: &VideoFrame) -> Shows {
    let near = |luma: u8, wanted: u8| luma.abs_diff(wanted) <= 10;
    let luma = luma(picture);
    let (w, h) = (SMALL.width as usize, SMALL.height as usize);
    // The lower half holds the number: 40 and 210. A slate is 40 all over,
    // the user's picture 150.
    let (above, below) = (luma[(h / 2 - 8) * w + w - 6], luma[(h - 8) * w + 6]);
    if near(above, 40) && near(below, 40) {
        return Shows::Slate;
    }
    if near(above, CLIP_LUMA) && near(below, CLIP_LUMA) {
        return Shows::Clip;
    }
    let (letters, around) = sign_luma(luma);
    Shows::Content(i64::from(SMALL.number(picture)), letters > around + 60)
}

#[test]
fn a_delay_shows_the_slate_and_the_users_picture_and_an_encoder_restart_never_shows_live() {
    if skipped("a_delay_shows_the_slate_and_the_users_picture_and_an_encoder_restart") {
        return;
    }
    let mut live = Live::start(
        8,
        DelayProfile::Balanced,
        &DelayEffectsPreferences {
            filler: DelayFiller::Media(std::env::temp_dir().join("brb.png")),
            max_replays: 1,
            ..DelayEffectsPreferences::DEFAULT
        },
    );
    live.run(5);
    wait("the slate to be sent", || {
        !live.sent.packets.lock().unwrap().is_empty()
    });
    wait("the clips to be prepared", || {
        live.prepared.load(Ordering::Acquire)
    });
    live.run(12 * FPS - 5);
    let restart = live.frame;
    live.restart();
    live.run(20 * FPS);
    let readout = live.delay.readout();
    assert_eq!(readout.state.output, OutputState::ProtectedFallback);
    live.delay.end();

    let pictures: Vec<(i64, Shows)> = live
        .pictures()
        .iter()
        .map(|(at, picture)| (*at, shows(picture)))
        .collect();
    let count = |wanted: Shows| {
        pictures
            .iter()
            .filter(|(_, shown)| *shown == wanted)
            .count()
    };
    assert!(count(Shows::Slate) > 0, "the slate until the clip is there");
    assert!(count(Shows::Clip) > 5 * 30, "then the user's picture");
    let first = pictures
        .iter()
        .position(|(_, shown)| matches!(shown, Shows::Content(..)))
        .expect("the delayed content");
    assert!(pictures[..first]
        .iter()
        .all(|(_, shown)| matches!(shown, Shows::Slate | Shows::Clip)));
    // The content from its first picture on, in order, 8 s late.
    for (index, (at, shown)) in (0_i64..).zip(&pictures[first..]).take(8 * 30) {
        assert_eq!(*shown, Shows::Content(index, false), "{index}");
        assert!(*at >= frame_ns(index) + 8_000_000_000);
    }
    // After the restart: replays of what was seen, then the picture, and
    // nothing captured since.
    for (at, shown) in &pictures {
        if let Shows::Content(number, _) = shown {
            assert!(*number < restart, "picture {number} of the new session");
            assert!(*at >= frame_ns(*number) + 8_000_000_000, "{number} early");
        }
    }
    let (_, last) = pictures.last().unwrap();
    assert_eq!(*last, Shows::Clip, "replayed once, then the picture");
}

#[test]
fn a_raise_replays_in_slow_motion_with_the_sign_and_a_decrease_plays_faster() {
    if skipped("a_raise_replays_in_slow_motion_with_the_sign_and_a_decrease") {
        return;
    }
    let mut live = Live::start(
        4,
        DelayProfile::Cinematic,
        &DelayEffectsPreferences {
            max_replays: 10,
            replay_sign: true,
            slow_motion: Some(50),
            catch_up: Some(200),
            ..DelayEffectsPreferences::DEFAULT
        },
    );
    // The replay buffer is on: it keeps older content than the delay does.
    let _replay = live.keep(30);
    live.run(18 * FPS);
    assert_eq!(live.delay.readout().state.output, OutputState::Delayed);

    // Slower than real time from here: the codecs of this machine must keep
    // up with the clock.
    live.pace = Duration::from_millis(50);
    let raised = frame_ns(live.frame);
    live.command(10);
    live.run(1);
    std::thread::sleep(Duration::from_secs(1));
    live.run(7 * FPS);
    assert_eq!(live.delay.readout().state.output, OutputState::Delayed);
    assert!(live.delay.readout().current >= Duration::from_secs(10));

    let lowered = frame_ns(live.frame);
    live.delay.set_lowering(LoweringChoice {
        gradual: true,
        save_skipped: false,
    });
    live.command(5);
    live.run(9 * FPS);
    let readout = live.delay.readout();
    assert_eq!(readout.state.output, OutputState::Delayed, "{readout:?}");
    assert!(readout.current >= Duration::from_secs(5));
    assert!(readout.current < Duration::from_secs(7), "{readout:?}");
    live.delay.end();

    let pictures: Vec<(i64, Shows)> = live
        .pictures()
        .iter()
        .map(|(at, picture)| (*at, shows(picture)))
        .collect();
    // The raise: signed pictures, each shown twice as the content is
    // played at half its speed, all at least the new delay old.
    let signed: Vec<(i64, i64)> = pictures
        .iter()
        .filter_map(|(at, shown)| match shown {
            Shows::Content(number, true) => Some((*at, *number)),
            _ => None,
        })
        .collect();
    assert!(
        signed.len() > 60,
        "{} signed pictures: {:?}",
        signed.len(),
        pictures
            .iter()
            .filter(|(at, _)| *at >= raised && *at < lowered)
            .step_by(8)
            .collect::<Vec<_>>()
    );
    for (at, number) in &signed {
        assert!(*at >= raised && *at < lowered);
        assert!(*at >= frame_ns(*number) + 10_000_000_000, "{number} early");
    }
    let steps: Vec<i64> = signed
        .windows(2)
        .map(|pair| pair[1].1 - pair[0].1)
        .collect();
    let still = steps.iter().filter(|step| **step == 0).count();
    assert!(
        still * 10 > steps.len() * 4 && still * 10 < steps.len() * 6,
        "{still} of {} pictures shown again",
        steps.len()
    );
    // The decrease: a stretch where every other picture is left out.
    let faster: Vec<i64> = pictures
        .iter()
        .filter(|(at, _)| *at >= lowered)
        .filter_map(|(_, shown)| match shown {
            Shows::Content(number, false) => Some(*number),
            _ => None,
        })
        .collect();
    let doubled = faster
        .windows(2)
        .filter(|pair| pair[1] - pair[0] == 2)
        .count();
    assert!(doubled > 60, "{doubled} pictures at twice the speed");
    for (at, shown) in &pictures {
        if let Shows::Content(number, _) = shown {
            let least = if *at < raised { 4 } else { 5 };
            assert!(
                *at >= frame_ns(*number) + least * 1_000_000_000,
                "{number} early"
            );
        }
    }
}
