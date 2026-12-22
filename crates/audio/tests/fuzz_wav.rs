//! Malformed and randomized WAV files (`docs/security/fuzzing.md`): the
//! header reader and the sample decoder of audio file sources, which
//! read files the user picks.
//!
//! The seeds are WAV files of every sample type the reader takes, plain
//! and with `WAVE_FORMAT_EXTENSIBLE`, with a chunk it skips before the
//! data. The cases are those files cut short and mutated, with chunk
//! sizes, channel counts and rates among the bytes rewritten to the
//! values a reader must bound. The header must be read or refused, and
//! the samples it describes decoded, without a panic or a hang, and
//! without holding more than a small cap: the reader reads the header
//! only, never the whole file.

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::io::{Cursor, Read};

use openrecord_audio::files::wav::{decode, read_format};

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

const ITERATIONS: usize = 6000;

/// Most bytes reading a header and decoding one block may hold: the
/// decoded block below is the largest.
const CAP: usize = 1 << 20;

/// Samples decoded per block, as the file reader's ring would take.
const BLOCK: usize = 4096;

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xFFFE;

fn chunk(id: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    out.extend_from_slice(body);
    if body.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A WAV file of 2 channels at 48 kHz, `bits` per sample, `tag` PCM or
/// float, written with an extensible format when `extensible`.
fn wav(tag: u16, bits: u16, extensible: bool) -> Vec<u8> {
    let channels = 2_u16;
    let rate = 48_000_u32;
    let align = channels * bits / 8;
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&(if extensible { EXTENSIBLE } else { tag }).to_le_bytes());
    fmt.extend_from_slice(&channels.to_le_bytes());
    fmt.extend_from_slice(&rate.to_le_bytes());
    fmt.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    fmt.extend_from_slice(&align.to_le_bytes());
    fmt.extend_from_slice(&bits.to_le_bytes());
    if extensible {
        fmt.extend_from_slice(&22_u16.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        fmt.extend_from_slice(&3_u32.to_le_bytes());
        fmt.extend_from_slice(&tag.to_le_bytes());
        fmt.extend_from_slice(&[
            0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
        ]);
    }
    let samples: Vec<u8> = (0..32 * usize::from(align))
        .map(|i| u8::try_from(i * 37 % 251).unwrap())
        .collect();
    let mut body = b"WAVE".to_vec();
    body.extend(chunk(*b"fmt ", &fmt));
    body.extend(chunk(*b"LIST", b"INFOISFT\x05\x00\x00\x00test\x00"));
    body.extend(chunk(*b"data", &samples));
    chunk(*b"RIFF", &body)
}

fn seeds() -> Vec<Vec<u8>> {
    vec![
        wav(PCM, 8, false),
        wav(PCM, 16, false),
        wav(PCM, 24, true),
        wav(PCM, 32, false),
        wav(FLOAT, 32, true),
        wav(FLOAT, 64, false),
    ]
}

/// Reads the header, then decodes the first block of samples it
/// describes, as the file reader does.
fn read(input: &[u8]) {
    let mut cursor = Cursor::new(input);
    let Ok(format) = read_format(&mut cursor) else {
        return;
    };
    assert!(format.frames > 0 && format.block_align > 0);
    let mut bytes = vec![0_u8; BLOCK * format.sample.bytes()];
    let read = cursor.read(&mut bytes).unwrap();
    let mut out = vec![0.0_f32; BLOCK];
    let decoded = decode(format.sample, &bytes[..read], &mut out);
    assert!(decoded <= BLOCK);
}

#[test]
fn fuzz_wav_files() {
    let seeds = seeds();
    for seed in &seeds {
        read_format(&mut Cursor::new(seed)).unwrap();
    }
    harness::check("wav", seeds, ITERATIONS, |input| {
        alloc::bounded("the WAV reader", CAP, || read(input));
    });
}
