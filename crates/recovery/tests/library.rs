//! The recording library (`TASK.md` 8.7) on real recordings written to a
//! temporary folder, read through the real scanner: duration, size,
//! container and tracks of each file, and which files it leaves out. The
//! folder is checked to be unchanged by the listing.

mod support;

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recovery::UnrecoverableReason;
use openrecord_application::services::recording_library::{
    LibraryEntry, LibraryState, RecordingLibraryService,
};
use openrecord_recovery::{FileRecovery, RecoveryConfig};
use support::{assert_same, fresh_dir, record, record_multitrack, snapshot, End};

fn library() -> RecordingLibraryService {
    RecordingLibraryService::new(Arc::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })))
}

fn entry<'a>(entries: &'a [LibraryEntry], name: &str) -> &'a LibraryEntry {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("no entry {name}"))
}

#[test]
fn a_folder_of_recordings_lists_each_with_its_duration_size_and_container() {
    let dir = fresh_dir("library-list");

    // 45 frames at 30 fps with two audio tracks: 1.5 s, finished.
    let finished = record_multitrack("finished.mp4", 45, 15, 2, End::Finalized).recording;
    finished.write(&dir, "finished.mp4");

    // 90 frames, cut in the middle of a fragment: interrupted.
    let long = record("cut.mp4", 90, 15, End::Finalized);
    let cut_at = usize::try_from(long.checkpoints[10].bytes_written).unwrap() + 40;
    fs::write(dir.join("cut.mp4"), &long.media[..cut_at]).unwrap();
    fs::write(
        dir.join("cut.mp4.orjournal"),
        long.journal_at(u64::try_from(cut_at).unwrap()),
    )
    .unwrap();
    // A copy an earlier repair made of it.
    fs::write(dir.join("cut.recovered.mp4"), &long.media[..100]).unwrap();

    // Being recorded now.
    fs::write(dir.join("live.mp4"), b"anything").unwrap();
    // A file that only looks like a recording by its name, and a journal
    // whose recording is gone: both left out.
    fs::write(dir.join("notes.mp4"), b"not a video at all").unwrap();
    let gone = record("gone.mp4", 15, 15, End::Finalized);
    fs::write(dir.join("gone.mp4.orjournal"), &gone.journal).unwrap();
    // A journal whose recording never got past its header: unreadable.
    let early = record("early.mp4", 15, 15, End::Cancelled);
    fs::write(dir.join("early.mp4"), &early.media[..10]).unwrap();
    fs::write(dir.join("early.mp4.orjournal"), early.journal_at(10)).unwrap();

    let before = snapshot(&dir);
    let listed = library().list(&dir, &[dir.join("live.mp4")]).unwrap();
    assert_same(&before, &snapshot(&dir));

    let mut names: Vec<_> = listed
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "cut.mp4",
            "cut.recovered.mp4",
            "early.mp4",
            "finished.mp4",
            "live.mp4"
        ]
    );

    let done = entry(&listed.entries, "finished.mp4");
    let summary = finished.checkpoints.last().unwrap();
    assert_eq!(done.state, LibraryState::Complete);
    assert_eq!(done.container, Some(Container::FMp4));
    assert_eq!(done.bytes, Some(finished.media.len() as u64));
    assert_eq!(done.duration, Some(summary.duration));
    assert_eq!(done.duration, Some(Duration::from_millis(1_500)));
    assert_eq!((done.video_tracks, done.audio_tracks), (1, 2));
    assert_eq!(done.codecs, ["av01", "mp4a", "mp4a"]);
    assert!(done.modified.is_some());
    assert_eq!(done.path, dir.join("finished.mp4"));

    let interrupted = entry(&listed.entries, "cut.mp4");
    assert_eq!(interrupted.state, LibraryState::Interrupted);
    assert_eq!(interrupted.bytes, Some(cut_at as u64));
    assert_eq!(
        interrupted.duration,
        Some(long.checkpoints[10].duration),
        "the complete fragments only"
    );
    assert_eq!((interrupted.video_tracks, interrupted.audio_tracks), (1, 0));

    let copy = entry(&listed.entries, "cut.recovered.mp4");
    assert_eq!(copy.state, LibraryState::RepairedCopy);
    assert_eq!(copy.copy_of, Some(dir.join("cut.mp4")));
    assert_eq!((copy.bytes, copy.duration), (None, None));

    let live = entry(&listed.entries, "live.mp4");
    assert_eq!(live.state, LibraryState::Recording);
    assert_eq!((live.bytes, live.duration), (None, None));

    let early = entry(&listed.entries, "early.mp4");
    assert_eq!(
        early.state,
        LibraryState::Unreadable(UnrecoverableReason::HeaderIncomplete)
    );
    assert_eq!(early.duration, None);

    assert_eq!(
        listed.total_bytes(),
        (finished.media.len() + cut_at + 10) as u64
    );
}

#[test]
fn recordings_in_subfolders_are_listed_and_a_missing_folder_is_an_error() {
    let dir = fresh_dir("library-nested");
    let nested = dir.join("2026").join("december");
    fs::create_dir_all(&nested).unwrap();
    record("deep.mp4", 30, 15, End::Finalized).write(&nested, "deep.mp4");
    let listed = library().list(&dir, &[]).unwrap();
    assert_eq!(listed.entries.len(), 1);
    assert_eq!(listed.entries[0].path, nested.join("deep.mp4"));
    assert_eq!(listed.entries[0].duration, Some(Duration::from_secs(1)));

    let error = library().list(&dir.join("missing"), &[]).unwrap_err();
    assert!(error
        .to_string()
        .starts_with("The recordings could not be listed"));
}
