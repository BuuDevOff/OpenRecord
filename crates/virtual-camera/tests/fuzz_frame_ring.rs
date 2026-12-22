//! Malformed shared memory for the virtual camera's frame ring
//! (`docs/security/fuzzing.md`). The ring is the only channel between
//! Open Record and the camera media source, which runs with more
//! privileges and treats every word written by the other side as
//! untrusted; the app in turn reads the format the source requests.
//!
//! The seed is a ring as both sides leave it: created by the reader, a
//! format requested, two frames published. The cases change its words,
//! mostly the header and the slot headers (magic, version, sizes,
//! sequence words, frame sizes and lengths, the latest sequence, the
//! request) to the values a reader must bound, and now and then its
//! bytes. Both sides attach to each and read: the reader the latest
//! frame into a buffer of the negotiated size, the writer the requested
//! format. Each must succeed or refuse without a panic or a hang.

#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::sync::atomic::{AtomicU64, Ordering};

use harness::Rng;
use openrecord_virtual_camera::shared::formats::{Fourcc, MediaFormat};
use openrecord_virtual_camera::shared::ring::{Layout, RingReader, RingWriter};

const ITERATIONS: usize = 6000;

const SMALL: MediaFormat = MediaFormat::new(32, 16, Fourcc::Nv12, 30, 1);
const SMALL_LEN: usize = 32 * 16 * 3 / 2;

/// Words of the ring's header block.
const HEADER_WORDS: usize = 4096 / 8;
/// Words of a slot's header.
const SLOT_HEADER_WORDS: usize = 8;

fn layout() -> Layout {
    Layout::for_max_frame(SMALL_LEN * 2).unwrap()
}

fn to_bytes(words: &[AtomicU64]) -> Vec<u8> {
    words
        .iter()
        .flat_map(|word| word.load(Ordering::SeqCst).to_le_bytes())
        .collect()
}

fn to_words(bytes: &[u8]) -> Vec<AtomicU64> {
    bytes
        .chunks(8)
        .map(|chunk| {
            let mut word = [0_u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            AtomicU64::new(u64::from_le_bytes(word))
        })
        .collect()
}

/// The ring as both sides leave it after a request and two frames.
fn seed() -> Vec<u8> {
    let layout = layout();
    let words: Vec<AtomicU64> = (0..layout.total_words())
        .map(|_| AtomicU64::new(0))
        .collect();
    let mut reader = RingReader::create(&words[..], layout).unwrap();
    reader.request(&SMALL, 1234);
    reader.set_streaming(true, 10);
    let writer = RingWriter::attach(&words[..], layout).unwrap();
    writer.set_running(true, 4321, 10);
    for seq in 0..2_u8 {
        let frame: Vec<u8> = (0..SMALL_LEN)
            .map(|i| u8::try_from(i % 251).unwrap() ^ seq)
            .collect();
        writer
            .publish(&SMALL, &frame, 100 + u64::from(seq))
            .unwrap();
    }
    to_bytes(&words)
}

/// The words a ring's sides read their sizes and sequences from: the
/// header block's first words and each slot's header.
fn control_word(rng: &mut Rng, ring_words: usize) -> usize {
    let slot_stride = (ring_words - HEADER_WORDS) / 3;
    if rng.chance(40) {
        rng.below(64)
    } else {
        HEADER_WORDS + rng.below(3) * slot_stride + rng.below(SLOT_HEADER_WORDS)
    }
}

fn mutate_ring(rng: &mut Rng, memory: &[u8]) -> Vec<u8> {
    if rng.chance(15) {
        return harness::mutate(rng, memory);
    }
    let mut memory = memory.to_vec();
    let ring_words = memory.len() / 8;
    for _ in 0..=rng.below(4) {
        let word = control_word(rng, ring_words);
        let value = match rng.below(4) {
            0 => {
                let old = u64::from_le_bytes(memory[word * 8..word * 8 + 8].try_into().unwrap());
                old ^ (1 << rng.below(64))
            }
            1 => {
                let old = u64::from_le_bytes(memory[word * 8..word * 8 + 8].try_into().unwrap());
                old.wrapping_add(u64::try_from(rng.below(5)).unwrap())
                    .wrapping_sub(2)
            }
            _ => rng.interesting(),
        };
        memory[word * 8..word * 8 + 8].copy_from_slice(&value.to_le_bytes());
    }
    memory
}

fn read_both_sides(input: &[u8]) {
    let layout = layout();
    let words = to_words(input);
    if let Ok(reader) = RingReader::attach(&words[..], layout) {
        let mut out = vec![0_u8; SMALL_LEN];
        let _ = reader.read_latest(&SMALL, &mut out);
        let _ = reader.writer_alive(20);
        let _ = reader.latest();
        if let Ok(ticket) = reader.begin_read(&SMALL) {
            let mut short = vec![0_u8; SMALL_LEN / 2];
            let _ = reader.copy(&ticket, &mut short);
            let _ = reader.finish_read(&ticket);
        }
    }
    if let Ok(writer) = RingWriter::attach(&words[..], layout) {
        let _ = writer.requested_format(&[SMALL]);
        let _ = writer.reader_streaming(20);
    }
}

#[test]
fn fuzz_the_frame_ring() {
    let seed = seed();
    assert_eq!(seed.len(), layout().total_bytes());
    harness::check_with(
        "frame ring",
        vec![seed],
        64,
        ITERATIONS,
        mutate_ring,
        read_both_sides,
    );
}
