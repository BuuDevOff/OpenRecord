//! Encoding overhead of a recording with 1, 2, 6, 8 and 16 stereo audio
//! tracks (TASK 6.1v), in release:
//!
//! ```text
//! cargo test --release -p openrecord-audio-codecs --test bench_tracks -- --ignored --nocapture
//! ```
//!
//! One encoder per track (16-bit PCM, 16-bit FLAC, and on Windows the
//! Media Foundation AAC-LC encoder at 160 kbit/s), fed 30 s of synthetic
//! stereo (a tone per track plus low noise) in 480-frame engine blocks,
//! as a recording feeds them. Each row times, per block, `feed` + `drain`
//! of every track's encoder one after the other on one thread (a
//! recording runs each track's encoder on its own thread, so this is the
//! total CPU work, not the wall time). A counting allocator reads the
//! Rust heap the open encoders hold after 100 blocks, packets excluded;
//! what Media Foundation allocates for itself is not counted. "Delay" is what the encoder reports
//! as its priming, and "first packet" how many input frames it took
//! before the first packet came out: the encoder's share of the latency.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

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

const RATE: u32 = 48_000;
const BLOCK: usize = 480;
const SECONDS: usize = 30;
const TRACKS: [usize; 5] = [1, 2, 6, 8, 16];
const RUNS: usize = 3;

#[derive(Debug, Clone, Copy)]
enum Codec {
    Pcm16,
    Flac16,
    #[cfg(windows)]
    Aac160,
}

impl Codec {
    fn label(self) -> &'static str {
        match self {
            Codec::Pcm16 => "PCM 16-bit",
            Codec::Flac16 => "FLAC 16-bit",
            #[cfg(windows)]
            Codec::Aac160 => "AAC-LC 160 kbit/s",
        }
    }

    fn open(self) -> Box<dyn AudioEncoder> {
        let config = |codec, bitrate_kbps| AudioEncoderConfig {
            codec,
            sample_rate: RATE,
            channels: 2,
            bitrate_kbps,
        };
        match self {
            Codec::Pcm16 => {
                Box::new(PcmEncoder::open(config(AudioCodec::Pcm, 0), PcmFormat::S16Le).unwrap())
            }
            Codec::Flac16 => {
                Box::new(FlacEncoder::open(config(AudioCodec::Flac, 0), FlacDepth::S16).unwrap())
            }
            #[cfg(windows)]
            Codec::Aac160 => Box::new(
                openrecord_audio_codecs::MfAacEncoder::open(config(AudioCodec::Aac, 160)).unwrap(),
            ),
        }
    }
}

fn codecs() -> Vec<Codec> {
    #[allow(unused_mut)]
    let mut codecs = vec![Codec::Pcm16, Codec::Flac16];
    #[cfg(windows)]
    if openrecord_audio_codecs::AudioCodecRegistry::mf_aac_descriptor().is_some() {
        codecs.push(Codec::Aac160);
    } else {
        println!("the Media Foundation AAC encoder is not available: AAC skipped");
    }
    codecs
}

/// Engine blocks of track `track`: a tone of its own plus low noise.
fn blocks(track: usize) -> Vec<AudioFrame> {
    let count = SECONDS * usize::try_from(RATE).unwrap() / BLOCK;
    let mut state = 0x2545_F491_u32 ^ u32::try_from(track).unwrap();
    #[allow(clippy::cast_precision_loss)]
    let freq = 200.0 + 50.0 * track as f32;
    (0..count)
        .map(|block| {
            let mut data = Vec::with_capacity(BLOCK * 2 * 4);
            for frame in 0..BLOCK {
                #[allow(clippy::cast_precision_loss)]
                let t = (block * BLOCK + frame) as f32 / RATE as f32;
                for channel in 0..2_u8 {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    #[allow(clippy::cast_precision_loss)]
                    let noise = (state as f32 / u32::MAX as f32 - 0.5) * 0.02;
                    let tone =
                        0.3 * (std::f32::consts::TAU * (freq + f32::from(channel)) * t).sin();
                    data.extend_from_slice(&(tone + noise).to_le_bytes());
                }
            }
            AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Stereo,
                sample_rate: RATE,
                samples_per_channel: u32::try_from(BLOCK).unwrap(),
                data: Arc::from(data),
                pts: Timestamp::new(i64::try_from(block * BLOCK).unwrap(), RATE),
            }
        })
        .collect()
}

struct Run {
    per_block_us: Vec<f64>,
    bytes: usize,
    held_bytes: i64,
    delay: u32,
    first_packet_frames: usize,
}

#[allow(clippy::needless_range_loop)]
fn run(codec: Codec, tracks: usize, input: &[Vec<AudioFrame>]) -> Run {
    let before = LIVE_BYTES.load(Ordering::Relaxed);
    let mut encoders: Vec<Box<dyn AudioEncoder>> = (0..tracks).map(|_| codec.open()).collect();
    let mut out: Vec<Vec<EncodedPacket>> = (0..tracks).map(|_| Vec::with_capacity(4096)).collect();
    let blocks = input[0].len();
    let mut per_block_us = Vec::with_capacity(blocks);
    let mut first_packet_frames = None;
    let mut held_bytes = 0;
    for block in 0..blocks {
        let start = Instant::now();
        for (track, encoder) in encoders.iter_mut().enumerate() {
            encoder.feed(&input[track][block]).unwrap();
            encoder.drain(&mut out[track]).unwrap();
        }
        per_block_us.push(start.elapsed().as_secs_f64() * 1e6);
        if first_packet_frames.is_none() && !out[0].is_empty() {
            first_packet_frames = Some((block + 1) * BLOCK);
        }
        if block == 100 {
            // The encoders' own memory, without the packets they emitted.
            let packets: usize = out
                .iter()
                .flatten()
                .map(|p| p.data.len() + std::mem::size_of::<EncodedPacket>())
                .sum();
            held_bytes = LIVE_BYTES.load(Ordering::Relaxed)
                - before
                - i64::try_from(packets).unwrap()
                - i64::try_from(
                    out.iter()
                        .map(|o| o.capacity() * std::mem::size_of::<EncodedPacket>())
                        .sum::<usize>(),
                )
                .unwrap();
        }
    }
    let delay = encoders[0].delay_samples();
    for (track, encoder) in encoders.iter_mut().enumerate() {
        encoder.flush(&mut out[track]).unwrap();
    }
    Run {
        per_block_us,
        bytes: out.iter().flatten().map(|p| p.data.len()).sum(),
        held_bytes,
        delay,
        first_packet_frames: first_packet_frames.unwrap_or(0),
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[index]
}

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn encoding_cost_per_track_count() {
    let input: Vec<Vec<AudioFrame>> = (0..16).map(blocks).collect();
    println!("{SECONDS} s of stereo per track in {BLOCK}-frame blocks; {RUNS} runs per row");
    println!(
        "| codec | tracks | run | median µs | p95 µs | max µs | mean µs | mean µs per track | \
         % of real time | encoder heap bytes | output bytes/s | delay samples | \
         first packet after frames |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for codec in codecs() {
        for tracks in TRACKS {
            for index in 1..=RUNS {
                let result = run(codec, tracks, &input);
                let mut sorted = result.per_block_us.clone();
                sorted.sort_by(f64::total_cmp);
                #[allow(clippy::cast_precision_loss)]
                let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
                #[allow(clippy::cast_precision_loss)]
                let per_track = mean / tracks as f64;
                #[allow(clippy::cast_precision_loss)]
                let rate = result.bytes as f64 / SECONDS as f64;
                println!(
                    "| {} | {tracks} | {index} | {:.1} | {:.1} | {:.1} | {mean:.1} | \
                     {per_track:.2} | {:.3} % | {} | {rate:.0} | {} | {} |",
                    codec.label(),
                    percentile(&sorted, 0.5),
                    percentile(&sorted, 0.95),
                    sorted[sorted.len() - 1],
                    mean / 10_000.0 * 100.0,
                    result.held_bytes,
                    result.delay,
                    result.first_packet_frames
                );
                assert!(result.bytes > 0);
            }
        }
    }
}
