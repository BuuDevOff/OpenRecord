//! Malformed and randomized AAC `AudioSpecificConfig` records
//! (`docs/security/fuzzing.md`), read when a recording's or a file's
//! audio track is set up. Each must parse or be refused without a panic
//! or a hang.

#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use openrecord_audio_codecs::asc::parse;

#[test]
fn fuzz_audio_specific_configs() {
    let seeds = vec![
        // AAC-LC, 48 kHz, stereo.
        vec![0x11, 0x90],
        // AAC-LC, 44.1 kHz, 5.1.
        vec![0x12, 0x30],
        // An explicit 24-bit frequency.
        vec![0x17, 0x80, 0x5D, 0xC0, 0x10],
        // An escaped object type (31) and SBR signalling.
        vec![0xF8, 0x0C, 0x40, 0x00, 0x00],
    ];
    assert!(parse(&seeds[0]).is_ok());
    harness::check("asc", seeds, 50_000, |input| {
        let _ = parse(input);
    });
}
