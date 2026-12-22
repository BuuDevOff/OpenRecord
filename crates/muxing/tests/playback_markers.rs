//! Picture-exact playback checks of written files (TASK.md 7.8b, the
//! verification side of 7.5j). Every picture carries its own index as a
//! row of black and white blocks, three of them a white flash, and every
//! audio track a 1 kHz click on each flash. The real muxers write rav1e
//! AV1 with that audio, then ffprobe and ffmpeg decode the files and read
//! the markers back:
//!
//! - **pictures and duration**: a decode from the start shows the
//!   pictures 0 to 89 in order, each at its time; the file lasts three
//!   seconds to within one frame;
//! - **seeking**: a fast seek (`-noaccurate_seek`) shows the keyframe at
//!   or before the target, an accurate seek the picture on screen at the
//!   target, and both go on with the next pictures in order;
//! - **A/V sync**: each click is heard within one audio frame (1024
//!   samples) of its flash, in the middle of the file and not only at its
//!   start, for AAC from Media Foundation (Windows) and from ffmpeg, and
//!   within a millisecond (Matroska's tick) for FLAC and PCM, which have no codec delay;
//! - **metadata**: the creation time of the file (and of every track in
//!   the MP4 family), and the name, language and default flag of every
//!   track.
//!
//! Files: fragmented MP4 with the video alone (the single-track writer)
//! and with two AAC tracks; classic MP4, QuickTime and Matroska with the
//! same two AAC tracks; Matroska with FLAC and PCM; WebM with the video
//! alone (no Opus encoder here, so WebM's sync is not checked); and the
//! fragmented MP4 and Matroska files remuxed to classic MP4 by
//! [`FileRemuxer`], as a user's remux does.
//!
//! Without ffprobe or ffmpeg on `PATH` each test prints `SKIPPED` and
//! passes, unless `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI runner).

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::remux::Remuxer;
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder, FLAC_BLOCK_SAMPLES};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat, PCM_PACKET_SAMPLES};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::{FileRemuxer, Muxer};
use serde_json::Value;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 96;
/// Three seconds of video.
const FRAMES: i64 = 90;
/// A keyframe every second.
const GOP: i64 = 30;
const FPS: f64 = 30.0;
const RATE: u32 = 48_000;
/// Where the first picture sits on the capture clock: files start at 0
/// whatever the clock said.
const START: Timestamp = Timestamp::new(7 * 30, 30);
const FRAME_SECONDS: f64 = 1.0 / FPS;
/// One AAC frame, the A/V tolerance of AAC tracks.
const AAC_FRAME_SECONDS: f64 = 1024.0 / 48_000.0;
/// The A/V tolerance of FLAC and PCM tracks, which have no codec delay:
/// one millisecond, as Matroska rounds the pictures' times to it.
const LOSSLESS_SECONDS: f64 = 0.001;
/// The flashing pictures: off the keyframes, and off the AAC frame grid
/// (picture 47 starts at sample 75 200, 73.4 AAC frames in).
const FLASHES: [i64; 3] = [17, 47, 77];

// The marker: bit `b` of the picture's index (least significant first) is
// a block of `BLOCK_W` x `BLOCK_H` pixels from `MARK_X + b * BLOCK_W`,
// white for 1 and black for 0. Below `FLASH_TOP` the picture is black,
// or white on a flash.
const BITS: usize = 7;
const MARK_X: usize = 10;
const BLOCK_W: usize = 20;
const BLOCK_H: usize = 24;
const FLASH_TOP: usize = 48;
const BLACK: u8 = 16;
const WHITE: u8 = 235;

/// When every file says it was made: 2026-12-22 12:00:00 UTC.
fn created() -> SystemTime {
    UNIX_EPOCH + Duration::from_hours(499_428)
}
/// [`created`] as ffprobe writes a `creation_time` tag.
const CREATED: &str = "2026-12-22T12:00:00.000000Z";

/// A click: 20 ms of 1 kHz at half of full scale, from silence.
const CLICK_LEVEL: f64 = 0.5;
const CLICK_SAMPLES: usize = 960;

// ---------------------------------------------------------------- tools

/// Whether the checks must run (the Linux CI runner installs ffmpeg).
fn required() -> bool {
    std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1")
}

fn runs(tool: &str) -> bool {
    Command::new(tool)
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Whether ffprobe and ffmpeg both run; prints `SKIPPED` for `test` when
/// they do not and are not required.
fn tools_present(test: &str) -> bool {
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
/// with the standard error when the tool fails or complains.
fn run(tool: &str, args: &[&str]) -> Vec<u8> {
    let output = Command::new(tool)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{tool} does not run: {error}"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stderr.trim().is_empty(),
        "{tool} {args:?}: {stderr}"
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

fn usize_of(value: i64) -> usize {
    usize::try_from(value).unwrap()
}

fn f64_of(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap())
}

// ---------------------------------------------------------------- media

/// Picture `index`: its marker, a bar that moves so that every picture
/// differs below the marker too, and the flash area.
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let number = usize_of(index);
    let mut data = vec![128_u8; w * h * 3 / 2];
    for bit in 0..BITS {
        let value = if (number >> bit) & 1 == 1 {
            WHITE
        } else {
            BLACK
        };
        let left = MARK_X + bit * BLOCK_W;
        for y in 0..BLOCK_H {
            data[y * w + left..y * w + left + BLOCK_W].fill(value);
        }
    }
    let bar = (number * 5) % (w - 8);
    for y in BLOCK_H + 4..FLASH_TOP - 4 {
        data[y * w + bar..y * w + bar + 8].fill(WHITE);
    }
    let flash = if FLASHES.contains(&index) {
        WHITE
    } else {
        BLACK
    };
    data[FLASH_TOP * w..h * w].fill(flash);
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

/// What a decoded picture (8-bit luma, `WIDTH` x `HEIGHT`) shows: the
/// index of its marker and whether it flashes. Each block is read as the
/// mean of its middle, far from the edges the encoder blurs.
fn read_picture(luma: &[u8]) -> (usize, bool) {
    let w = WIDTH as usize;
    let mean = |left: usize, top: usize, right: usize, bottom: usize| {
        let mut sum = 0_u32;
        for y in top..bottom {
            sum += luma[y * w + left..y * w + right]
                .iter()
                .map(|&v| u32::from(v))
                .sum::<u32>();
        }
        f64::from(sum) / f64_of((right - left) * (bottom - top))
    };
    let mut index = 0;
    for bit in 0..BITS {
        let left = MARK_X + bit * BLOCK_W;
        if mean(left + 6, 8, left + BLOCK_W - 6, BLOCK_H - 8) > 128.0 {
            index |= 1 << bit;
        }
    }
    let flash = mean(20, FLASH_TOP + 12, w - 20, HEIGHT as usize - 12) > 128.0;
    (index, flash)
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
        assert_eq!(packets.len(), usize_of(FRAMES));
        let keyframes: Vec<i64> = (0..FRAMES)
            .filter(|&index| packets[usize_of(index)].is_keyframe)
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

/// Three seconds of mono audio from the first picture: silence with a
/// click from the start of each flashing picture.
fn click_samples() -> Vec<f32> {
    let per_picture = usize_of(i64::from(RATE)) / 30;
    let mut samples = vec![0.0_f32; per_picture * usize_of(FRAMES)];
    for flash in FLASHES {
        let first = usize_of(flash) * per_picture;
        for (offset, sample) in samples[first..first + CLICK_SAMPLES].iter_mut().enumerate() {
            let at = f64_of(offset) / f64::from(RATE);
            #[allow(clippy::cast_possible_truncation)]
            let value = (CLICK_LEVEL * (TAU * 1000.0 * at).sin()) as f32;
            *sample = value;
        }
    }
    samples
}

/// An encoded audio track and how it is expected to read back.
#[derive(Debug, Clone)]
struct Audio {
    track: AudioTrackConfig,
    packets: Vec<EncodedPacket>,
    /// ffprobe's codec name.
    codec_name: &'static str,
    /// How far from its flash a click may be heard, in seconds.
    sync_within: f64,
}

impl Audio {
    fn named(&self, name: &str, language: [u8; 3], default: bool) -> Self {
        let mut named = self.clone();
        named.track.name = name.into();
        named.track.language = language;
        named.track.default = default;
        named
    }
}

/// Feed the clicks to `encoder` in 10 ms frames from the first picture,
/// as a recording's tap does, then flush; the track as a recording
/// declares it.
fn encode(
    mut encoder: Box<dyn AudioEncoder>,
    frame_samples: u32,
    codec_name: &'static str,
    sync_within: f64,
) -> Audio {
    let config = *encoder.config();
    let first = START.rescale(RATE).unwrap().ticks;
    let mut packets = Vec::new();
    for (block, chunk) in click_samples().chunks(480).enumerate() {
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::Mono,
            sample_rate: RATE,
            samples_per_channel: 480,
            data: Arc::from(
                chunk
                    .iter()
                    .flat_map(|s| s.to_le_bytes())
                    .collect::<Vec<u8>>(),
            ),
            pts: Timestamp::new(first + 480 * i64::try_from(block).unwrap(), RATE),
        };
        encoder.feed(&frame).expect("feed audio");
        encoder.drain(&mut packets).expect("drain audio");
    }
    encoder.flush(&mut packets).expect("flush audio");
    let bitrate = config.bitrate_kbps * 1000;
    Audio {
        track: AudioTrackConfig {
            codec: config.codec,
            sample_rate: RATE,
            channels: 1,
            timescale: RATE,
            codec_config: encoder.codec_config(),
            priming_samples: encoder.delay_samples(),
            frame_samples,
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: bitrate,
            max_bitrate: bitrate,
        },
        packets,
        codec_name,
        sync_within,
    }
}

/// The clicks as AAC from the platform's encoder: Media Foundation's, the
/// one a recording uses.
#[cfg(windows)]
fn platform_aac() -> Audio {
    use openrecord_audio_codecs::MfAacEncoder;

    let encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels: 1,
        bitrate_kbps: 96,
    })
    .expect("Media Foundation AAC encoder");
    encode(Box::new(encoder), 1024, "aac", AAC_FRAME_SECONDS)
}

/// Where no platform encoder is here, ffmpeg's.
#[cfg(not(windows))]
fn platform_aac() -> Audio {
    ffmpeg_aac()
}

/// The clicks as AAC from ffmpeg's encoder (its ADTS frames, 1024
/// samples of priming). Only called once ffmpeg is known to run.
fn ffmpeg_aac() -> Audio {
    let raw = output("clicks.f32");
    let bytes: Vec<u8> = click_samples()
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    std::fs::write(&raw, bytes).unwrap();
    let adts = run(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            "1",
            "-i",
            raw.to_str().unwrap(),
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
    let first = START.rescale(RATE).unwrap().ticks - priming;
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
        let pts = Timestamp::new(first + 1024 * i64::try_from(packets.len()).unwrap(), RATE);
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
        track: AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels: 1,
            timescale: RATE,
            codec_config: config,
            priming_samples: 1024,
            frame_samples: 1024,
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: 96_000,
            max_bitrate: 96_000,
        },
        packets,
        codec_name: "aac",
        sync_within: AAC_FRAME_SECONDS,
    }
}

fn lossless_config(codec: AudioCodec) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec,
        sample_rate: RATE,
        channels: 1,
        bitrate_kbps: 0,
    }
}

fn flac() -> Audio {
    let encoder = FlacEncoder::open(lossless_config(AudioCodec::Flac), FlacDepth::S16).unwrap();
    encode(
        Box::new(encoder),
        FLAC_BLOCK_SAMPLES,
        "flac",
        LOSSLESS_SECONDS,
    )
}

fn pcm() -> Audio {
    let encoder = PcmEncoder::open(lossless_config(AudioCodec::Pcm), PcmFormat::S16Le).unwrap();
    encode(
        Box::new(encoder),
        PCM_PACKET_SAMPLES,
        "pcm_s16le",
        LOSSLESS_SECONDS,
    )
}

// ---------------------------------------------------------------- files

fn output(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("playback-markers");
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
fn write(container: Container, name: &str, audio: &[Audio]) -> PathBuf {
    let path = output(&format!("{name}.{}", extension(container)));
    let _ = std::fs::remove_file(&path);
    let mut tracks = vec![video_track()];
    let mut packets: Vec<(usize, EncodedPacket)> =
        av1().0.iter().cloned().map(|packet| (0, packet)).collect();
    for (index, stream) in audio.iter().enumerate() {
        tracks.push(TrackConfig::Audio(stream.track.clone()));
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
    writer.finish().expect("finish");
    path
}

/// Remux `source` to classic MP4 with the remuxer a user's remux runs.
fn remux(source: &Path) -> PathBuf {
    let stem = source.file_stem().unwrap().to_str().unwrap();
    let _ = std::fs::remove_file(source.with_file_name(format!("{stem}.remuxed.mp4")));
    let remuxer = FileRemuxer;
    let plan = remuxer.plan(source, Container::Mp4).expect("remux plan");
    let (_canceller, token) = cancellation_pair();
    remuxer.remux(&plan, &token).expect("remux").output
}

/// A written file and what it should hold.
#[derive(Debug)]
struct Case {
    label: String,
    /// The container ffprobe reads: classic MP4 for a remux.
    container: Container,
    path: PathBuf,
    audio: Vec<Audio>,
}

impl Case {
    fn is_matroska(&self) -> bool {
        matches!(self.container, Container::Mkv | Container::WebM)
    }
}

/// Every file, written once for every test.
fn cases() -> &'static [Case] {
    static CASES: OnceLock<Vec<Case>> = OnceLock::new();
    CASES.get_or_init(|| {
        let aac = [
            ffmpeg_aac().named("Clicks, ffmpeg AAC", *b"fra", true),
            platform_aac().named("Clicks, platform AAC", *b"eng", false),
        ];
        let lossless = [
            flac().named("Clicks, FLAC", *b"deu", true),
            pcm().named("Clicks, PCM", *b"ita", false),
        ];
        let case = |container: Container, name: &str, audio: &[Audio]| Case {
            label: name.into(),
            container,
            path: write(container, name, audio),
            audio: audio.to_vec(),
        };
        let mut cases = vec![
            case(Container::FMp4, "fmp4-video", &[]),
            case(Container::FMp4, "fmp4-aac", &aac),
            case(Container::Mp4, "mp4-aac", &aac),
            case(Container::Mov, "mov-aac", &aac),
            case(Container::Mkv, "mkv-aac", &aac),
            case(Container::Mkv, "mkv-lossless", &lossless),
            case(Container::WebM, "webm-video", &[]),
        ];
        for source in ["fmp4-aac", "mkv-aac"] {
            let from = cases.iter().find(|case| case.label == source).unwrap();
            let remuxed = Case {
                label: format!("{source} remuxed"),
                container: Container::Mp4,
                path: remux(&from.path),
                audio: from.audio.clone(),
            };
            cases.push(remuxed);
        }
        cases
    })
}

/// Every picture ffmpeg decodes from `before` `-i path` `after`, as 8-bit
/// luma, in the order it shows them; read back as (index, flash).
fn pictures(path: &Path, before: &[&str], after: &[&str]) -> Vec<(usize, bool)> {
    let mut args = vec!["-v", "error"];
    args.extend_from_slice(before);
    args.extend_from_slice(&["-i", path.to_str().unwrap(), "-map", "0:v:0"]);
    args.extend_from_slice(after);
    args.extend_from_slice(&[
        // Every decoded picture once, with the file's times: the default
        // drops pictures before a fast seek's target in Matroska.
        "-fps_mode",
        "passthrough",
        "-enc_time_base",
        "demux",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "gray",
        "pipe:1",
    ]);
    let luma = run("ffmpeg", &args);
    let size = (WIDTH * HEIGHT) as usize;
    assert_eq!(luma.len() % size, 0, "whole pictures");
    luma.chunks(size).map(read_picture).collect()
}

/// Presentation times of the decoded frames of `stream`, in seconds.
fn frame_times(path: &Path, stream: &str) -> Vec<f64> {
    let report = probe(
        path,
        &["-select_streams", stream, "-show_entries", "frame=pts_time"],
    );
    report["frames"]
        .as_array()
        .expect("frames")
        .iter()
        .map(|frame| seconds(&frame["pts_time"]))
        .collect()
}

/// When each click of audio stream `stream` is heard, in seconds of the
/// file: where the decoded sound first reaches half the click's level
/// after at least 100 ms below it. Half the level, not a low threshold:
/// AAC spreads a little of a click's energy before it (pre-echo).
fn click_onsets(path: &Path, stream: usize) -> Vec<f64> {
    let first = frame_times(path, &format!("a:{stream}"))[0];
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
            "f32le",
            "-ac",
            "1",
            "pipe:1",
        ],
    );
    let threshold = CLICK_LEVEL / 2.0;
    let quiet = usize_of(i64::from(RATE)) / 10;
    let mut onsets = Vec::new();
    let mut last_loud: Option<usize> = None;
    for (index, sample) in pcm.as_chunks::<4>().0.iter().enumerate() {
        if f64::from(f32::from_le_bytes(*sample)).abs() >= threshold {
            if last_loud.is_none_or(|last| index - last > quiet) {
                onsets.push(first + f64_of(index) / f64::from(RATE));
            }
            last_loud = Some(index);
        }
    }
    onsets
}

// ---------------------------------------------------------------- checks

#[test]
fn every_picture_shows_its_own_marker_at_its_time_and_files_last_three_seconds() {
    if !tools_present("markers") {
        return;
    }
    let expected: Vec<(usize, bool)> = (0..FRAMES)
        .map(|index| (usize_of(index), FLASHES.contains(&index)))
        .collect();
    for case in cases() {
        let label = &case.label;
        assert_eq!(
            pictures(&case.path, &[], &[]),
            expected,
            "{label}: the pictures decoded from the start"
        );
        let times = frame_times(&case.path, "v:0");
        assert_eq!(times.len(), usize_of(FRAMES), "{label}");
        for (index, time) in times.iter().enumerate() {
            assert!(
                (time - f64_of(index) * FRAME_SECONDS).abs() < 1e-3,
                "{label}: picture {index} at {time} s"
            );
        }
        let report = probe(
            &case.path,
            &["-show_entries", "format=duration:stream=duration"],
        );
        let duration = seconds(&report["format"]["duration"]);
        println!("{label}: lasts {duration} s");
        assert!(
            (duration - 3.0).abs() < FRAME_SECONDS,
            "{label}: lasts {duration} s"
        );
        // Matroska has no duration per track, the MP4 family has.
        if !case.is_matroska() {
            let video = seconds(&report["streams"][0]["duration"]);
            assert!((video - 3.0).abs() < 1e-6, "{label}: video lasts {video} s");
        }
    }
}

#[test]
fn a_fast_seek_shows_the_keyframe_at_or_before_the_target() {
    if !tools_present("fast seek") {
        return;
    }
    // Keyframes are pictures 0, 30 and 60. ffmpeg rounds the target to
    // the nearest tick of the video track, so targets stay more than half
    // a frame from the next keyframe. The target is a time of the file
    // (`-seek_timestamp`), not one counted from where ffmpeg says the file
    // starts: ffmpeg 8.0 counts the AAC priming in Matroska, before the
    // first picture, and would seek 21 ms early.
    for case in cases() {
        for target in [0.0_f64, 0.5, 0.95, 1.0, 1.4, 2.0, 2.5, 2.95] {
            let at = format!("{target}");
            let shown = pictures(
                &case.path,
                &["-noaccurate_seek", "-seek_timestamp", "1", "-ss", &at],
                &[],
            );
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let keyframe = target.floor() as usize * usize_of(GOP);
            println!(
                "{}: a fast seek to {target} s shows picture {:?}",
                case.label,
                shown.first()
            );
            let indices: Vec<usize> = shown.iter().map(|(index, _)| *index).collect();
            assert_eq!(
                indices,
                (keyframe..usize_of(FRAMES)).collect::<Vec<_>>(),
                "{}: a fast seek to {target} s",
                case.label
            );
        }
    }
}

#[test]
fn an_accurate_seek_shows_the_picture_on_screen_at_the_target() {
    if !tools_present("accurate seek") {
        return;
    }
    for case in cases() {
        // Half way through a picture, so the picture on screen is clear.
        for on_screen in [15_usize, 29, 30, 44, 61, 88] {
            let target = (f64_of(on_screen) + 0.5) * FRAME_SECONDS;
            let at = format!("{target:.6}");
            let shown = pictures(&case.path, &["-ss", &at], &[]);
            let indices: Vec<usize> = shown.iter().map(|(index, _)| *index).collect();
            println!(
                "{}: an accurate seek to {at} s shows picture {:?}",
                case.label,
                indices.first()
            );
            // ffmpeg starts at the picture on screen, or at the next one
            // when it drops pictures that start before the target; either
            // way the pictures then follow in order to the end.
            let first = *indices.first().expect("a picture");
            assert!(
                first == on_screen || first == on_screen + 1,
                "{}: an accurate seek to {at} s shows picture {first}",
                case.label
            );
            assert_eq!(
                indices,
                (first..usize_of(FRAMES)).collect::<Vec<_>>(),
                "{}: after an accurate seek to {at} s",
                case.label
            );
        }
    }
}

#[test]
fn each_click_is_heard_within_one_audio_frame_of_its_flash() {
    if !tools_present("A/V sync") {
        return;
    }
    for case in cases().iter().filter(|case| !case.audio.is_empty()) {
        let label = &case.label;
        let times = frame_times(&case.path, "v:0");
        let flashes: Vec<f64> = pictures(&case.path, &[], &[])
            .iter()
            .zip(&times)
            .filter(|((_, flash), _)| *flash)
            .map(|(_, time)| *time)
            .collect();
        assert_eq!(flashes.len(), FLASHES.len(), "{label}: flashes {flashes:?}");
        for (stream, audio) in case.audio.iter().enumerate() {
            let name = &audio.track.name;
            let onsets = click_onsets(&case.path, stream);
            assert_eq!(
                onsets.len(),
                FLASHES.len(),
                "{label}, {name}: clicks at {onsets:?}"
            );
            for (flash, onset) in flashes.iter().zip(&onsets) {
                let offset = onset - flash;
                println!(
                    "{label}, {name}: flash at {flash:.6} s, click at {onset:.6} s, {:+.2} ms",
                    offset * 1000.0
                );
                assert!(
                    offset.abs() <= audio.sync_within,
                    "{label}, {name}: the click of the flash at {flash} s is heard at {onset} s"
                );
            }
        }
    }
}

#[test]
fn every_file_reads_back_its_creation_time_and_every_track_its_name_language_and_default() {
    if !tools_present("metadata") {
        return;
    }
    for case in cases() {
        let label = &case.label;
        let report = probe(
            &case.path,
            &[
                "-show_entries",
                "stream=codec_type,codec_name:stream_tags=language,title,handler_name,\
                 creation_time:stream_disposition=default:format_tags=creation_time",
            ],
        );
        // The time the muxer was given, from the movie header or the
        // segment's DateUTC; the MP4 family also gives it per track.
        assert_eq!(
            report["format"]["tags"]["creation_time"], CREATED,
            "{label}: {report}"
        );
        let streams = report["streams"].as_array().unwrap();
        if !case.is_matroska() {
            for stream in streams {
                assert_eq!(
                    stream["tags"]["creation_time"], CREATED,
                    "{label}: {stream}"
                );
            }
        }
        assert_eq!(streams.len(), 1 + case.audio.len(), "{label}: {report}");
        assert_eq!(streams[0]["codec_name"], "av1", "{label}");
        assert_eq!(streams[0]["disposition"]["default"], 1, "{label}");
        for (stream, audio) in streams[1..].iter().zip(&case.audio) {
            assert_eq!(stream["codec_type"], "audio", "{label}");
            assert_eq!(stream["codec_name"], audio.codec_name, "{label}");
            let language = std::str::from_utf8(&audio.track.language).unwrap();
            assert_eq!(stream["tags"]["language"], language, "{label}: {stream}");
            // MP4 and QuickTime carry the name as the handler name,
            // Matroska as the track's Name.
            let name = if case.is_matroska() {
                &stream["tags"]["title"]
            } else {
                &stream["tags"]["handler_name"]
            };
            assert_eq!(name, audio.track.name.as_str(), "{label}: {stream}");
            assert_eq!(
                stream["disposition"]["default"],
                u8::from(audio.track.default),
                "{label}: {stream}"
            );
        }
    }
}
