//! Cost of the Media Foundation AAC encoder (ADR-0022): encode 60 s of
//! synthetic audio in 10 ms engine blocks, as the recording feeds it,
//! for mono, stereo and 5.1, and for six stereo tracks one after the
//! other. Prints the time per block and the share of real time.
//!
//! ```text
//! cargo test --release -p openrecord-audio-codecs --test bench_aac -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_audio_codecs::{AudioCodecRegistry, MfAacEncoder};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

const RATE: u32 = 48_000;
const BLOCK: usize = 480;
const SECONDS: usize = 60;

/// Engine blocks of a tone per channel plus a little noise, so the
/// encoder has something to code.
fn blocks(channels: u8) -> Vec<AudioFrame> {
    let layout = ChannelLayout::from_channel_count(channels).unwrap();
    let count = SECONDS * usize::try_from(RATE).unwrap() / BLOCK;
    let mut state = 0x2545_F491_u32;
    (0..count)
        .map(|block| {
            let mut data = Vec::with_capacity(BLOCK * usize::from(channels) * 4);
            for frame in 0..BLOCK {
                let index = block * BLOCK + frame;
                #[allow(clippy::cast_precision_loss)]
                let t = index as f32 / RATE as f32;
                for channel in 0..channels {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    #[allow(clippy::cast_precision_loss)]
                    let noise = (state as f32 / u32::MAX as f32 - 0.5) * 0.02;
                    let tone = 0.3 * (TAU * (300.0 + 200.0 * f32::from(channel)) * t).sin();
                    data.extend_from_slice(&(tone + noise).to_le_bytes());
                }
            }
            AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout,
                sample_rate: RATE,
                samples_per_channel: u32::try_from(BLOCK).unwrap(),
                data: Arc::from(data),
                pts: Timestamp::new(i64::try_from(block * BLOCK).unwrap(), RATE),
            }
        })
        .collect()
}

struct Run {
    per_block: Vec<Duration>,
    bytes: usize,
    packets: usize,
}

fn encode(channels: u8, bitrate_kbps: u32, input: &[AudioFrame]) -> Run {
    let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels,
        bitrate_kbps,
    })
    .unwrap();
    let mut out: Vec<EncodedPacket> = Vec::with_capacity(4096);
    let mut per_block = Vec::with_capacity(input.len());
    for frame in input {
        let started = Instant::now();
        encoder.feed(frame).unwrap();
        encoder.drain(&mut out).unwrap();
        per_block.push(started.elapsed());
    }
    encoder.flush(&mut out).unwrap();
    Run {
        per_block,
        bytes: out.iter().map(|packet| packet.data.len()).sum(),
        packets: out.len(),
    }
}

fn report(label: &str, run: &mut Run) {
    run.per_block.sort();
    let at = |q: f64| {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let index = ((run.per_block.len() - 1) as f64 * q).round() as usize;
        run.per_block[index].as_secs_f64() * 1e6
    };
    let total: Duration = run.per_block.iter().sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = total.as_secs_f64() * 1e6 / run.per_block.len() as f64;
    #[allow(clippy::cast_precision_loss)]
    let share = total.as_secs_f64() / SECONDS as f64 * 100.0;
    #[allow(clippy::cast_precision_loss)]
    let rate = run.bytes as f64 / SECONDS as f64;
    println!(
        "| {label} | {:.1} | {:.1} | {:.1} | {:.1} | {mean:.1} | {share:.3} % | {} | {rate:.0} |",
        at(0.0),
        at(0.5),
        at(0.95),
        at(1.0),
        run.packets
    );
}

#[test]
#[ignore = "benchmark; run in release with --ignored --nocapture"]
fn aac_encode_cost_per_engine_block() {
    if AudioCodecRegistry::mf_aac_descriptor().is_none() {
        println!("SKIPPED: the Media Foundation AAC encoder is not available");
        return;
    }
    println!(
        "| setting | min µs | median µs | p95 µs | max µs | mean µs | % of real time | packets | bytes/s |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for (channels, bitrate) in [(1, 96), (2, 160), (6, 768)] {
        let input = blocks(channels);
        let mut run = encode(channels, bitrate, &input);
        report(&format!("{channels} ch, {bitrate} kbit/s"), &mut run);
    }
    // Six stereo tracks of a recording: six encoders, one block each in
    // turn, timed together.
    let input = blocks(2);
    let mut encoders: Vec<MfAacEncoder> = (0..6)
        .map(|_| {
            MfAacEncoder::open(AudioEncoderConfig {
                codec: AudioCodec::Aac,
                sample_rate: RATE,
                channels: 2,
                bitrate_kbps: 160,
            })
            .unwrap()
        })
        .collect();
    let mut out = Vec::with_capacity(4096);
    let mut per_block = Vec::with_capacity(input.len());
    for frame in &input {
        let started = Instant::now();
        for encoder in &mut encoders {
            encoder.feed(frame).unwrap();
            encoder.drain(&mut out).unwrap();
        }
        per_block.push(started.elapsed());
    }
    for encoder in &mut encoders {
        encoder.flush(&mut out).unwrap();
    }
    let mut run = Run {
        per_block,
        bytes: out.iter().map(|packet| packet.data.len()).sum(),
        packets: out.len(),
    };
    report("6 × 2 ch, 160 kbit/s", &mut run);
}
