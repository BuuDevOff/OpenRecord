//! Several audio tracks of different channel layouts in one file (TASK.md
//! 6.1f, 6.1k; ADR-0022, ADR-0081, ADR-0138): the real muxers write rav1e
//! AV1 next to mono, stereo and 5.1 audio in every container that takes
//! the codecs, then the files are read back.
//!
//! - **Fragmented MP4, classic MP4, QuickTime and Matroska**: AAC mono,
//!   stereo and 5.1 from the platform's encoder (Media Foundation on
//!   Windows, the encoder a recording uses; ffmpeg's elsewhere).
//! - **Matroska** also takes FLAC 5.1, PCM stereo and Opus stereo next to
//!   them: six audio tracks in four codecs.
//! - **WebM**: Opus mono and stereo. No Opus encoder ships here, so the
//!   Opus tracks are synthetic silence (the 20 ms CELT silence frame);
//!   multichannel Opus needs a channel mapping family 1 header and real
//!   multistream packets, which are not faked.
//!
//! Every channel of every encoded track carries a tone of its own. Read
//! back with ffprobe and ffmpeg: the stream count, each track's codec,
//! channel count, layout, rate, name, language and default flag, a decode
//! of every audio stream without an error, and, per decoded channel, its
//! own tone at least 30 dB above every other tone of its track, so a
//! track whose channels were reordered, dropped or swapped with another
//! track's would fail. Without the tools, Matroska and WebM files are still
//! read back with the crate's own reader (codec, channels, name).
//!
//! The fragmented MP4 is also remuxed into a classic MP4 by the crate's
//! remuxer and read back the same way, and every container is written a
//! second time with the default on the second track (TASK.md 6.1t,
//! `docs/architecture/multitrack-compatibility.md`).
//!
//! Without ffprobe or ffmpeg on `PATH` the decoder checks print `SKIPPED`
//! and pass, unless `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI runner).
//! With `OPENRECORD_KEEP_MEDIA=1` the files stay in
//! `CARGO_TARGET_TMPDIR/multitrack-layouts` for the owner's checks in
//! editors and players.

mod support;

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder, FLAC_BLOCK_SAMPLES};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat, PCM_PACKET_SAMPLES};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::{plan_defragment, scan_matroska, write_defragmented, Muxer};
use serde_json::Value;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
/// Two seconds of video.
const FRAMES: i64 = 60;
const GOP: i64 = 30;
const RATE: u32 = 48_000;
/// Two seconds of audio.
const AUDIO_SAMPLES: usize = 2 * RATE as usize;
/// Where the first picture sits on the capture clock.
const START: Timestamp = Timestamp::new(7 * 30, 30);
const LEVEL: f64 = 0.25;
/// A channel's own tone must be this far above every other tone of its
/// track (ADR-0022's isolation checks measure about 60 dB).
const ISOLATION_DB: f64 = 30.0;

// ---------------------------------------------------------------- tools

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

/// Run `tool` and return its standard output; fails the test with its
/// standard error, without the file's path, when it fails or reports
/// anything.
fn run(tool: &str, args: &[&str]) -> Vec<u8> {
    let output = Command::new(tool)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{tool} does not run: {error}"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{tool} failed: {stderr}");
    assert!(stderr.trim().is_empty(), "{tool} reported: {stderr}");
    output.stdout
}

// ---------------------------------------------------------------- video

/// A moving gradient, in I420: every picture differs from the others.
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let step = usize::try_from(index).unwrap();
    let mut data = vec![128_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            data[y * w + x] = u8::try_from((x / 2 + y + 3 * step) % 200 + 16).unwrap();
        }
    }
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
            rate_control: RateControlMode::ConstantQuality { quality: 40 },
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

// ---------------------------------------------------------------- audio

/// An encoded audio track: what its container entry needs, its packets
/// and the tone of each of its channels (`None`: silence).
#[derive(Debug, Clone)]
struct Audio {
    track: AudioTrackConfig,
    packets: Vec<EncodedPacket>,
    tones: Vec<f64>,
}

impl Audio {
    fn named(&self, name: &str, language: [u8; 3], default: bool) -> Self {
        let mut named = self.clone();
        named.track.name = name.into();
        named.track.language = language;
        named.track.default = default;
        named
    }

    fn channels(&self) -> u8 {
        self.track.channels
    }
}

/// Interleaved tones, one per channel, at [`LEVEL`].
fn tone_samples(tones: &[f64]) -> Vec<f32> {
    let mut out = Vec::with_capacity(AUDIO_SAMPLES * tones.len());
    for index in 0..AUDIO_SAMPLES {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f64 / f64::from(RATE);
        for tone in tones {
            #[allow(clippy::cast_possible_truncation)]
            out.push((LEVEL * (TAU * tone * t).sin()) as f32);
        }
    }
    out
}

/// Feed `tones` to `encoder` in 10 ms frames from the first picture, as a
/// recording's tap does, then flush; the track as a recording declares it.
fn encode(mut encoder: Box<dyn AudioEncoder>, frame_samples: u32, tones: &[f64]) -> Audio {
    let config = *encoder.config();
    let channels = usize::from(config.channels);
    let layout = ChannelLayout::from_channel_count(config.channels).unwrap();
    let first = START.rescale(RATE).unwrap().ticks;
    let mut packets = Vec::new();
    for (block, chunk) in tone_samples(tones).chunks(480 * channels).enumerate() {
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout,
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
            channels: config.channels,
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
        tones: tones.to_vec(),
    }
}

/// The AAC bitrate a recording gives `channels` channels (ADR-0081).
fn aac_kbps(channels: u8) -> u32 {
    match channels {
        1 => 96,
        2 => 160,
        _ => 768,
    }
}

/// AAC from Media Foundation, the encoder a recording uses. Always
/// `Some`: the signature is the one of the other platforms'.
#[cfg(windows)]
#[allow(clippy::unnecessary_wraps)]
fn aac(tones: &[f64]) -> Option<Audio> {
    use openrecord_audio_codecs::MfAacEncoder;

    let channels = u8::try_from(tones.len()).unwrap();
    let encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels,
        bitrate_kbps: aac_kbps(channels),
    })
    .expect("Media Foundation AAC encoder");
    Some(encode(Box::new(encoder), 1024, tones))
}

/// AAC from ffmpeg's encoder where no platform encoder is here; `None`
/// without ffmpeg.
#[cfg(not(windows))]
fn aac(tones: &[f64]) -> Option<Audio> {
    if !Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        return None;
    }
    let channels = u8::try_from(tones.len()).unwrap();
    let expressions: Vec<String> = tones
        .iter()
        .map(|tone| format!("{LEVEL}*sin(2*PI*{tone}*t)"))
        .collect();
    let layout = match channels {
        1 => "mono",
        2 => "stereo",
        _ => "5.1",
    };
    let source = format!("aevalsrc={}:s={RATE}:d=2:c={layout}", expressions.join("|"));
    let bitrate = format!("{}k", aac_kbps(channels));
    let adts = run(
        "ffmpeg",
        &[
            "-v", "error", "-f", "lavfi", "-i", &source, "-c:a", "aac", "-b:a", &bitrate, "-f",
            "adts", "pipe:1",
        ],
    );
    // ffmpeg's AAC primes 1024 samples.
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
        let channel_config = ((header[2] & 1) << 2) | (header[3] >> 6);
        let length = (usize::from(header[3] & 0x03) << 11)
            | (usize::from(header[4]) << 3)
            | usize::from(header[5] >> 5);
        config.get_or_insert_with(|| {
            let asc = (u16::from(profile) << 11)
                | (u16::from(rate_index) << 7)
                | (u16::from(channel_config) << 3);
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
    let bitrate = aac_kbps(channels) * 1000;
    Some(Audio {
        track: AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels,
            timescale: RATE,
            codec_config: config,
            priming_samples: 1024,
            frame_samples: 1024,
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: bitrate,
            max_bitrate: bitrate,
        },
        packets,
        tones: tones.to_vec(),
    })
}

fn lossless_config(codec: AudioCodec, channels: u8) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec,
        sample_rate: RATE,
        channels,
        bitrate_kbps: 0,
    }
}

fn flac(tones: &[f64]) -> Audio {
    let channels = u8::try_from(tones.len()).unwrap();
    let encoder =
        FlacEncoder::open(lossless_config(AudioCodec::Flac, channels), FlacDepth::S16).unwrap();
    encode(Box::new(encoder), FLAC_BLOCK_SAMPLES, tones)
}

fn pcm(tones: &[f64]) -> Audio {
    let channels = u8::try_from(tones.len()).unwrap();
    let encoder =
        PcmEncoder::open(lossless_config(AudioCodec::Pcm, channels), PcmFormat::S16Le).unwrap();
    encode(Box::new(encoder), PCM_PACKET_SAMPLES, tones)
}

/// Two seconds of Opus silence with `channels` channels (1 or 2) and 312
/// samples of pre-skip: the 20 ms CELT silence frame, mono or stereo
/// (TOC `0xF8` or `0xFC`), which decoders take as is.
fn opus(channels: u8) -> Audio {
    assert!(matches!(channels, 1 | 2), "mapping family 0 only");
    let pre_skip: u16 = 312;
    let mut head = b"OpusHead".to_vec();
    head.push(1); // version
    head.push(channels);
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&RATE.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]); // gain, mapping family 0
    let toc = if channels == 1 { 0xF8 } else { 0xFC };
    let first = START.rescale(RATE).unwrap().ticks - i64::from(pre_skip);
    let count = (i64::try_from(AUDIO_SAMPLES).unwrap() + i64::from(pre_skip) + 959) / 960;
    let packets = (0..count)
        .map(|k| {
            let at = Timestamp::new(first + 960 * k, RATE);
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(vec![toc, 0xFF, 0xFE]),
                pts: at,
                dts: at,
                is_keyframe: true,
            }
        })
        .collect();
    Audio {
        track: AudioTrackConfig {
            codec: AudioCodec::Opus,
            sample_rate: RATE,
            channels,
            timescale: RATE,
            codec_config: Some(Bytes::from(head)),
            priming_samples: u32::from(pre_skip),
            frame_samples: 960,
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: 64_000,
            max_bitrate: 64_000,
        },
        packets,
        tones: Vec::new(),
    }
}

// ---------------------------------------------------------------- files

/// Whether the written files stay in `CARGO_TARGET_TMPDIR/
/// multitrack-layouts` for the owner's checks in editors
/// (`docs/architecture/multitrack-compatibility.md`):
/// `OPENRECORD_KEEP_MEDIA=1`.
fn keep_files() -> bool {
    std::env::var("OPENRECORD_KEEP_MEDIA").is_ok_and(|value| value == "1")
}

/// Remove a written file unless the files are kept.
fn discard(path: &Path) {
    if keep_files() {
        println!(
            "kept {} in CARGO_TARGET_TMPDIR/multitrack-layouts",
            path.file_name().unwrap().to_string_lossy()
        );
    } else {
        let _ = std::fs::remove_file(path);
    }
}

/// The fragmented MP4 at `source` remuxed into a classic MP4 by the
/// crate's remuxer, as Open Record's remux and automatic remux write it
/// (ADR-0122): its path.
fn remux(source: &Path, name: &str) -> PathBuf {
    let path = output(&format!("{name}.mp4"));
    let mut input = std::fs::File::open(source).unwrap();
    let plan = plan_defragment(&mut input).expect("plan the remux");
    let mut file = std::fs::File::create(&path).unwrap();
    write_defragmented(&plan, &mut input, &mut file, &|| false).expect("remux");
    path
}

fn output(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("multitrack-layouts");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Write the video and `audio` as `container`, every packet in decoding
/// order as a mux thread receives them; the file's path and bytes.
fn write(container: Container, name: &str, audio: &[Audio]) -> (PathBuf, Vec<u8>) {
    let path = output(&format!("{name}.{}", container.extension()));
    let _ = std::fs::remove_file(&path);
    let mut tracks = vec![video_track()];
    let mut packets: Vec<(usize, &EncodedPacket)> =
        av1().0.iter().map(|packet| (0, packet)).collect();
    for (index, stream) in audio.iter().enumerate() {
        tracks.push(TrackConfig::Audio(stream.track.clone()));
        packets.extend(stream.packets.iter().map(|packet| (index + 1, packet)));
    }
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = Muxer::default()
        .open(container, tracks, Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in packets {
        writer.write_packet(track, packet).expect("write packet");
    }
    let summary = writer.finish().expect("finish");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(summary.bytes_written, bytes.len() as u64, "{container:?}");
    (path, bytes)
}

/// The tones of the tracks: a mono voice, a stereo pair and a 5.1 bed,
/// every channel its own frequency. The LFE's is low, as an LFE channel
/// is band-limited.
const MONO: [f64; 1] = [440.0];
const STEREO: [f64; 2] = [520.0, 660.0];
const SURROUND: [f64; 6] = [780.0, 940.0, 1180.0, 70.0, 1420.0, 1660.0];

/// The three AAC tracks of every container that takes AAC, as a
/// recording names them: the first is the default.
fn aac_tracks() -> Option<Vec<Audio>> {
    Some(vec![
        aac(&MONO)?.named("Voice", *b"eng", true),
        aac(&STEREO)?.named("Game", *b"und", false),
        aac(&SURROUND)?.named("Bed", *b"fra", false),
    ])
}

// ---------------------------------------------------------------- checks

/// Amplitude of `frequency` in `samples` (Goertzel over whole cycles).
fn amplitude(samples: &[f32], frequency: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let n = samples.len() as f64;
    let coefficient = 2.0 * (TAU * frequency / f64::from(RATE)).cos();
    let (mut s1, mut s2) = (0.0, 0.0);
    for sample in samples {
        let s0 = f64::from(*sample) + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coefficient * s1 * s2;
    2.0 * power.max(0.0).sqrt() / n
}

/// Run `ffmpeg` on `path`, a file of the video and `audio`, stopping at
/// any error, with `output` after the input; its standard output.
fn ffmpeg_on(path: &Path, audio: &[Audio], output: &[&str]) -> Vec<u8> {
    let holds_opus = audio.iter().any(|a| a.track.codec == AudioCodec::Opus);
    let mut args = vec!["-hide_banner", "-nostdin", "-v", "error", "-xerror"];
    args.extend_from_slice(support::read_options(holds_opus));
    args.extend_from_slice(&["-i", path.to_str().expect("UTF-8 test path")]);
    args.extend_from_slice(output);
    run("ffmpeg", &args)
}

/// Audio stream `stream` of `path`, a file of the video and `audio`,
/// decoded by ffmpeg in its own channel order, one vector per channel.
fn decode(path: &Path, stream: usize, audio: &[Audio]) -> Vec<Vec<f32>> {
    let channels = usize::from(audio[stream].channels());
    let map = format!("0:a:{stream}");
    let raw = ffmpeg_on(
        path,
        audio,
        &["-map", &map, "-f", "f32le", "-c:a", "pcm_f32le", "pipe:1"],
    );
    let samples: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    assert_eq!(samples.len() % channels, 0, "whole frames");
    (0..channels)
        .map(|c| samples.iter().skip(c).step_by(channels).copied().collect())
        .collect()
}

/// Each decoded channel of stream `stream` of `path`, a file of the video
/// and `all`, holds its own tone, [`ISOLATION_DB`] above every other tone
/// of the track.
fn check_tones(label: &str, path: &Path, stream: usize, all: &[Audio]) {
    let audio = &all[stream];
    let channels = decode(path, stream, all);
    for (c, decoded) in channels.iter().enumerate() {
        // Half a second in, one second long: past any fade-in and
        // priming, before the end's padding.
        let window = &decoded[RATE as usize / 2..RATE as usize * 3 / 2];
        let own = amplitude(window, audio.tones[c]);
        assert!(
            own > LEVEL * 0.5,
            "{label}: channel {c} lost its {} Hz tone ({own:.4})",
            audio.tones[c]
        );
        for (other, tone) in audio.tones.iter().enumerate().filter(|(o, _)| *o != c) {
            let leak = amplitude(window, *tone);
            let isolation = 20.0 * (own / leak.max(1e-9)).log10();
            assert!(
                isolation >= ISOLATION_DB,
                "{label}: channel {c} hears channel {other}'s {tone} Hz at {isolation:.1} dB"
            );
        }
    }
    println!(
        "{label}: stream {stream}, {} channels, every tone in its own channel",
        audio.channels()
    );
}

/// What ffprobe reports of `path`'s streams.
fn streams(path: &Path) -> Vec<Value> {
    let report: Value = serde_json::from_slice(&run(
        "ffprobe",
        &[
            "-v",
            "error",
            "-of",
            "json",
            "-show_entries",
            "stream=codec_type,codec_name,sample_rate,channels,channel_layout:\
             stream_tags=language,title,handler_name,name:stream_disposition=default",
            path.to_str().expect("UTF-8 test path"),
        ],
    ))
    .expect("ffprobe JSON");
    report["streams"].as_array().expect("streams").clone()
}

fn codec_name(codec: AudioCodec) -> &'static str {
    match codec {
        AudioCodec::Aac => "aac",
        AudioCodec::Opus => "opus",
        AudioCodec::Flac => "flac",
        AudioCodec::Pcm => "pcm_s16le",
    }
}

/// The payloads of the boxes of type `kind` directly in `boxes`.
fn boxes(mut boxes: &[u8], kind: [u8; 4]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    while !boxes.is_empty() {
        let size = u32::from_be_bytes(boxes[..4].try_into().unwrap());
        // 1: the size follows the type, in 64 bits.
        let (header, size) = match size {
            1 => {
                let large = u64::from_be_bytes(boxes[8..16].try_into().unwrap());
                (16, usize::try_from(large).unwrap())
            }
            size => (8, usize::try_from(size).unwrap()),
        };
        if boxes[4..8] == kind {
            found.push(&boxes[header..size]);
        }
        boxes = &boxes[size..];
    }
    found
}

/// The user data `name` (`moov`/`trak`/`udta`/`name`) of every track of an
/// MP4 or QuickTime file, in file order.
fn user_data_names(file: &[u8]) -> Vec<Option<String>> {
    boxes(boxes(file, *b"moov")[0], *b"trak")
        .into_iter()
        .map(|trak| {
            let udta = *boxes(trak, *b"udta").first()?;
            let name = *boxes(udta, *b"name").first()?;
            Some(String::from_utf8(name.to_vec()).expect("UTF-8 name"))
        })
        .collect()
}

/// ffprobe and ffmpeg read `audio` back from `path`, in order after the
/// video.
fn check_file(label: &str, container: Container, path: &Path, audio: &[Audio]) {
    let streams = streams(path);
    assert_eq!(streams.len(), 1 + audio.len(), "{label}: {streams:?}");
    assert_eq!(streams[0]["codec_name"], "av1", "{label}");
    let matroska = matches!(container, Container::Mkv | Container::WebM);
    let names = if matroska {
        Vec::new()
    } else {
        user_data_names(&std::fs::read(path).unwrap())
    };
    for (index, (stream, expected)) in streams[1..].iter().zip(audio).enumerate() {
        let track = &expected.track;
        let layout = stream["channel_layout"].as_str().unwrap_or("");
        println!(
            "{label}: audio {index}: {} {} channels, layout {layout:?}",
            stream["codec_name"], stream["channels"]
        );
        assert_eq!(stream["codec_type"], "audio", "{label}");
        assert_eq!(stream["codec_name"], codec_name(track.codec), "{label}");
        assert_eq!(stream["channels"], track.channels, "{label}: {stream}");
        assert_eq!(stream["sample_rate"], RATE.to_string(), "{label}");
        // Matroska's PCM entry has no channel mask, and ffmpeg names no
        // layout for it (the channels still decode in order, checked
        // below); every other track has its standard layout. ffmpeg's
        // FLAC decoder calls 5.1 "5.1(side)".
        match track.channels {
            _ if matroska && track.codec == AudioCodec::Pcm => {
                assert!(["", "stereo"].contains(&layout), "{label}: {layout}");
            }
            1 => assert_eq!(layout, "mono", "{label}"),
            2 => assert_eq!(layout, "stereo", "{label}"),
            6 => assert!(layout.starts_with("5.1"), "{label}: {layout}"),
            _ => {}
        }
        // Matroska names a track with its Name element (ffmpeg's title);
        // MP4 and QuickTime with the handler name and again with the
        // track's user data `name`, as FFmpeg writes a stream's title, so
        // an editor that reads either finds it. The user data is read from
        // the file itself: ffprobe 8.0 does not show it.
        if matroska {
            assert_eq!(stream["tags"]["title"], track.name.as_str(), "{label}");
        } else {
            assert_eq!(
                stream["tags"]["handler_name"],
                track.name.as_str(),
                "{label}"
            );
            assert_eq!(names[1 + index].as_deref(), Some(&*track.name), "{label}");
            let shown = &stream["tags"]["name"];
            assert!(
                shown.is_null() || shown == track.name.as_str(),
                "{label}: {stream}"
            );
        }
        let language = std::str::from_utf8(&track.language).unwrap();
        if language != "und" {
            assert_eq!(stream["tags"]["language"], language, "{label}");
        }
        assert_eq!(
            stream["disposition"]["default"],
            u8::from(track.default),
            "{label}: {}",
            track.name
        );
    }
    // Every audio stream decodes to its end without an error.
    ffmpeg_on(path, audio, &["-map", "0:a", "-f", "null", "-"]);
    for (index, expected) in audio.iter().enumerate() {
        if !expected.tones.is_empty() {
            check_tones(label, path, index, audio);
        }
    }
}

/// The crate's own reader finds every audio track of a Matroska or WebM
/// file with its codec, channel count and name, and its packets byte for
/// byte.
fn check_matroska_tracks(label: &str, bytes: &[u8], audio: &[Audio]) {
    let scan = scan_matroska(bytes).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    assert_eq!(scan.tracks.len(), 1 + audio.len(), "{label}");
    for (track, expected) in scan.tracks[1..].iter().zip(audio) {
        let codec = match expected.track.codec {
            AudioCodec::Aac => "A_AAC",
            AudioCodec::Opus => "A_OPUS",
            AudioCodec::Flac => "A_FLAC",
            AudioCodec::Pcm => "A_PCM/INT/LIT",
        };
        assert_eq!(track.codec_id, codec, "{label}");
        assert_eq!(
            track.channels,
            Some(u64::from(expected.track.channels)),
            "{label}"
        );
        assert_eq!(
            track.name.as_deref(),
            Some(expected.track.name.as_str()),
            "{label}"
        );
        assert_eq!(track.default, expected.track.default, "{label}");
        let blocks: Vec<&[u8]> = scan
            .blocks
            .iter()
            .filter(|block| block.track == track.number)
            .map(|block| &bytes[block.payload.clone()])
            .collect();
        assert!(
            blocks
                .iter()
                .eq(expected.packets.iter().map(|packet| &packet.data)),
            "{label}: {:?} packets changed on the way",
            track.name
        );
    }
}

#[test]
fn mono_stereo_and_surround_aac_tracks_read_back_in_every_container_that_takes_aac() {
    let Some(tracks) = aac_tracks() else {
        assert!(!required(), "ffmpeg is required but does not run");
        println!("SKIPPED aac: no AAC encoder here (no Media Foundation, no ffmpeg)");
        return;
    };
    let tools = tools_present("aac");
    for container in [
        Container::FMp4,
        Container::Mp4,
        Container::Mov,
        Container::Mkv,
    ] {
        let label = format!("{container:?} + AAC 1, 2 and 6 channels");
        let (path, bytes) = write(container, &format!("aac-{container:?}"), &tracks);
        if container == Container::Mkv {
            check_matroska_tracks(&label, &bytes, &tracks);
        }
        if tools {
            check_file(&label, container, &path, &tracks);
        }
        if container == Container::FMp4 {
            // What the remux makes of the recording keeps every track's
            // name, language and default flag.
            let remuxed = remux(&path, "aac-FMp4-remuxed");
            if tools {
                check_file(
                    "FMp4 remuxed to Mp4 + AAC 1, 2 and 6 channels",
                    Container::Mp4,
                    &remuxed,
                    &tracks,
                );
            }
            discard(&remuxed);
        }
        discard(&path);
    }
}

#[test]
fn the_default_track_need_not_be_the_first() {
    let Some(mut tracks) = aac_tracks() else {
        assert!(!required(), "ffmpeg is required but does not run");
        println!("SKIPPED default: no AAC encoder here (no Media Foundation, no ffmpeg)");
        return;
    };
    // The stereo track is the one players and editors start with; only
    // it is enabled in MP4 and QuickTime, only it flagged in Matroska.
    for (index, audio) in tracks.iter_mut().enumerate() {
        audio.track.default = index == 1;
    }
    let tools = tools_present("default");
    for container in [
        Container::FMp4,
        Container::Mp4,
        Container::Mov,
        Container::Mkv,
    ] {
        let label = format!("{container:?}, the second audio track the default");
        let (path, bytes) = write(container, &format!("default-{container:?}"), &tracks);
        if container == Container::Mkv {
            check_matroska_tracks(&label, &bytes, &tracks);
        }
        if tools {
            check_file(&label, container, &path, &tracks);
        }
        discard(&path);
    }
}

#[test]
fn matroska_holds_six_tracks_in_four_codecs_and_three_layouts() {
    let Some(mut tracks) = aac_tracks() else {
        assert!(!required(), "ffmpeg is required but does not run");
        println!("SKIPPED matroska: no AAC encoder here (no Media Foundation, no ffmpeg)");
        return;
    };
    tracks.push(flac(&SURROUND).named("Bed lossless", *b"fra", false));
    tracks.push(pcm(&STEREO).named("Game PCM", *b"und", false));
    tracks.push(opus(2).named("Silence", *b"deu", false));
    let label = "Mkv + AAC, FLAC, PCM and Opus";
    let (path, bytes) = write(Container::Mkv, "mixed-Mkv", &tracks);
    check_matroska_tracks(label, &bytes, &tracks);
    if tools_present("matroska") {
        check_file(label, Container::Mkv, &path, &tracks);
    }
    discard(&path);
}

#[test]
fn webm_holds_opus_tracks_of_one_and_two_channels() {
    let tracks = vec![
        opus(1).named("Voice", *b"eng", true),
        opus(2).named("Game", *b"und", false),
    ];
    let label = "WebM + Opus 1 and 2 channels";
    let (path, bytes) = write(Container::WebM, "opus-WebM", &tracks);
    let scan = scan_matroska(&bytes).unwrap();
    assert_eq!(scan.doc_type, "webm");
    check_matroska_tracks(label, &bytes, &tracks);
    if tools_present("webm") {
        check_file(label, Container::WebM, &path, &tracks);
    }
    discard(&path);

    // AAC, FLAC or PCM next to Opus is refused before a byte is written.
    for codec in [AudioCodec::Aac, AudioCodec::Flac, AudioCodec::Pcm] {
        let mut other = tracks[1].track.clone();
        other.codec = codec;
        let refused = Muxer::default()
            .open(
                Container::WebM,
                vec![
                    video_track(),
                    TrackConfig::Audio(tracks[0].track.clone()),
                    TrackConfig::Audio(other),
                ],
                Box::new(Vec::<u8>::new()),
            )
            .unwrap_err()
            .to_string();
        assert!(refused.contains("WebM"), "{codec:?}: {refused}");
    }
}
