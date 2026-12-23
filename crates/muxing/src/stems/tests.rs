//! The pieces of the stem export that need no recording: names, folders,
//! time arithmetic. `tests/stems.rs` writes recordings with the muxers
//! and reads the WAV files back.

use super::*;

#[test]
fn labels_become_safe_unique_file_names() {
    let names = file_names(&[
        "Mic",
        "",
        "mic",
        "Game: Audio / Music?",
        "  ..Desktop.. ",
        "Mic",
        "CON",
        "com1.x",
        "COM",
        "\u{1}\u{2}",
        "Voix française",
    ]);
    assert_eq!(
        names,
        [
            "Mic.wav",
            "Track 2.wav",
            "mic (2).wav",
            "Game_ Audio _ Music_.wav",
            "Desktop.wav",
            "Mic (3).wav",
            "_CON.wav",
            "_com1.x.wav",
            "COM.wav",
            "__.wav",
            "Voix française.wav",
        ]
    );
    let long = "a".repeat(400);
    let name = &file_names(&[&long])[0];
    assert_eq!(name.chars().count(), MAX_NAME + 4);
}

/// The names Windows keeps for its ports are told by characters: a label
/// of four bytes whose third byte is inside one is a name like another.
#[test]
fn a_short_label_with_an_accent_or_an_emoji_names_its_file() {
    assert_eq!(
        file_names(&[
            "Clé",
            "Thé",
            "\u{1F3A4}",
            "COM1",
            "lpt9",
            "COM\u{B9}",
            "COM12"
        ]),
        [
            "Clé.wav",
            "Thé.wav",
            "\u{1F3A4}.wav",
            "_COM1.wav",
            "_lpt9.wav",
            "_COM\u{B9}.wav",
            "COM12.wav",
        ]
    );
}

#[test]
fn a_label_that_names_another_track_number_is_still_unique() {
    assert_eq!(
        file_names(&["Track 2", ""]),
        ["Track 2.wav", "Track 2 (2).wav"]
    );
}

#[test]
fn stem_folders_are_named_after_the_recording() {
    let source = Path::new("rec").join("Show 2026-12-22.mkv");
    assert_eq!(
        folder_name(&source, 1).as_deref(),
        Some("Show 2026-12-22 stems")
    );
    assert_eq!(
        folder_name(&source, 2).as_deref(),
        Some("Show 2026-12-22 stems (2)")
    );
}

#[test]
fn a_new_folder_is_made_and_none_is_reused() {
    let dir = std::env::temp_dir().join(format!("openrecord-stems-folder-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("clip.mp4");
    assert_eq!(make_folder(&source), Ok(dir.join("clip stems")));
    assert_eq!(make_folder(&source), Ok(dir.join("clip stems (2)")));
    fs::write(dir.join("clip stems (3)"), b"a file").unwrap();
    assert_eq!(make_folder(&source), Ok(dir.join("clip stems (4)")));
    let missing = dir.join("gone").join("clip.mp4");
    assert_eq!(make_folder(&missing), Err(StemError::Unavailable));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn time_is_rescaled_to_the_nearest_sample() {
    assert_eq!(rescale(1_000, 1_000, 48_000), 48_000);
    assert_eq!(rescale(1, 3, 48_000), 16_000);
    // 1 ms in 44.1 kHz samples: 44.1, to 44.
    assert_eq!(rescale(1_000_000, 1_000_000_000, 44_100), 44);
    // Half away from zero, on both sides.
    assert_eq!(rescale(1, 2, 1), 1);
    assert_eq!(rescale(-1, 2, 1), -1);
    assert_eq!(rescale(-1_024, 48_000, 48_000), -1_024);
    assert_eq!(rescale(5, 0, 48_000), 0);
}

fn track(start: i64, media_frames: u64) -> AudioTrack {
    AudioTrack {
        label: String::new(),
        codec: StemCodec::Flac,
        sample_rate: 48_000,
        channels: 2,
        packets: Vec::new(),
        gaps: Vec::new(),
        media_frames,
        start,
    }
}

#[test]
fn a_track_lasts_from_time_zero_to_its_end() {
    assert_eq!(track(0, 96_000).frames(), 96_000);
    assert_eq!(track(4_800, 96_000).frames(), 100_800, "starts late");
    assert_eq!(track(-1_024, 97_024).frames(), 96_000, "priming left out");
    assert_eq!(track(-5_000, 4_000).frames(), 0, "all before time zero");
}
