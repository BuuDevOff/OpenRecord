//! Who made the files of the recording library (ADR-0354), on files the
//! app's own writers make in a temporary folder: a recording with its
//! journal, one renamed without it, the conversions and the repaired
//! copy are Open Record's; the same files with another program's mark in
//! them are not, whatever their name.

mod support;

use std::fs;
use std::path::Path;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::{Container, ContainerWriter, TrackConfig};
use openrecord_application::ports::recording_library::{LibraryKind, RecordingLibrary};
use openrecord_application::ports::remux::Remuxer;
use openrecord_muxing::{FileRemuxer, MatroskaFlavor, MatroskaWriter};
use openrecord_recovery::{FileRecordingLibrary, FileRecovery, RecoveryConfig};
use support::{fresh_dir, packet_for_tests, record, track_for_tests, End};

/// The name, the maker and the kind of each file of `dir`.
fn listed(dir: &Path) -> Vec<(String, bool, LibraryKind)> {
    let library = FileRecordingLibrary::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    }));
    let mut listed: Vec<_> = library
        .list(dir, &[])
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| (entry.name.clone(), entry.made_here, entry.kind()))
        .collect();
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    listed
}

/// Convert `source` into a classic MP4 next to it.
fn convert(source: &Path) {
    let plan = FileRemuxer.plan(source, Container::Mp4).unwrap();
    let (_keep, cancel) = cancellation_pair();
    FileRemuxer.remux(&plan, &cancel).unwrap();
}

/// Write a Matroska recording of two seconds at `path`, as the app does.
fn matroska(path: &Path) {
    let mut writer = MatroskaWriter::new(
        fs::File::create(path).unwrap(),
        MatroskaFlavor::Matroska,
        vec![TrackConfig::Video(track_for_tests())],
        Duration::from_millis(250),
    )
    .unwrap();
    for index in 0..60 {
        writer
            .write_packet(0, &packet_for_tests(index, index % 20 == 0))
            .unwrap();
    }
    writer.finish().unwrap();
}

/// Copy `from` to `to` with every `ours` in it replaced by `theirs`.
fn relabel(from: &Path, to: &Path, ours: &[u8], theirs: &[u8]) {
    assert_eq!(ours.len(), theirs.len());
    let mut bytes = fs::read(from).unwrap();
    let mut found = 0;
    for at in 0..=bytes.len() - ours.len() {
        if bytes[at..].starts_with(ours) {
            bytes[at..at + ours.len()].copy_from_slice(theirs);
            found += 1;
        }
    }
    assert!(found > 0);
    fs::write(to, bytes).unwrap();
}

#[test]
fn a_file_open_record_wrote_is_its_own_under_any_name() {
    let dir = fresh_dir("library-origin");
    let recording = record("clip.mp4", 60, 15, End::Finalized);
    recording.write(&dir, "clip.mp4");
    convert(&dir.join("clip.mp4"));
    matroska(&dir.join("clip.mkv"));
    fs::write(dir.join("clip.recovered.mp4"), &recording.media).unwrap();
    fs::write(dir.join("My best game.mp4"), &recording.media).unwrap();
    let replay = "Replay 2026-12-22 14-03-05.mp4";
    fs::write(dir.join(replay), &recording.media).unwrap();
    let files = listed(&dir);
    let names: Vec<_> = files.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "My best game.mp4",
            replay,
            "clip.mkv",
            "clip.mp4",
            "clip.recovered.mp4",
            "clip.remuxed.mp4",
        ]
    );
    for (name, made_here, kind) in files {
        assert!(made_here, "{name}");
        let wanted = if name == replay {
            LibraryKind::Replay
        } else {
            LibraryKind::Recording
        };
        assert_eq!(kind, wanted, "{name}");
    }
}

#[test]
fn a_video_of_another_program_is_not_open_record_s_whatever_its_name() {
    let dir = fresh_dir("library-origin-foreign");
    let work = fresh_dir("library-origin-foreign-work");
    record("clip.mp4", 60, 15, End::Finalized).write(&work, "clip.mp4");
    matroska(&work.join("clip.mkv"));
    relabel(
        &work.join("clip.mp4"),
        &dir.join("Open Record 2026-12-22 14-03-05.mp4"),
        b"Open Record video",
        b"GPAC ISO Video Ha",
    );
    relabel(
        &work.join("clip.mkv"),
        &dir.join("Replay 2026-12-22 14-03-05.mkv"),
        b"Open Record",
        b"Lavf61.7.10",
    );
    // The Matroska file is not listed at all: it has no journal.
    let files = listed(&dir);
    assert_eq!(files.len(), 1, "{files:?}");
    for (name, made_here, _) in files {
        assert!(!made_here, "{name}");
    }
}
