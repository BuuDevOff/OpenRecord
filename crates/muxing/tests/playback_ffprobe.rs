//! Playback checks of written files (TASK 7.8b): the real muxers write
//! fragmented MP4, classic MP4, QuickTime, Matroska and WebM files from
//! rav1e AV1 and real or synthetic audio, then ffprobe and ffmpeg read them
//! back:
//!
//! - **metadata**: container, codec, size, frame rate, sample rate,
//!   channels, language, track name and default flag of every stream, the
//!   start of every stream and the duration of the file and the video;
//! - **seeking**: a seek to several times lands on the latest video
//!   keyframe at or before the target, and a decode after a seek gives the
//!   same pictures as a decode from the start;
//! - **A/V sync**: every picture at its time, the first decoded audio
//!   frame within one video frame of the first picture, the priming not
//!   played (a tone's onset is measured), the same onset in every
//!   container;
//! - **playback**: every file decodes to its end without an error.
//!
//! The video is 90 frames at 30 fps with a keyframe every 30, starting at
//! [`START`] on the capture clock, as a recording's would. Every container
//! that takes AAC gets two AAC tracks: a tone from ffmpeg's encoder (1024
//! samples of priming) and a tone from the platform's (Media Foundation on
//! Windows, ffmpeg's elsewhere). Matroska and WebM also get synthetic Opus
//! silence (no Opus encoder here), and fragmented MP4 the video alone,
//! which takes the single-track writer.
//!
//! Recordings chosen as classic MP4 or MOV are written as fragmented MP4
//! and finished in place at their stop (ADR-0264): two more cases, AV1
//! and both AAC tracks finished as MP4 and as MOV, take every check, and
//! one more check reads their layout, brand and creation time.
//!
//! Without ffprobe or ffmpeg on `PATH` each test prints `SKIPPED` and
//! passes, unless `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI runner).

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode,
    PacketFraming, QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};
use openrecord_muxing::{finish_in_place, scan_matroska, ClassicFlavor, Muxer};
use serde_json::Value;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
/// Three seconds of video.
const FRAMES: i64 = 90;
/// A keyframe every second.
const GOP: i64 = 30;
const FPS: f64 = 30.0;
const AUDIO_RATE: u32 = 48_000;
/// Where the first picture sits on the capture clock: files start at 0
/// whatever the clock said.
const START: Timestamp = Timestamp::new(7 * 30, 30);
/// One video frame, the A/V tolerance.
const FRAME_SECONDS: f64 = 1.0 / FPS;
/// When every file says it was made, as ffprobe writes it.
const CREATED: &str = "2027-01-15T08:00:00.000000Z";

/// [`CREATED`] as a time.
fn created() -> SystemTime {
    UNIX_EPOCH + Duration::from_hours(500_000)
}

// ---------------------------------------------------------------- tools

/// Whether the checks must run (the Linux CI runner installs ffmpeg).
fn required() -> bool {
    std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1")
}

/// Whether ffprobe and ffmpeg both run; prints `SKIPPED` for `test` when
/// they do not and are not required.
fn tools_present(test: &str) -> bool {
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    };
    if runs("ffprobe") && runs("ffmpeg") {
        return true;
    }
    assert!(
        !required(),
        "ffprobe and ffmpeg are required but do not run"
    );
    println!("SKIPPED {test}: ffprobe or ffmpeg is not on PATH");
    false
}

/// Run `tool` with `args` and return its standard output; fails the test
/// with the standard error when the tool fails.
fn run(tool: &str, args: &[&str]) -> Vec<u8> {
    let output = Command::new(tool)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{tool} does not run: {error}"));
    assert!(
        output.status.success(),
        "{tool} {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// ffprobe's JSON report for `args` on `path`.
fn probe(path: &Path, args: &[&str]) -> Value {
    let mut all = vec!["-v", "error", "-of", "json"];
    all.extend_from_slice(args);
    all.push(path.to_str().expect("UTF-8 test path"));
    serde_json::from_slice(&run("ffprobe", &all)).expect("ffprobe JSON")
}

/// A JSON field ffprobe writes as a decimal string, as a number.
fn seconds(value: &Value) -> f64 {
    value
        .as_str()
        .and_then(|text| text.parse().ok())
        .unwrap_or_else(|| panic!("not a time: {value}"))
}

// ---------------------------------------------------------------- media

/// A moving gradient with a moving bright square, in I420: every picture
/// differs from the others.
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let shift = usize::try_from(index).unwrap() * 3;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y + usize::try_from(index).unwrap()) % 100 + 16).unwrap()
            };
        }
    }
    data[w * h..].fill(128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(START.ticks + index, 30),
    }
}

/// The rav1e packets and `av1C` record, encoded once for every test.
fn av1() -> &'static (Vec<EncodedPacket>, Bytes) {
    static AV1: OnceLock<(Vec<EncodedPacket>, Bytes)> = OnceLock::new();
    AV1.get_or_init(|| {
        let config = VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: WIDTH,
            height: HEIGHT,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 32 },
            gop: GopConfig {
                keyframe_interval_frames: u32::try_from(GOP).unwrap(),
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        };
        let mut encoder =
            block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config))
                .expect("rav1e opens");
        let mut packets = Vec::new();
        for index in 0..FRAMES {
            let input = frame(index);
            loop {
                match encoder.feed(&input) {
                    Ok(()) => break,
                    Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                    Err(error) => panic!("encode failed: {error}"),
                }
            }
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        assert_eq!(packets.len(), usize::try_from(FRAMES).unwrap());
        let keyframes: Vec<i64> = (0..FRAMES)
            .filter(|&index| packets[usize::try_from(index).unwrap()].is_keyframe)
            .collect();
        assert_eq!(keyframes, [0, GOP, 2 * GOP], "rav1e keeps the GOP");
        (packets, encoder.codec_config().expect("av1C record"))
    })
}

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FrameRate::FPS_30.num,
        codec_config: Some(av1().1.clone()),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// An encoded audio stream: packets in decoding order and what its track
/// needs to know.
#[derive(Debug, Clone)]
struct Audio {
    codec: AudioCodec,
    config: Bytes,
    priming: u32,
    frame_samples: u32,
    packets: Vec<EncodedPacket>,
}

impl Audio {
    fn track(&self, name: &str, language: [u8; 3], default: bool) -> TrackConfig {
        TrackConfig::Audio(AudioTrackConfig {
            codec: self.codec,
            sample_rate: AUDIO_RATE,
            channels: 1,
            timescale: AUDIO_RATE,
            codec_config: Some(self.config.clone()),
            priming_samples: self.priming,
            frame_samples: self.frame_samples,
            name: name.into(),
            language,
            default,
            avg_bitrate: 96_000,
            max_bitrate: 96_000,
        })
    }
}

/// Three seconds of a 440 Hz tone at a quarter of full scale from the
/// first picture, as AAC from the platform's encoder, encoded once for
/// every test: Media Foundation's on Windows, whose delay the encoder
/// measures with Media Foundation's decoder.
#[cfg(windows)]
fn platform_aac() -> &'static Audio {
    use openrecord_application::ports::encoding::{AudioEncoder, AudioEncoderConfig};
    use openrecord_audio_codecs::MfAacEncoder;
    use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat};

    static AAC: OnceLock<Audio> = OnceLock::new();
    AAC.get_or_init(|| {
        let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: AUDIO_RATE,
            channels: 1,
            bitrate_kbps: 96,
        })
        .expect("Media Foundation AAC encoder");
        let first = START.rescale(AUDIO_RATE).unwrap().ticks;
        let mut packets = Vec::new();
        for block in 0..AUDIO_RATE * 3 / 480 {
            let data: Vec<u8> = (0..480)
                .flat_map(|i| {
                    let at = f64::from(block * 480 + i) / f64::from(AUDIO_RATE);
                    #[allow(clippy::cast_possible_truncation)]
                    let sample = (0.25 * (std::f64::consts::TAU * 440.0 * at).sin()) as f32;
                    sample.to_le_bytes()
                })
                .collect();
            encoder
                .feed(&AudioFrame {
                    format: SampleFormat::F32Interleaved,
                    layout: ChannelLayout::Mono,
                    sample_rate: AUDIO_RATE,
                    samples_per_channel: 480,
                    data: Arc::from(data),
                    pts: Timestamp::new(first + i64::from(block * 480), AUDIO_RATE),
                })
                .expect("feed audio");
            encoder.drain(&mut packets).expect("drain audio");
        }
        encoder.flush(&mut packets).expect("flush audio");
        Audio {
            codec: AudioCodec::Aac,
            config: encoder.codec_config().expect("AudioSpecificConfig"),
            priming: encoder.delay_samples(),
            frame_samples: 1024,
            packets,
        }
    })
}

/// Where no platform encoder is here, ffmpeg's.
#[cfg(not(windows))]
fn platform_aac() -> &'static Audio {
    ffmpeg_aac()
}

/// Three seconds of a 440 Hz tone at an eighth of full scale from the
/// first picture, as AAC from ffmpeg's encoder (its ADTS frames, 1024
/// samples of priming), encoded once for every test. Only called once
/// ffmpeg is known to run.
fn ffmpeg_aac() -> &'static Audio {
    static AAC: OnceLock<Audio> = OnceLock::new();
    AAC.get_or_init(|| {
        let adts = run(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=3",
                "-ac",
                "1",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-f",
                "adts",
                "pipe:1",
            ],
        );
        let priming = 1024;
        let first = START.rescale(AUDIO_RATE).unwrap().ticks - priming;
        let mut packets = Vec::new();
        let mut config = None;
        let mut at = 0;
        while at + 7 <= adts.len() {
            let header = &adts[at..at + 7];
            assert_eq!(header[0], 0xFF, "ADTS sync");
            let header_len = if header[1] & 1 == 1 { 7 } else { 9 };
            let profile = (header[2] >> 6) + 1;
            let rate_index = (header[2] >> 2) & 0x0F;
            let channels = ((header[2] & 1) << 2) | (header[3] >> 6);
            let length = (usize::from(header[3] & 0x03) << 11)
                | (usize::from(header[4]) << 3)
                | usize::from(header[5] >> 5);
            config.get_or_insert_with(|| {
                let asc = (u16::from(profile) << 11)
                    | (u16::from(rate_index) << 7)
                    | (u16::from(channels) << 3);
                Bytes::copy_from_slice(&asc.to_be_bytes())
            });
            let pts = Timestamp::new(
                first + 1024 * i64::try_from(packets.len()).unwrap(),
                AUDIO_RATE,
            );
            packets.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::copy_from_slice(&adts[at + header_len..at + length]),
                pts,
                dts: pts,
                is_keyframe: true,
            });
            at += length;
        }
        Audio {
            codec: AudioCodec::Aac,
            config: config.expect("an ADTS frame"),
            priming: 1024,
            frame_samples: 1024,
            packets,
        }
    })
}

/// Three seconds of Opus silence from the first picture with 312 samples
/// of pre-skip. Each packet is the 20 ms CELT silence frame (TOC `0xF8`:
/// full band, mono, one frame), which decoders take as is.
fn opus() -> Audio {
    let pre_skip: u16 = 312;
    let mut head = b"OpusHead".to_vec();
    head.push(1); // version
    head.push(1); // channels
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&AUDIO_RATE.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]); // gain, mapping family 0
    let first = START.rescale(AUDIO_RATE).unwrap().ticks - i64::from(pre_skip);
    let count = (i64::from(AUDIO_RATE) * 3 + i64::from(pre_skip) + 959) / 960;
    let packets = (0..count)
        .map(|k| {
            let at = Timestamp::new(first + 960 * k, AUDIO_RATE);
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from_static(&[0xF8, 0xFF, 0xFE]),
                pts: at,
                dts: at,
                is_keyframe: true,
            }
        })
        .collect();
    Audio {
        codec: AudioCodec::Opus,
        config: Bytes::from(head),
        priming: u32::from(pre_skip),
        frame_samples: 960,
        packets,
    }
}

// ---------------------------------------------------------------- files

fn output(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("playback");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn extension(container: Container) -> &'static str {
    match container {
        Container::FMp4 | Container::Mp4 => "mp4",
        Container::Mov => "mov",
        Container::Mkv => "mkv",
        Container::WebM => "webm",
    }
}

/// Write the AV1 video and `audio` (track 1 onwards) as `container`, the
/// packets interleaved by decoding time as a mux thread receives them.
fn write(container: Container, name: &str, audio: &[(&Audio, TrackConfig)]) -> PathBuf {
    let path = output(&format!("{name}.{}", extension(container)));
    let _ = std::fs::remove_file(&path);
    let mut tracks = vec![video_track()];
    let mut packets: Vec<(usize, EncodedPacket)> =
        av1().0.iter().cloned().map(|packet| (0, packet)).collect();
    for (index, (stream, track)) in audio.iter().enumerate() {
        tracks.push(track.clone());
        packets.extend(stream.packets.iter().cloned().map(|p| (index + 1, p)));
    }
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = Muxer::default()
        .with_creation_time(created())
        .open(container, tracks, Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in &packets {
        writer.write_packet(*track, packet).expect("write packet");
    }
    let summary = writer.finish().expect("finish");
    assert!(
        summary.duration >= Duration::from_secs(3),
        "{container:?}: {summary:?}"
    );
    path
}

/// An audio track as the checks expect to read it back.
#[derive(Debug, Clone, Copy)]
struct Expected {
    /// ffprobe's codec name.
    codec: &'static str,
    name: &'static str,
    language: &'static str,
    default: bool,
    /// For a tone, how far from the first picture its onset may be heard,
    /// in seconds.
    onset_within: Option<f64>,
    /// The encoder's priming, in samples.
    priming: u32,
}

impl Expected {
    fn priming_seconds(&self) -> f64 {
        f64::from(self.priming) / f64::from(AUDIO_RATE)
    }
}

/// A written file and what it should hold.
#[derive(Debug)]
struct Case {
    label: String,
    container: Container,
    path: PathBuf,
    audio: Vec<Expected>,
    /// Written as fragmented MP4 and finished in place (ADR-0264).
    finished: bool,
}

/// A recording chosen as `container`, classic MP4 or MOV: fragmented MP4
/// while it records, then finished in place, under the name `name` with
/// the container's extension.
fn finished(container: Container, name: &str, audio: &[(&Audio, TrackConfig)]) -> PathBuf {
    let flavor = match container {
        Container::Mov => ClassicFlavor::QuickTime,
        _ => ClassicFlavor::Mp4,
    };
    let recorded = write(Container::FMp4, &format!("{name}-recorded"), audio);
    let path = output(&format!("{name}.{}", extension(container)));
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&recorded, &path).unwrap();
    let done = finish_in_place(&path, flavor).unwrap_or_else(|error| panic!("{name}: {error}"));
    assert!(!done.already, "{name}");
    assert_eq!(std::fs::metadata(&path).unwrap().len(), done.len);
    path
}

impl Case {
    fn is_matroska(&self) -> bool {
        matches!(self.container, Container::Mkv | Container::WebM)
    }
}

/// Every container that takes AAC.
const AAC_CONTAINERS: [Container; 4] = [
    Container::FMp4,
    Container::Mp4,
    Container::Mov,
    Container::Mkv,
];

/// Whether ffprobe may say that something with `priming` seconds of
/// priming starts at `start`: at 0 where it hides the priming. ffprobe 8.0
/// hides it in the MP4 family only; in Matroska it shows the priming where
/// the file puts it (`CodecDelay` taken off the block times, as RFC 9559
/// says), just before 0, so that what is heard starts at 0 all the same.
fn starts_at_zero(case: &Case, start: f64, priming: f64) -> bool {
    start.abs() < 1e-6 || (case.is_matroska() && priming > 0.0 && (start + priming).abs() < 1e-3)
}

/// Every file of a check, written under a name of its own: AV1 with two
/// AAC tracks (a default French one and an English one) in every
/// container that takes AAC, and AV1 with Opus in Matroska and WebM.
fn every_case(test: &str) -> Vec<Case> {
    // ffmpeg's AAC with 1024 samples of priming: had the priming been
    // played, the tone would start 21 ms late.
    let commentary = Expected {
        codec: "aac",
        name: "Commentary",
        language: "fra",
        default: true,
        onset_within: Some(0.005),
        priming: ffmpeg_aac().priming,
    };
    // The platform's AAC. Media Foundation's encoder reports the delay
    // its own decoder adds (0 samples), and ffmpeg's decoder plays its
    // tone about 9.5 ms late: within a frame, not within 5 ms.
    let microphone = Expected {
        codec: "aac",
        name: "Microphone",
        language: "eng",
        default: false,
        onset_within: Some(FRAME_SECONDS),
        priming: platform_aac().priming,
    };
    let opus = opus();
    let silence = Expected {
        codec: "opus",
        name: "Silence",
        language: "deu",
        default: true,
        onset_within: None,
        priming: opus.priming,
    };
    // One video track alone takes the single-track fragmented MP4 writer.
    let mut cases = vec![Case {
        label: "FMp4, video only".into(),
        container: Container::FMp4,
        path: write(Container::FMp4, &format!("{test}-FMp4-video"), &[]),
        audio: Vec::new(),
        finished: false,
    }];
    let tracks: Vec<(&Audio, TrackConfig)> =
        [(commentary, ffmpeg_aac()), (microphone, platform_aac())]
            .iter()
            .map(|(expected, aac)| {
                let language = expected.language.as_bytes().try_into().unwrap();
                (*aac, aac.track(expected.name, language, expected.default))
            })
            .collect();
    for container in AAC_CONTAINERS {
        cases.push(Case {
            label: format!("{container:?} + AAC"),
            container,
            path: write(container, &format!("{test}-{container:?}-aac"), &tracks),
            audio: vec![commentary, microphone],
            finished: false,
        });
    }
    for container in [Container::Mp4, Container::Mov] {
        cases.push(Case {
            label: format!("{container:?} finished in place + AAC"),
            container,
            path: finished(
                container,
                &format!("{test}-{container:?}-finished"),
                &tracks,
            ),
            audio: vec![commentary, microphone],
            finished: true,
        });
    }
    for container in [Container::Mkv, Container::WebM] {
        let track = opus.track(silence.name, *b"deu", silence.default);
        cases.push(Case {
            label: format!("{container:?} + Opus"),
            container,
            path: write(
                container,
                &format!("{test}-{container:?}-opus"),
                &[(&opus, track)],
            ),
            audio: vec![silence],
            finished: false,
        });
    }
    cases
}

/// Decoded frames of one stream: presentation time and samples (0 for
/// pictures), from a decode of the whole file.
fn decoded_frames(path: &Path, stream: &str) -> Vec<(f64, u64)> {
    let report = probe(
        path,
        &[
            "-select_streams",
            stream,
            "-show_entries",
            "frame=pts_time,nb_samples",
        ],
    );
    report["frames"]
        .as_array()
        .expect("frames")
        .iter()
        .map(|frame| {
            (
                seconds(&frame["pts_time"]),
                frame["nb_samples"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

/// The MD5 of every picture ffmpeg decodes from `args` (`framemd5`).
fn picture_hashes(args: &[&str]) -> Vec<String> {
    let mut all = vec!["-v", "error"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["-map", "0:v:0", "-f", "framemd5", "pipe:1"]);
    String::from_utf8(run("ffmpeg", &all))
        .expect("framemd5 text")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.rsplit(',').next().unwrap().trim().to_owned())
        .collect()
}

/// When the tone of audio stream `stream` starts, in seconds of the
/// file: the first decoded frame's time plus the index of the first
/// sample above a fortieth of full scale.
fn tone_onset(path: &Path, stream: usize, first_frame: f64) -> f64 {
    let map = format!("0:a:{stream}");
    let pcm = run(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-i",
            path.to_str().unwrap(),
            "-map",
            &map,
            "-f",
            "s16le",
            "-ac",
            "1",
            "pipe:1",
        ],
    );
    // A fortieth of full scale: a fifth of the quieter tone's peak.
    let threshold = i16::MAX / 40;
    let first = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .position(|sample| i16::from_le_bytes(*sample).abs() > threshold)
        .expect("the tone is heard");
    first_frame + f64::from(u32::try_from(first).unwrap()) / f64::from(AUDIO_RATE)
}

// ---------------------------------------------------------------- checks

/// The crate's own reader finds each audio track's priming in its
/// `CodecDelay`, to the nanosecond, and its first block at that much after
/// the time it is played at, as RFC 9559 asks: taken off, the first sample
/// after the priming plays with the first picture, at 0.
fn check_matroska_delays(case: &Case) {
    let label = &case.label;
    let scan = scan_matroska(&std::fs::read(&case.path).unwrap()).expect("our own file");
    for (track, expected) in scan.tracks[1..].iter().zip(&case.audio) {
        let name = expected.name;
        let priming_ns = u64::from(expected.priming) * 1_000_000_000 / u64::from(AUDIO_RATE);
        assert_eq!(track.name.as_deref(), Some(name), "{label}");
        assert_eq!(track.codec_delay_ns, priming_ns, "{label}, {name}");
        let first = scan
            .blocks
            .iter()
            .find(|block| block.track == track.number)
            .expect("audio blocks");
        assert_eq!(first.time, 0, "{label}, {name}");
    }
}

#[test]
fn every_stream_reports_its_codec_size_rate_language_name_and_default_flag() {
    if !tools_present("metadata") {
        return;
    }
    for case in every_case("metadata") {
        let report = probe(
            &case.path,
            &[
                "-show_entries",
                "stream=codec_type,codec_name,width,height,r_frame_rate,sample_rate,channels,\
                 start_time,duration:stream_tags=language,title,handler_name:\
                 stream_disposition=default:format=format_name,duration,start_time",
            ],
        );
        let label = &case.label;
        println!("{label}: {report}");
        let format = &report["format"];
        let family = if case.is_matroska() {
            "matroska"
        } else {
            "mp4"
        };
        assert!(
            format["format_name"].as_str().unwrap().contains(family),
            "{label}: {format}"
        );
        let longest_priming = case
            .audio
            .iter()
            .map(Expected::priming_seconds)
            .fold(0.0, f64::max);
        assert!(
            starts_at_zero(&case, seconds(&format["start_time"]), longest_priming),
            "{label}: {format}"
        );
        if case.is_matroska() {
            check_matroska_delays(&case);
        }
        // Three seconds of video. The audio runs on by its encoder's
        // padding, less than one packet, which the muxing port does not
        // know about and so cannot trim. In fragmented MP4 ffprobe also
        // counts the priming: the edit lists leave their duration 0
        // (unknown while fragments are written) and ffprobe then takes
        // the whole media's.
        let mut longest = 3.0 + 1024.0 / f64::from(AUDIO_RATE);
        if case.container == Container::FMp4 && !case.audio.is_empty() {
            longest += 1024.0 / f64::from(AUDIO_RATE);
        }
        let duration = seconds(&format["duration"]);
        assert!(
            (3.0 - 1e-3..longest).contains(&duration),
            "{label}: duration {duration}"
        );

        let streams = report["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 1 + case.audio.len(), "{label}");
        let video = &streams[0];
        assert_eq!(video["codec_type"], "video", "{label}");
        assert_eq!(video["codec_name"], "av1", "{label}");
        assert_eq!(video["width"], WIDTH, "{label}");
        assert_eq!(video["height"], HEIGHT, "{label}");
        assert_eq!(video["r_frame_rate"], "30/1", "{label}");
        assert_eq!(video["disposition"]["default"], 1, "{label}");
        assert!(seconds(&video["start_time"]).abs() < 1e-6, "{label}");
        // Matroska has no duration per track, the MP4 family has.
        if !case.is_matroska() {
            assert!(
                (seconds(&video["duration"]) - 3.0).abs() < 1e-6,
                "{label}: {video}"
            );
        }

        for (audio, expected) in streams[1..].iter().zip(&case.audio) {
            assert_eq!(audio["codec_type"], "audio", "{label}");
            assert_eq!(audio["codec_name"], expected.codec, "{label}");
            assert_eq!(audio["sample_rate"], AUDIO_RATE.to_string(), "{label}");
            assert_eq!(audio["channels"], 1, "{label}");
            assert_eq!(audio["tags"]["language"], expected.language, "{label}");
            // MP4 and QuickTime carry the name as the handler name,
            // Matroska as the track's Name.
            let name = if case.is_matroska() {
                &audio["tags"]["title"]
            } else {
                &audio["tags"]["handler_name"]
            };
            assert_eq!(name, expected.name, "{label}");
            assert_eq!(
                audio["disposition"]["default"],
                u8::from(expected.default),
                "{label}: {}",
                expected.name
            );
            let start = seconds(&audio["start_time"]);
            assert!(
                starts_at_zero(&case, start, expected.priming_seconds()),
                "{label}, {}: starts at {start} s",
                expected.name
            );
        }
    }
}

#[test]
fn a_seek_lands_on_the_latest_keyframe_at_or_before_the_target() {
    if !tools_present("seek") {
        return;
    }
    // Keyframes are at 0, 1 and 2 s. ffmpeg rounds the target to the
    // nearest tick of the video track (1/30 s in MP4), so a target less
    // than half a frame before a keyframe seeks to that keyframe: the
    // targets stay clear of it.
    let targets: [f64; 8] = [0.0, 0.5, 0.95, 1.0, 1.4, 2.0, 2.5, 2.95];
    for case in every_case("seek") {
        for target in targets {
            // ffprobe seeks to the latest point at or before the start of
            // the interval, then reads one video packet.
            let interval = format!("{target}%+#1");
            let report = probe(
                &case.path,
                &[
                    "-select_streams",
                    "v:0",
                    "-read_intervals",
                    &interval,
                    "-show_entries",
                    "packet=pts_time,flags",
                ],
            );
            let packet = &report["packets"][0];
            let landed = seconds(&packet["pts_time"]);
            let keyframe = target.floor();
            println!("{}: seek to {target} s lands at {landed} s", case.label);
            assert!(
                packet["flags"].as_str().unwrap().starts_with('K'),
                "{}: seek to {target} s lands on a picture that is not a keyframe: {packet}",
                case.label
            );
            assert!(
                (landed - keyframe).abs() < 1e-3,
                "{}: seek to {target} s lands at {landed} s, not at the keyframe {keyframe} s",
                case.label
            );
        }
    }
}

#[test]
fn a_seek_decodes_the_same_pictures_as_a_decode_from_the_start() {
    if !tools_present("seek decode") {
        return;
    }
    for case in every_case("seek-decode") {
        let path = case.path.to_str().unwrap();
        let all = picture_hashes(&["-i", path]);
        assert_eq!(
            all.len(),
            usize::try_from(FRAMES).unwrap(),
            "{}",
            case.label
        );
        // Half way through a picture, after a keyframe and before the
        // next one, so ffmpeg decodes from a keyframe before the target.
        for shown in [15_u32, 29, 30, 44, 61, 88] {
            let target = format!("{:.6}", (f64::from(shown) + 0.5) * FRAME_SECONDS);
            let seeked = picture_hashes(&["-ss", &target, "-i", path]);
            // ffmpeg starts at the picture on screen at the target, or at
            // the next one when it drops pictures that start before it.
            let first = all.len() - seeked.len();
            let shown = usize::try_from(shown).unwrap();
            assert!(
                first == shown || first == shown + 1,
                "{}: a seek to {target} s starts at picture {first}",
                case.label
            );
            assert!(
                seeked == all[first..],
                "{}: a seek to {target} s decodes other pictures than a decode from the start",
                case.label
            );
        }
    }
}

#[test]
fn audio_and_video_start_together_and_the_priming_is_not_played() {
    if !tools_present("A/V sync") {
        return;
    }
    println!(
        "platform AAC: {} samples of priming, first packet at {:?}",
        platform_aac().priming,
        platform_aac().packets[0].pts
    );
    let mut onsets = Vec::new();
    for case in every_case("sync") {
        let label = &case.label;
        let video = decoded_frames(&case.path, "v:0");
        assert_eq!(video.len(), usize::try_from(FRAMES).unwrap(), "{label}");
        for (index, (time, _)) in video.iter().enumerate() {
            let expected = f64::from(u32::try_from(index).unwrap()) * FRAME_SECONDS;
            assert!(
                (time - expected).abs() < 1e-3,
                "{label}: picture {index} at {time} s"
            );
        }
        for (stream, expected) in case.audio.iter().enumerate() {
            let frames = decoded_frames(&case.path, &format!("a:{stream}"));
            let first = frames.first().expect("audio frames").0;
            println!("{label}, {}: first audio at {first} s", expected.name);
            assert!(
                (first - video[0].0).abs() <= FRAME_SECONDS,
                "{label}, {}: audio starts at {first} s, video at {} s",
                expected.name,
                video[0].0
            );
            // The priming is dropped, or comes out before the first
            // picture (ffmpeg 8.0 on Matroska): from the first picture on
            // there are three seconds of audio, plus less than one packet
            // of padding.
            let samples: u64 = frames.iter().map(|(_, samples)| samples).sum();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let before = ((video[0].0 - first).max(0.0) * f64::from(AUDIO_RATE)).round() as u64;
            let wanted = u64::from(AUDIO_RATE) * 3;
            assert!(
                (wanted..wanted + 1024).contains(&(samples - before)),
                "{label}, {}: {samples} samples decoded, {before} before the first picture",
                expected.name
            );
            if let Some(within) = expected.onset_within {
                // The tone starts with the first picture.
                let onset = tone_onset(&case.path, stream, first);
                println!("{label}, {}: tone from {onset} s", expected.name);
                assert!(
                    (onset - video[0].0).abs() < within,
                    "{label}, {}: the tone starts at {onset} s",
                    expected.name
                );
                onsets.push((expected.name, onset));
            }
        }
    }
    // Every container plays a track's tone from the same time.
    for (name, onset) in &onsets {
        for (other, at) in &onsets {
            assert!(
                name != other || (onset - at).abs() < 0.001,
                "{name}: {onsets:?}"
            );
        }
    }
}

/// The top-level boxes of the file at `path`.
fn top_level(path: &Path) -> Vec<String> {
    let data = std::fs::read(path).unwrap();
    let mut kinds = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
        let size = match size {
            1 => usize::try_from(u64::from_be_bytes(
                data[at + 8..at + 16].try_into().unwrap(),
            ))
            .unwrap(),
            size => usize::try_from(size).unwrap(),
        };
        kinds.push(String::from_utf8_lossy(&data[at + 4..at + 8]).into_owned());
        at += size;
    }
    kinds
}

#[test]
fn a_recording_finished_in_place_is_classic_with_its_brand_and_creation_time() {
    if !tools_present("finished") {
        return;
    }
    let cases = every_case("finished");
    for case in cases.iter().filter(|case| case.finished) {
        let label = &case.label;
        assert_eq!(top_level(&case.path), ["ftyp", "mdat", "moov"], "{label}");
        let report = probe(
            &case.path,
            &["-show_entries", "format_tags=major_brand,creation_time"],
        );
        let tags = &report["format"]["tags"];
        println!("{label}: {tags}");
        let brand = if case.container == Container::Mov {
            "qt  "
        } else {
            "isom"
        };
        assert_eq!(tags["major_brand"], brand, "{label}");
        assert_eq!(tags["creation_time"], CREATED, "{label}");
        // ffmpeg warns of nothing more than in the classic writer's file
        // of the same container and tracks: no fragment, no second moov,
        // nothing skipped. (Both get ffmpeg's note on the tracks' `name`
        // user data, which every MP4 writer here writes.)
        let classic = cases
            .iter()
            .find(|other| !other.finished && other.container == case.container)
            .expect("the classic writer's file");
        assert_eq!(
            warnings(&case.path),
            warnings(&classic.path),
            "{label} against {}",
            classic.label
        );
    }
}

/// What ffmpeg warns of while it reads every packet of the file at
/// `path`, without the addresses it prints.
fn warnings(path: &Path) -> Vec<String> {
    let output = Command::new("ffmpeg")
        .args(["-v", "warning", "-i"])
        .arg(path)
        .args(["-map", "0", "-c", "copy", "-f", "null", "-"])
        .output()
        .expect("ffmpeg runs");
    assert!(output.status.success(), "{}", path.display());
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(|line| match line.split_once("] ") {
            Some((_, message)) => message.to_owned(),
            None => line.to_owned(),
        })
        .collect()
}

#[test]
fn every_file_decodes_to_the_end_without_an_error() {
    if !tools_present("decode") {
        return;
    }
    for case in every_case("decode") {
        let holds_opus = case.audio.iter().any(|audio| audio.codec == "opus");
        let output = Command::new("ffmpeg")
            .args(["-v", "error", "-xerror"])
            .args(support::read_options(holds_opus))
            .arg("-i")
            .arg(&case.path)
            .args(["-map", "0", "-f", "null", "-"])
            .output()
            .expect("ffmpeg runs");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && errors.trim().is_empty(),
            "{}: {errors}",
            case.label
        );
    }
}
