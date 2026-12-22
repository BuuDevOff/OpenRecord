//! Encoding overhead and memory per audio track, one encoder thread per
//! track as a recording runs them, for 1, 2, 6, 8 and 16 stereo tracks
//! (TASK 6.1v). In release, alone on its test thread:
//!
//! ```text
//! cargo test --release -p openrecord-audio-codecs --test bench_track_encoding -- --ignored --nocapture --test-threads=1
//! ```
//!
//! It prints its table in Markdown and writes it to
//! `bench_track_encoding.md` in Cargo's temporary directory for test
//! targets (the path is printed).
//!
//! The software paths that exist: 16-bit PCM, 16-bit FLAC and, on
//! Windows, the Media Foundation AAC-LC encoder (a software transform)
//! at 160 kbit/s. There is no Opus encoder in the tree (ADR-0022 defers
//! it), so Opus is not measured. Hardware encoders are not involved.
//!
//! Each track's thread opens its encoder, feeds it 100 warm-up blocks,
//! then, once every thread is ready, 300 s of synthetic stereo (a tone of
//! its own plus low noise) in 480-frame engine blocks as fast as it can,
//! timing `feed` + `drain` per block. The process's CPU time over that
//! window, Media Foundation's own threads included, divided by the audio
//! encoded gives the CPU cost per track as a share of one core in real
//! time. Memory per track is read after warm-up, with every packet
//! dropped: the process's private bytes (Windows; "n/a" elsewhere), which
//! include what Media Foundation allocates for itself but also the
//! committed stack and bookkeeping of the encoder's thread (the PCM rows
//! show that floor), and the live Rust heap of a counting allocator, which
//! counts neither, less the benchmark's own packet vector. Round 1's `bench_tracks`
//! runs the same encoders one after another on one thread instead.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

#[path = "../../audio/tests/support/process.rs"]
mod process;

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Barrier};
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
const BLOCKS_PER_SECOND: usize = 100;
/// Five minutes of audio per track and run, so the process CPU time,
/// which Windows counts in 15.6 ms ticks, spans many ticks even for PCM.
const SECONDS: usize = 300;
const WARM_UP: usize = 100;
const TRACKS: [usize; 5] = [1, 2, 6, 8, 16];
const RUNS: usize = 3;
/// Capacity of each thread's packet vector: the benchmark's own heap,
/// taken out of the heap per track.
const PACKETS_HELD: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
            Codec::Aac160 => "AAC-LC 160 kbit/s (Media Foundation)",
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
    }
    codecs
}

/// One second of engine blocks for track `track`: a tone of its own plus
/// low noise. Blocks are reused second after second with a new pts; a
/// clone shares the samples, so feeding allocates nothing for them.
fn second_of(track: usize) -> Vec<AudioFrame> {
    let mut state = 0x2545_F491_u32 ^ u32::try_from(track).unwrap();
    #[allow(clippy::cast_precision_loss)]
    let freq = 200.0 + 50.0 * track as f32;
    (0..BLOCKS_PER_SECOND)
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
                pts: Timestamp::new(0, RATE),
            }
        })
        .collect()
}

/// Block `index` of a track whose second of blocks is `second`.
fn block(second: &[AudioFrame], index: usize) -> AudioFrame {
    let mut frame = second[index % second.len()].clone();
    frame.pts = Timestamp::new(i64::try_from(index * BLOCK).unwrap(), RATE);
    frame
}

/// What one track's thread measured.
struct Track {
    per_block_us: Vec<f64>,
    bytes: usize,
}

struct Run {
    tracks: Vec<Track>,
    /// Process CPU time over the encoding window, in seconds.
    cpu_s: Option<f64>,
    wall_s: f64,
    private_per_track: Option<f64>,
    heap_per_track: f64,
}

#[allow(clippy::too_many_lines)]
fn run(codec: Codec, tracks: usize, seconds: usize, input: &Arc<Vec<Vec<AudioFrame>>>) -> Run {
    let blocks = seconds * BLOCKS_PER_SECOND;
    // Ready after warm-up; go once memory is read; done after encoding;
    // stop once CPU time is read.
    let ready = Arc::new(Barrier::new(tracks + 1));
    let go = Arc::new(Barrier::new(tracks + 1));
    let done = Arc::new(Barrier::new(tracks + 1));
    let private_before = process::private_bytes();
    let heap_before = LIVE_BYTES.load(Ordering::Relaxed);
    let threads: Vec<_> = (0..tracks)
        .map(|track| {
            let input = Arc::clone(input);
            let (ready, go, done) = (Arc::clone(&ready), Arc::clone(&go), Arc::clone(&done));
            std::thread::spawn(move || {
                let second = &input[track];
                let mut out: Vec<EncodedPacket> = Vec::with_capacity(PACKETS_HELD);
                let mut encoder = codec.open();
                for index in 0..WARM_UP {
                    encoder.feed(&block(second, index)).unwrap();
                    encoder.drain(&mut out).unwrap();
                    out.clear();
                }
                ready.wait();
                go.wait();
                // Allocated once memory is read, before the timed blocks.
                let mut per_block_us = Vec::with_capacity(blocks);
                let mut bytes = 0;
                for index in WARM_UP..WARM_UP + blocks {
                    let frame = block(second, index);
                    let start = Instant::now();
                    encoder.feed(&frame).unwrap();
                    encoder.drain(&mut out).unwrap();
                    per_block_us.push(start.elapsed().as_secs_f64() * 1e6);
                    bytes += out.iter().map(|p| p.data.len()).sum::<usize>();
                    out.clear();
                }
                done.wait();
                encoder.flush(&mut out).unwrap();
                Track {
                    per_block_us,
                    bytes,
                }
            })
        })
        .collect();
    ready.wait();
    // Every thread has its encoder open and warm, its packets dropped.
    let private_after = process::private_bytes();
    let heap_after = LIVE_BYTES.load(Ordering::Relaxed);
    let cpu_before = process::cpu_time();
    let wall = Instant::now();
    go.wait();
    done.wait();
    let wall_s = wall.elapsed().as_secs_f64();
    let cpu_s = process::cpu_time()
        .zip(cpu_before)
        .map(|(after, before)| after.saturating_sub(before).as_secs_f64());
    let tracks_measured: Vec<Track> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    #[allow(clippy::cast_precision_loss)]
    let per = |bytes: f64| bytes / tracks as f64;
    #[allow(clippy::cast_precision_loss)]
    let private_per_track = private_after
        .zip(private_before)
        .map(|(after, before)| per(after as f64 - before as f64));
    #[allow(clippy::cast_precision_loss)]
    let heap_per_track = per((heap_after - heap_before) as f64)
        - (PACKETS_HELD * std::mem::size_of::<EncodedPacket>()) as f64;
    Run {
        tracks: tracks_measured,
        cpu_s,
        wall_s,
        private_per_track,
        heap_per_track,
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

/// "min to max" of `values`, with `decimals` decimals; one value when
/// they agree; "n/a" for none.
fn range(values: &[f64], decimals: usize) -> String {
    if values.is_empty() {
        return "n/a".to_owned();
    }
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let low = format!("{low:.decimals$}");
    let high = format!("{high:.decimals$}");
    if low == high {
        low
    } else {
        format!("{low} to {high}")
    }
}

fn input() -> Arc<Vec<Vec<AudioFrame>>> {
    Arc::new((0..16).map(second_of).collect())
}

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture --test-threads=1"]
#[allow(clippy::too_many_lines)]
fn encoding_overhead_and_memory_per_track() {
    let input = input();
    let mut out = String::new();
    writeln!(
        out,
        "{SECONDS} s of stereo per track in {BLOCK}-frame blocks after {WARM_UP} of warm-up, one \
         thread per track, {RUNS} runs per row; ranges are over the runs. No Opus encoder exists \
         in the tree: not measured."
    )
    .unwrap();
    writeln!(
        out,
        "\n| codec | tracks | process CPU, % of one core per track | all tracks, % of one core | \
         per block per track: median µs | p95 µs | max µs | wall time for {SECONDS} s of audio, s | \
         private bytes per track | Rust heap per track | output bytes/s per track |"
    )
    .unwrap();
    writeln!(out, "|---|---|---|---|---|---|---|---|---|---|---|").unwrap();
    for codec in codecs() {
        for tracks in TRACKS {
            let runs: Vec<Run> = (0..RUNS)
                .map(|_| run(codec, tracks, SECONDS, &input))
                .collect();
            #[allow(clippy::cast_precision_loss)]
            let audio_s = (SECONDS * tracks) as f64;
            #[allow(clippy::cast_precision_loss)]
            let per_track: Vec<f64> = runs
                .iter()
                .filter_map(|r| r.cpu_s)
                .map(|cpu| cpu / audio_s * 100.0)
                .collect();
            #[allow(clippy::cast_precision_loss)]
            let all: Vec<f64> = runs
                .iter()
                .filter_map(|r| r.cpu_s)
                .map(|cpu| cpu / SECONDS as f64 * 100.0)
                .collect();
            let mut median = Vec::new();
            let mut p95 = Vec::new();
            let mut max = Vec::new();
            let mut rates = Vec::new();
            for run in &runs {
                let mut pooled: Vec<f64> = run
                    .tracks
                    .iter()
                    .flat_map(|t| t.per_block_us.iter().copied())
                    .collect();
                pooled.sort_by(f64::total_cmp);
                median.push(percentile(&pooled, 0.5));
                p95.push(percentile(&pooled, 0.95));
                max.push(pooled[pooled.len() - 1]);
                #[allow(clippy::cast_precision_loss)]
                rates.extend(run.tracks.iter().map(|t| t.bytes as f64 / SECONDS as f64));
            }
            let walls: Vec<f64> = runs.iter().map(|r| r.wall_s).collect();
            let private: Vec<f64> = runs.iter().filter_map(|r| r.private_per_track).collect();
            let heap: Vec<f64> = runs.iter().map(|r| r.heap_per_track).collect();
            writeln!(
                out,
                "| {} | {tracks} | {} % | {} % | {} | {} | {} | {} | {} | {} | {} |",
                codec.label(),
                range(&per_track, 3),
                range(&all, 2),
                range(&median, 1),
                range(&p95, 1),
                range(&max, 0),
                range(&walls, 2),
                range(&private, 0),
                range(&heap, 0),
                range(&rates, 0),
            )
            .unwrap();
        }
    }
    println!("{out}");
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("bench_track_encoding.md");
    std::fs::write(&file, &out).unwrap();
    println!("table written to {}", file.display());
}

/// The benchmark's own check, small enough for every test run: two
/// threads per codec encode one second each, PCM at its exact rate.
#[test]
fn every_codec_encodes_on_its_own_thread() {
    let input = input();
    for codec in codecs() {
        let run = run(codec, 2, 1, &input);
        assert_eq!(run.tracks.len(), 2);
        for track in &run.tracks {
            assert_eq!(track.per_block_us.len(), BLOCKS_PER_SECOND);
            assert!(track.bytes > 0, "{codec:?}");
            if codec == Codec::Pcm16 {
                // 48,000 frames of two 16-bit channels, give or take the
                // three blocks a PCM packet holds.
                assert!(
                    track.bytes.abs_diff(192_000) <= 3 * BLOCK * 4,
                    "{}",
                    track.bytes
                );
            }
        }
        if cfg!(windows) {
            assert!(run.cpu_s.is_some() && run.private_per_track.is_some());
        }
    }
}
