//! The encoder against the installed FFmpeg, whose decoder judges it.
//! Skipped, with a printed note, when there is none; with
//! `OPENRECORD_REQUIRE_FFMPEG=1` a missing one fails.

// Samples and seconds: small numbers.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use std::f64::consts::TAU;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use openrecord_media_core::{ChannelLayout, SampleFormat};

use super::*;

const FRAME: usize = AAC_FRAME_SAMPLES as usize;

fn config(sample_rate: u32, channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate,
        channels,
        bitrate_kbps,
    }
}

fn installed() -> bool {
    let found = available();
    if !found {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_FFMPEG=1 but no FFmpeg here encodes AAC"
        );
        println!("SKIPPED: no FFmpeg here encodes AAC");
    }
    found
}

/// `count` samples per channel: three tones that no shift of a few samples
/// leaves alike.
fn music(rate: u32, channels: u8, count: usize) -> Vec<f32> {
    (0..count)
        .flat_map(|n| {
            let at = n as f64 / f64::from(rate);
            let tone = |hertz: f64| (TAU * hertz * at).sin();
            let value = 0.2 * (tone(440.0) + tone(1_230.0) + tone(3_170.0));
            (0..channels).map(move |channel| (value / f64::from(channel + 1)) as f32)
        })
        .collect()
}

fn block(samples: &[f32], channels: u8, rate: u32, at: i64) -> AudioFrame {
    AudioFrame {
        sample_rate: rate,
        layout: ChannelLayout::from_channel_count(channels).unwrap(),
        format: SampleFormat::F32Interleaved,
        samples_per_channel: u32::try_from(samples.len() / usize::from(channels)).unwrap(),
        pts: Timestamp::new(at, rate),
        data: Arc::from(
            samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect::<Vec<u8>>(),
        ),
    }
}

/// `samples` in blocks of 480, from `start` on.
fn encode(config: AudioEncoderConfig, samples: &[f32], start: i64) -> Vec<EncodedPacket> {
    let mut encoder = FfmpegAacEncoder::open(config).unwrap();
    let channels = usize::from(config.channels);
    let mut packets = Vec::new();
    let mut at = start;
    for part in samples.chunks(480 * channels) {
        let frame = block(part, config.channels, config.sample_rate, at);
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
        at += i64::try_from(part.len() / channels).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    encoder.flush(&mut packets).unwrap();
    packets
}

/// What the packets decode to, with the decoder of the app.
fn decode(packets: &[EncodedPacket], rate: u32, channels: u8) -> Vec<f32> {
    let record = asc::aac_lc(rate, channels).unwrap();
    let mut decoder = crate::AacDecoder::new(rate, channels, &record).unwrap();
    let mut out = Vec::new();
    for packet in packets {
        decoder.decode(&packet.data, &mut out).unwrap();
    }
    out
}

/// How far `heard` is under `given`, in dB.
fn ratio(given: &[f32], heard: &[f32]) -> f64 {
    let power = |values: &mut dyn Iterator<Item = f64>| values.map(|x| x * x).sum::<f64>();
    let signal = power(&mut given.iter().map(|x| f64::from(*x)));
    let noise = power(
        &mut given
            .iter()
            .zip(heard)
            .map(|(given, heard)| f64::from(given - heard)),
    );
    10.0 * (signal / noise).log10()
}

#[test]
fn the_sound_comes_back_a_frame_late_with_its_times() {
    if !installed() {
        return;
    }
    for (rate, channels, kbps) in [(48_000, 2, 160), (44_100, 2, 192), (48_000, 1, 96)] {
        let given = music(rate, channels, 20_000);
        let packets = encode(config(rate, channels, kbps), &given, 5_000);
        // 20 000 samples and a frame of delay, whatever is in the last one.
        assert!((21..=22).contains(&packets.len()), "{}", packets.len());
        for (packet, at) in packets.iter().zip((3_976..).step_by(FRAME)) {
            assert_eq!((packet.pts.ticks, packet.dts.ticks), (at, at));
            assert!(!packet.data.is_empty() && packet.is_keyframe);
            assert_eq!(packet.framing, PacketFraming::Raw);
        }
        let decoded = decode(&packets, rate, channels);
        let wide = usize::from(channels);
        let at = |delay: usize| ratio(&given, &decoded[wide * delay..]);
        let best = at(FRAME);
        println!("{rate} Hz, {channels} channels: {best:.1} dB");
        assert!(best > 15.0, "{best}");
        assert!(at(FRAME - 1) < best && at(FRAME + 1) < best);
    }
}

#[test]
fn packets_come_while_the_sound_is_fed() {
    if !installed() {
        return;
    }
    let mut encoder = FfmpegAacEncoder::open(config(48_000, 2, 160)).unwrap();
    let given = music(48_000, 2, 48_000);
    let mut packets = Vec::new();
    for (index, part) in given.chunks(960).enumerate() {
        let at = i64::try_from(index * 480).unwrap();
        encoder.feed(&block(part, 2, 48_000, at)).unwrap();
    }
    let deadline = Instant::now() + PATIENCE;
    // A second of sound: all but what the encoder looks ahead at.
    while packets.len() < 40 {
        assert!(Instant::now() < deadline, "{} packets", packets.len());
        encoder.drain(&mut packets).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_what_it_is_asked_for_is_accepted() {
    for good in [
        config(48_000, 1, 96),
        config(44_100, 2, 128),
        config(48_000, 2, 320),
    ] {
        assert!(validate_ffmpeg_aac(&good).is_ok(), "{good:?}");
    }
    for bad in [
        config(32_000, 2, 128),
        config(48_000, 6, 384),
        config(48_000, 2, 64),
        config(48_000, 1, 320),
        AudioEncoderConfig {
            codec: AudioCodec::Opus,
            ..config(48_000, 2, 128)
        },
    ] {
        assert!(FfmpegAacEncoder::open(bad).is_err(), "{bad:?}");
    }
    if !installed() {
        return;
    }
    let mut encoder = FfmpegAacEncoder::open(config(48_000, 2, 128)).unwrap();
    assert_eq!(encoder.codec_config().unwrap().as_ref(), [0x11, 0x90]);
    let mut out = Vec::new();
    encoder.flush(&mut out).unwrap();
    assert!(out.is_empty(), "nothing was fed");
}

/// A program of the test in a folder of its own, removed at the end.
struct Script(PathBuf);

impl Script {
    fn new(body: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!(
            "openrecord-ffmpeg-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("ffmpeg");
        std::fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A test on another thread that started a program while this one
        // was being written holds it open until that program runs, and
        // Linux refuses to start a file open for writing. Once it has
        // started, nothing can hold it any more.
        let deadline = Instant::now() + PATIENCE;
        loop {
            let started = Command::new(&program)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .status();
            match started {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    assert!(Instant::now() < deadline, "the program stays busy");
                    std::thread::sleep(Duration::from_millis(1));
                }
                other => {
                    other.unwrap();
                    break;
                }
            }
        }
        Self(folder)
    }

    fn program(&self) -> PathBuf {
        self.0.join("ffmpeg")
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_program_that_does_not_encode_is_not_trusted() {
    for body in [
        "cat > /dev/null; exit 1",
        "cat > /dev/null",
        "cat > /dev/null; echo not a sound at all",
        "exit 0",
    ] {
        let script = Script::new(body);
        assert!(!encodes(&script.program()), "{body}");
    }
    assert!(!encodes(Path::new("/nowhere/ffmpeg")));
}

#[test]
fn a_program_that_ends_during_the_sound_is_an_error() {
    let script = Script::new("exit 0");
    let mut session = Session::start(&script.program(), &config(48_000, 2, 160)).unwrap();
    let deadline = Instant::now() + PATIENCE;
    let mut frames = Vec::new();
    while session.write(&[0.0; 960]).is_ok() && session.take(&mut frames).is_ok() {
        assert!(Instant::now() < deadline, "its end goes unseen");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_program_is_looked_for_in_whole_folders_of_the_path_only() {
    let script = Script::new("exit 0");
    let found = |parts: &[&Path]| in_path(&std::env::join_paths(parts).unwrap());
    assert_eq!(
        found(&[Path::new("/nowhere"), &script.0]),
        Some(script.program())
    );
    // The current folder, however it is written, is never searched.
    assert_eq!(
        found(&[Path::new(""), Path::new("."), Path::new("bin")]),
        None
    );
    // Nor is a file that cannot be run taken.
    std::fs::set_permissions(script.program(), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(found(&[&script.0]), None);
}
