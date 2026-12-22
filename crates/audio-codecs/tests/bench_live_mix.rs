//! Cost of keeping a source live past Instant Delay (`TASK.md` 17.9b,
//! ADR-0243): per AAC frame of the delayed part, one Media Foundation AAC
//! decode, the live part added sample by sample, and one AAC encode with
//! the stream's settings, as the mixing lane does for each destination
//! that keeps a source live. 60 s of stereo at 160 kbit/s; prints the
//! time per frame and the share of real time.
//!
//! ```text
//! cargo test --release -p openrecord-audio-codecs --test bench_live_mix -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_audio_codecs::{AudioCodecRegistry, MfAacDecoder, MfAacEncoder};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

const RATE: u32 = 48_000;
const FRAME: usize = 1024;
const SECONDS: usize = 60;

const CONFIG: AudioEncoderConfig = AudioEncoderConfig {
    codec: AudioCodec::Aac,
    sample_rate: RATE,
    channels: 2,
    bitrate_kbps: 160,
};

/// Interleaved stereo samples of a tone at `hz` plus a little noise.
fn tone(hz: f32, frames: usize, seed: u32) -> Vec<f32> {
    let mut state = seed;
    let mut samples = Vec::with_capacity(frames * 2);
    for index in 0..frames {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f32 / RATE as f32;
        for _ in 0..2 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            #[allow(clippy::cast_precision_loss)]
            let noise = (state as f32 / u32::MAX as f32 - 0.5) * 0.02;
            samples.push(0.3 * (TAU * hz * t).sin() + noise);
        }
    }
    samples
}

fn frame_of(samples: &[f32], index: usize) -> AudioFrame {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    AudioFrame {
        format: SampleFormat::F32Interleaved,
        layout: ChannelLayout::Stereo,
        sample_rate: RATE,
        samples_per_channel: u32::try_from(FRAME).unwrap(),
        data: Arc::from(data),
        pts: Timestamp::new(i64::try_from(index * FRAME).unwrap(), RATE),
    }
}

#[test]
#[ignore = "benchmark; run in release with --ignored --nocapture"]
fn live_mix_cost_per_aac_frame() {
    if AudioCodecRegistry::mf_aac_descriptor().is_none() {
        println!("SKIPPED: the Media Foundation AAC encoder is not available");
        return;
    }
    let frames = SECONDS * usize::try_from(RATE).unwrap() / FRAME;
    // The delayed part as the store holds it: encoded once, beforehand.
    let delayed = tone(220.0, frames * FRAME, 0x2545_F491);
    let mut stream = MfAacEncoder::open(CONFIG).unwrap();
    let mut stored: Vec<EncodedPacket> = Vec::with_capacity(frames + 8);
    for index in 0..frames {
        let span = index * FRAME * 2..(index + 1) * FRAME * 2;
        stream.feed(&frame_of(&delayed[span], index)).unwrap();
        stream.drain(&mut stored).unwrap();
    }
    stream.flush(&mut stored).unwrap();
    let asc = stream.codec_config().unwrap();
    let live = tone(660.0, (stored.len() + 1) * FRAME, 0x9E37_79B9);

    let mut decoder = MfAacDecoder::new(RATE, 2, &asc).unwrap();
    let mut encoder = MfAacEncoder::open(CONFIG).unwrap();
    let mut pcm = Vec::with_capacity(FRAME * 2 * 4);
    let mut out = Vec::with_capacity(stored.len() + 8);
    let mut per_frame = Vec::with_capacity(stored.len());
    for (index, packet) in stored.iter().enumerate() {
        let started = Instant::now();
        pcm.clear();
        decoder.decode(&packet.data, &mut pcm).unwrap();
        pcm.resize(FRAME * 2, 0.0);
        let span = index * FRAME * 2..(index + 1) * FRAME * 2;
        for (sample, live) in pcm.iter_mut().zip(&live[span]) {
            *sample = (*sample + live).clamp(-1.0, 1.0);
        }
        encoder.feed(&frame_of(&pcm, index)).unwrap();
        encoder.drain(&mut out).unwrap();
        per_frame.push(started.elapsed());
    }
    encoder.flush(&mut out).unwrap();
    assert!(out.len() + 4 >= stored.len(), "every frame encoded again");

    per_frame.sort();
    let at = |q: f64| {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let index = ((per_frame.len() - 1) as f64 * q).round() as usize;
        per_frame[index].as_secs_f64() * 1e6
    };
    let total: Duration = per_frame.iter().sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = total.as_secs_f64() * 1e6 / per_frame.len() as f64;
    #[allow(clippy::cast_precision_loss)]
    let share = total.as_secs_f64() / SECONDS as f64 * 100.0;
    println!(
        "| setting | frames | min µs | median µs | p95 µs | max µs | mean µs | % of one core |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    println!(
        "| decode + mix + encode, 2 ch, 160 kbit/s | {} | {:.1} | {:.1} | {:.1} | {:.1} | {mean:.1} | {share:.3} % |",
        per_frame.len(),
        at(0.0),
        at(0.5),
        at(0.95),
        at(1.0),
    );
}
