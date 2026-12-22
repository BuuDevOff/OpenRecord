//! Malformed and randomized dismissal markers (`docs/security/fuzzing.md`).
//! A marker sits next to a recording the user dismissed and is read by
//! every later scan; it may be damaged, cut or replaced like any file.
//!
//! The seeds are markers this module writes. Random bytes rarely get
//! past the marker's CRC-32, so most cases change the bytes before it
//! and write the checksum again, to reach the fields. Each must read or
//! be refused without a panic or a hang.

#[path = "../../../../tests/fuzz/harness.rs"]
mod harness;

use super::{Bound, JournalPrint, Marker, MarkerRead, MediaPrint};
use crate::journal::crc32;

const ITERATIONS: usize = 20_000;

fn seeds() -> Vec<Vec<u8>> {
    let full = Marker {
        media: "Take 1.mp4".into(),
        bound: Bound {
            media: Some(MediaPrint {
                len: 4_096,
                modified: Some((1_766_400_000, 123_456_700)),
            }),
            journal: Some(JournalPrint {
                len: 312,
                crc: 0xDEAD_BEEF,
            }),
        },
        dismissed_at: 1_766_400_100,
    };
    let bare = Marker {
        media: "é.mkv".into(),
        bound: Bound {
            media: None,
            journal: None,
        },
        dismissed_at: 0,
    };
    vec![full.encode(), bare.encode()]
}

/// `marker` mutated, then its last four bytes replaced by the CRC-32 of
/// the rest, as a writer would leave it.
fn mutate_marker(rng: &mut harness::Rng, marker: &[u8]) -> Vec<u8> {
    let body = &marker[..marker.len() - 4];
    let mut changed = harness::mutate(rng, body);
    if rng.chance(85) {
        let crc = crc32(&changed);
        changed.extend_from_slice(&crc.to_le_bytes());
    }
    changed
}

#[test]
fn fuzz_dismissal_markers() {
    let seeds = seeds();
    for seed in &seeds {
        assert!(matches!(Marker::decode(seed), MarkerRead::Read(_)));
    }
    harness::check_with(
        "dismissal marker",
        seeds,
        harness::MAX_TRUNCATIONS,
        ITERATIONS,
        mutate_marker,
        |input| {
            if let MarkerRead::Read(marker) = Marker::decode(input) {
                // What reads must write back the same bytes.
                assert_eq!(Marker::decode(&marker.encode()), MarkerRead::Read(marker));
            }
        },
    );
}
