//! AudioToolbox AAC read by another decoder (macOS, ADR-0386): ffmpeg
//! finds each 5.1 channel in its place, the sound where the encoder's
//! delay says, and AudioToolbox decodes the same samples as ffmpeg.
//!
//! Without ffmpeg on `PATH`, a test prints `SKIPPED`, unless
//! `OPENRECORD_REQUIRE_FFMPEG=1`.

#![cfg(target_os = "macos")]

use std::f32::consts::TAU;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError,
};
use openrecord_audio_codecs::{AtAacDecoder, AtAacEncoder};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

const TONES: [f32; 6] = [300.0, 500.0, 700.0, 90.0, 1100.0, 1300.0];

fn ffmpeg_present() -> bool {
    let runs = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !runs {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_FFMPEG=1 but ffmpeg is not on PATH"
        );
        println!("SKIPPED: ffmpeg is not on PATH");
    }
    runs
}

fn config(sample_rate: u32, channels: u8, bitrate_kbps: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate,
        channels,
        bitrate_kbps,
    }
}

/// Encode `samples` in blocks of 441 frames.
fn encode(encoder: &mut AtAacEncoder, samples: &[f32]) -> Vec<EncodedPacket> {
    let AudioEncoderConfig {
        channels,
        sample_rate,
        ..
    } = *encoder.config();
    let mut packets = Vec::new();
    for (index, chunk) in samples.chunks(441 * usize::from(channels)).enumerate() {
        let data: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
        encoder
            .feed(&AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::from_channel_count(channels).unwrap(),
                sample_rate,
                samples_per_channel: u32::try_from(chunk.len() / usize::from(channels)).unwrap(),
                data: Arc::from(data),
                pts: Timestamp::new(i64::try_from(index * 441).unwrap(), sample_rate),
            })
            .unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    packets
}

/// The packets behind ADTS headers.
fn adts(packets: &[EncodedPacket], rate_index: u8, channels: u8) -> Vec<u8> {
    let mut out = Vec::new();
    for packet in packets {
        let len = u16::try_from(packet.data.len() + 7).unwrap();
        let [high, low] = len.to_be_bytes();
        out.extend([
            0xFF,
            0xF1,
            (1 << 6) | (rate_index << 2) | (channels >> 2),
            ((channels & 3) << 6) | (high >> 3),
            (high << 5) | (low >> 3),
            (low << 5) | 0x1F,
            0xFC,
        ]);
        out.extend_from_slice(&packet.data);
    }
    out
}

/// What ffmpeg decodes, interleaved in its own channel order: that of the
/// WAVE masks.
fn ffmpeg(stream: Vec<u8>) -> Vec<f32> {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "aac", "-i", "pipe:0"])
        .args(["-f", "f32le", "-c:a", "pcm_f32le", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ffmpeg runs");
    let mut input = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || input.write_all(&stream));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && errors.is_empty(), "{errors}");
    let samples = output.stdout.as_chunks::<4>().0;
    samples.iter().map(|s| f32::from_le_bytes(*s)).collect()
}

fn system(encoder: &AtAacEncoder, packets: &[EncodedPacket]) -> Vec<f32> {
    let AudioEncoderConfig {
        channels,
        sample_rate,
        ..
    } = *encoder.config();
    let record = encoder.codec_config().unwrap();
    let mut decoder = AtAacDecoder::new(sample_rate, channels, &record).unwrap();
    let mut samples = Vec::new();
    for packet in packets {
        decoder.decode(&packet.data, &mut samples).unwrap();
    }
    decoder.finish(&mut samples).unwrap();
    samples
}

/// Goertzel magnitude of `frequency` at 48 kHz.
fn magnitude(samples: impl Iterator<Item = f32>, frequency: f32) -> f32 {
    let coefficient = 2.0 * (TAU * frequency / 48_000.0).cos();
    let (mut s1, mut s2, mut count) = (0.0_f32, 0.0_f32, 0.0_f32);
    for value in samples {
        (s1, s2) = (value + coefficient * s1 - s2, s1);
        count += 1.0;
    }
    (s1 * s1 + s2 * s2 - coefficient * s1 * s2).max(0.0).sqrt() / count
}

#[test]
fn each_channel_of_five_point_one_is_in_its_place() {
    if !ffmpeg_present() {
        return;
    }
    let samples: Vec<f32> = (0_u16..48_000)
        .flat_map(|n| TONES.map(|tone| 0.4 * (TAU * tone * f32::from(n) / 48_000.0).sin()))
        .collect();
    let mut encoder = AtAacEncoder::open(config(48_000, 6, 384)).unwrap();
    let packets = encode(&mut encoder, &samples);
    for (name, decoded) in [
        ("ffmpeg", ffmpeg(adts(&packets, 3, 6))),
        ("AudioToolbox", system(&encoder, &packets)),
    ] {
        assert_eq!(decoded.len(), packets.len() * 1_024 * 6, "{name}");
        let middle = &decoded[9_600 * 6..38_400 * 6];
        for (channel, _) in TONES.iter().enumerate() {
            let levels =
                TONES.map(|tone| magnitude(middle.iter().skip(channel).step_by(6).copied(), tone));
            println!("{name} channel {channel}: {levels:?}");
            for (other, level) in levels.iter().enumerate() {
                if other != channel {
                    assert!(
                        levels[channel] > 30.0 * level,
                        "{name}: channel {channel} has the tone of {other}"
                    );
                }
            }
        }
    }
}

/// A burst of noise is where the delay says, in both decoders.
#[test]
fn the_delay_is_where_decoders_find_the_first_sample() {
    if !ffmpeg_present() {
        return;
    }
    for (rate, index, channels, kbps) in [
        (48_000, 3, 1, 96),
        (48_000, 3, 2, 160),
        (44_100, 4, 2, 192),
        (48_000, 3, 6, 384),
    ] {
        let mut state = 0x2545_F491_u32;
        let mut burst = Vec::new();
        for _ in 0..1_024 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            burst.push(f32::from(u16::try_from(state >> 16).unwrap()) / 65_536.0 - 0.5);
        }
        let width = usize::from(channels);
        let mut samples = vec![0.0_f32; 16_384 * width];
        for (n, value) in burst.iter().enumerate() {
            samples[(8_192 + n) * width] = *value;
        }
        let mut encoder = AtAacEncoder::open(config(rate, channels, kbps)).unwrap();
        let packets = encode(&mut encoder, &samples);
        for (name, decoded) in [
            ("ffmpeg", ffmpeg(adts(&packets, index, channels))),
            ("AudioToolbox", system(&encoder, &packets)),
        ] {
            let first: Vec<f32> = decoded.iter().step_by(width).copied().collect();
            let score = |delay: usize| -> f32 {
                let at = &first[8_192 + delay..];
                at.iter().zip(&burst).map(|(a, b)| a * b).sum()
            };
            let found = (0..=4_096)
                .max_by(|a, b| score(*a).total_cmp(&score(*b)))
                .unwrap();
            println!(
                "{name}: {channels} channels at {rate} Hz: delay {found}, said {}",
                encoder.delay_samples()
            );
            assert_eq!(u32::try_from(found).unwrap(), encoder.delay_samples());
        }
    }
}

/// The bitrates Media Foundation offers all open here, so a profile made
/// on Windows records on a Mac: those above AudioToolbox's highest for 5.1
/// at that one. A bitrate it does not have is refused with those there are.
#[test]
fn the_bitrates_of_the_app_open() {
    let mut refused = Vec::new();
    for rate in [44_100, 48_000] {
        for (channels, factor) in [(1, 1), (2, 1), (6, 6)] {
            for kbps in openrecord_audio_codecs::MF_AAC_BITRATES_KBPS {
                let asked = kbps * factor;
                match AtAacEncoder::open(config(rate, channels, asked)) {
                    Ok(encoder) => {
                        let taken = encoder.config().bitrate_kbps;
                        assert_eq!(taken, if channels == 6 { asked.min(768) } else { asked });
                    }
                    Err(error) => refused.push(error.to_string()),
                }
            }
            match AtAacEncoder::open(config(rate, channels, 9)) {
                Err(EncoderError::UnsupportedConfig(why)) => println!("{why}"),
                other => panic!("{other:?}"),
            }
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

/// The bits spent follow the rate asked for.
#[test]
fn the_average_bitrate_is_the_one_asked_for() {
    let mut state = 7_u32;
    let noise: Vec<f32> = (0..48_000 * 8)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f32::from(u16::try_from(state >> 16).unwrap()) / 65_536.0 - 0.5
        })
        .collect();
    for kbps in [96_u32, 160, 192, 320] {
        let mut encoder = AtAacEncoder::open(config(48_000, 2, kbps)).unwrap();
        let bytes: usize = encode(&mut encoder, &noise)
            .iter()
            .map(|packet| packet.data.len())
            .sum();
        let spent = f64::from(u32::try_from(bytes).unwrap()) * 8.0 / 4_000.0;
        println!("{kbps} kbps asked, {spent:.0} spent on noise");
        assert!((0.85..=1.15).contains(&(spent / f64::from(kbps))));
    }
}
