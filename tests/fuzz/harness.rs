//! Seeded randomized and malformed-input testing for parsers
//! (`docs/security/fuzzing.md`).
//!
//! Each parser test includes this file with `#[path]`, so every crate
//! uses the same generator and the same mutations without a
//! property-testing crate. [`check`] feeds a parser its valid seed
//! inputs, every truncation of them, then random mutations of them
//! (bit flips, inserted, deleted and repeated bytes, and length-like
//! integers such as `0xFFFF_FFFF` written over the bytes), each on a
//! worker thread:
//!
//! - a panic fails the test with the seed, the case number and the
//!   input in hexadecimal;
//! - a case that takes longer than the time limit fails the test with
//!   its input (a hang).
//!
//! Runs are deterministic. `OPENRECORD_FUZZ_ITERATIONS` sets the number
//! of random cases of each check, `OPENRECORD_FUZZ_SEED` the seed and
//! `OPENRECORD_FUZZ_TIMEOUT_SECS` the time limit of each case.

// Shared by the test modules of several crates; each uses part of it.
#![allow(dead_code)]

use std::fmt::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// Seed used when `OPENRECORD_FUZZ_SEED` is not set.
const DEFAULT_SEED: u64 = 0x0E5E_C0DE_F022_2026;

/// Time limit of one case when `OPENRECORD_FUZZ_TIMEOUT_SECS` is not
/// set. Generous: the machine may be busy with other builds and tests,
/// and the slowest case (a recovery scan, repair and validation) takes
/// milliseconds.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Longest prefix list of [`check`]: inputs longer than this many bytes
/// are cut at this many evenly spaced lengths instead of at every
/// length.
pub const MAX_TRUNCATIONS: usize = 512;

/// Most bytes of a failing input printed.
const MAX_PRINTED: usize = 4096;

/// Values written over the bytes of an input: sizes and counts that a
/// parser must refuse or bound.
const INTERESTING: [u64; 12] = [
    0,
    1,
    0x7F,
    0x80,
    0xFF,
    0x7FFF,
    0xFFFF,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFF,
    0x0100_0000_0000_0000,
    u64::MAX,
];

/// xorshift64* (Vigna, 2016).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`; `n` must not be zero.
    #[allow(clippy::cast_possible_truncation)] // the result is below `n`
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.next_u64() % 100 < percent
    }

    #[allow(clippy::cast_possible_truncation)] // the low byte is wanted
    pub fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.byte()).collect()
    }

    /// One of the values parsers must bound, or a random one.
    pub fn interesting(&mut self) -> u64 {
        if self.chance(80) {
            INTERESTING[self.below(INTERESTING.len())]
        } else {
            self.next_u64()
        }
    }
}

fn env_number(name: &str) -> Option<u64> {
    let text = std::env::var(name).ok()?;
    let text = text.trim();
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// Random cases of each check: `OPENRECORD_FUZZ_ITERATIONS`, or
/// `default`.
pub fn iterations(default: usize) -> usize {
    env_number("OPENRECORD_FUZZ_ITERATIONS")
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(default)
}

/// The seed of the runs: `OPENRECORD_FUZZ_SEED`, or a fixed one.
pub fn seed() -> u64 {
    env_number("OPENRECORD_FUZZ_SEED").unwrap_or(DEFAULT_SEED)
}

fn timeout() -> Duration {
    env_number("OPENRECORD_FUZZ_TIMEOUT_SECS").map_or(DEFAULT_TIMEOUT, Duration::from_secs)
}

/// The seed of one check: the run's seed mixed with the check's name,
/// so checks do not all see the same mutations.
pub fn seed_for(name: &str) -> u64 {
    name.bytes().fold(seed(), |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
    })
}

/// `input` with one to four random mutations applied.
pub fn mutate(rng: &mut Rng, input: &[u8]) -> Vec<u8> {
    let mut data = input.to_vec();
    let rounds = 1 + rng.below(4);
    for _ in 0..rounds {
        mutate_once(rng, &mut data);
    }
    data
}

fn mutate_once(rng: &mut Rng, data: &mut Vec<u8>) {
    if data.is_empty() {
        let len = 1 + rng.below(16);
        data.extend(rng.bytes(len));
        return;
    }
    let at = rng.below(data.len());
    match rng.below(9) {
        0 => data[at] ^= 1 << rng.below(8),
        1 => data[at] = rng.byte(),
        2 => {
            // A length-like integer, big- or little-endian, 1 to 8 bytes.
            let width = [1, 2, 3, 4, 8][rng.below(5)];
            let value = rng.interesting();
            let bytes = if rng.chance(50) {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            };
            let source = if rng.chance(50) {
                &bytes[8 - width..]
            } else {
                &bytes[..width]
            };
            for (offset, byte) in source.iter().enumerate() {
                if let Some(slot) = data.get_mut(at + offset) {
                    *slot = *byte;
                }
            }
        }
        3 => {
            let len = 1 + rng.below(16);
            let inserted = rng.bytes(len);
            data.splice(at..at, inserted);
        }
        4 => {
            let len = 1 + rng.below(data.len() - at);
            data.drain(at..at + len.min(64));
        }
        5 => data.truncate(at),
        6 => {
            // Repeat a range, as a duplicated element or record would.
            let len = 1 + rng.below((data.len() - at).min(256));
            let copy = data[at..at + len].to_vec();
            let to = rng.below(data.len() + 1);
            data.splice(to..to, copy);
        }
        7 => {
            let value = [0x00, 0xFF, 0x7F, 0x80][rng.below(4)];
            let len = 1 + rng.below((data.len() - at).min(32));
            data[at..at + len].fill(value);
        }
        _ => {
            // Swap two bytes.
            let other = rng.below(data.len());
            data.swap(at, other);
        }
    }
}

/// `input` cut short: at every length for inputs of at most `cuts`
/// bytes, at `cuts` evenly spaced lengths for longer ones.
pub fn truncations(input: &[u8], cuts: usize) -> Vec<Vec<u8>> {
    let len = input.len();
    if len <= cuts {
        (0..len).map(|cut| input[..cut].to_vec()).collect()
    } else {
        (0..cuts)
            .map(|step| input[..step * len / cuts].to_vec())
            .collect()
    }
}

/// The input in hexadecimal, at most [`MAX_PRINTED`] bytes of it.
pub fn hex(input: &[u8]) -> String {
    let mut text = String::new();
    for (index, byte) in input.iter().take(MAX_PRINTED).enumerate() {
        if index % 32 == 0 {
            text.push('\n');
        }
        let _ = write!(text, "{byte:02x}");
    }
    if input.len() > MAX_PRINTED {
        let _ = write!(text, "\n... {} bytes in all", input.len());
    }
    text
}

enum Outcome {
    /// One more case returned.
    Parsed,
    Done(usize),
    Panicked {
        case: usize,
        input: Vec<u8>,
        message: String,
    },
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "a panic without a message".to_owned()
    }
}

/// Feeds `parse` each seed, every truncation of each seed, then
/// `default_iterations` (or `OPENRECORD_FUZZ_ITERATIONS`) random
/// mutations of them. `parse` must return, error or not, for every
/// input: a panic or a run past the time limit fails the test. Returns
/// how many inputs were parsed. Without seeds, the random inputs are
/// random bytes.
pub fn check<F>(name: &str, seeds: Vec<Vec<u8>>, default_iterations: usize, parse: F) -> usize
where
    F: Fn(&[u8]) + Send + 'static,
{
    if seeds.is_empty() {
        let mut rng = Rng::new(seed_for(name));
        let total = iterations(default_iterations);
        return run(
            name,
            total,
            move |_| {
                let len = rng.below(256);
                rng.bytes(len)
            },
            parse,
        );
    }
    check_with(
        name,
        seeds,
        MAX_TRUNCATIONS,
        default_iterations,
        mutate,
        parse,
    )
}

/// [`check`] with each seed cut at `cuts` lengths at most (see
/// [`truncations`]) and the random cases made by `mutate` from a seed
/// chosen at random, for formats that need mutations of their own.
pub fn check_with<M, F>(
    name: &str,
    seeds: Vec<Vec<u8>>,
    cuts: usize,
    default_iterations: usize,
    mut mutate: M,
    parse: F,
) -> usize
where
    M: FnMut(&mut Rng, &[u8]) -> Vec<u8> + Send + 'static,
    F: Fn(&[u8]) + Send + 'static,
{
    assert!(!seeds.is_empty(), "{name}: no seed");
    let fixed: Vec<Vec<u8>> = seeds
        .iter()
        .flat_map(|input| std::iter::once(input.clone()).chain(truncations(input, cuts)))
        .collect();
    let total = fixed.len() + iterations(default_iterations);
    let mut rng = Rng::new(seed_for(name));
    run(
        name,
        total,
        move |case| {
            if let Some(input) = fixed.get(case) {
                return input.clone();
            }
            let base = &seeds[rng.below(seeds.len())];
            mutate(&mut rng, base)
        },
        parse,
    )
}

/// Feeds `parse` the `total` inputs `generate` makes, on a worker
/// thread, as [`check`] does.
pub fn run<G, F>(name: &str, total: usize, mut generate: G, parse: F) -> usize
where
    G: FnMut(usize) -> Vec<u8> + Send + 'static,
    F: Fn(&[u8]) + Send + 'static,
{
    let seed = seed_for(name);
    let current = Arc::new(Mutex::new((0_usize, Vec::new())));
    let (sender, receiver) = mpsc::channel();
    let worker_current = Arc::clone(&current);
    let worker = std::thread::Builder::new()
        .name(format!("fuzz {name}"))
        .spawn(move || {
            for case in 0..total {
                let input = generate(case);
                *worker_current
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = (case, input.clone());
                if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(|| parse(&input))) {
                    let _ = sender.send(Outcome::Panicked {
                        case,
                        input,
                        message: panic_message(payload.as_ref()),
                    });
                    return;
                }
                let _ = sender.send(Outcome::Parsed);
            }
            let _ = sender.send(Outcome::Done(total));
        })
        .expect("the fuzz worker thread starts");
    loop {
        match receiver.recv_timeout(timeout()) {
            Ok(Outcome::Parsed) => {}
            Ok(Outcome::Done(total)) => {
                let _ = worker.join();
                return total;
            }
            Ok(Outcome::Panicked {
                case,
                input,
                message,
            }) => {
                let _ = worker.join();
                panic!(
                    "{name}: case {case} (seed {seed:#x}) panicked: {message}\ninput ({} bytes):{}",
                    input.len(),
                    hex(&input)
                );
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let (case, _) = current
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                panic!("{name}: the worker stopped at case {case} (seed {seed:#x})");
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let (case, input) = current
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                panic!(
                    "{name}: case {case} (seed {seed:#x}) did not finish within {:?}\ninput ({} bytes):{}",
                    timeout(),
                    input.len(),
                    hex(&input)
                );
            }
        }
    }
}
