//! The recording library (`TASK.md` 8.7) on real recordings written to a
//! temporary folder, read through the real scanner: duration, size,
//! container and tracks of each file, and which files it leaves out. The
//! folder is checked to be unchanged by the listing. A recording of the
//! single-track writer is remuxed to a classic MP4 next to it.

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::remux::Remuxer;
use openrecord_muxing::FileRemuxer;

use openrecord_application::ports::library_index::{IndexedRecording, LibraryIndex};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{
    LibraryEntry, LibraryState, RecordingLibrary,
};
use openrecord_application::ports::recovery::UnrecoverableReason;
use openrecord_recovery::{FileRecordingLibrary, FileRecovery, RecoveryConfig};
use support::{assert_same, fresh_dir, record, record_multitrack, snapshot, End};

fn library() -> FileRecordingLibrary {
    FileRecordingLibrary::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    }))
}

fn entry<'a>(entries: &'a [LibraryEntry], name: &str) -> &'a LibraryEntry {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("no entry {name}"))
}

/// An index that holds what it is given, of one folder.
#[derive(Debug, Default)]
struct HeldIndex(Mutex<Vec<IndexedRecording>>);

impl HeldIndex {
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|recording| recording.entry.name.clone())
            .collect();
        names.sort();
        names
    }

    /// Mark every recording kept, so that a list that takes it from here
    /// can be told from one that reads the file.
    fn mark(&self) {
        for recording in self.0.lock().unwrap().iter_mut() {
            recording.entry.codecs = vec!["kept".to_owned()];
        }
    }
}

impl LibraryIndex for HeldIndex {
    fn recordings(&self, _: &Path) -> Vec<IndexedRecording> {
        self.0.lock().unwrap().clone()
    }

    fn replace(&self, _: &Path, recordings: Vec<IndexedRecording>) {
        *self.0.lock().unwrap() = recordings;
    }
}

/// The names of the entries of `dir` that `library` took from the index.
fn taken_from_the_index(library: &FileRecordingLibrary, dir: &Path) -> Vec<String> {
    let listed = library.list(dir, &[]).unwrap();
    let mut names: Vec<String> = listed
        .entries
        .iter()
        .filter(|entry| entry.codecs == ["kept"])
        .map(|entry| entry.name.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn an_index_spares_reading_the_finished_recordings_that_did_not_change() {
    let dir = fresh_dir("library-index");
    record("done.mp4", 45, 15, End::Finalized).write(&dir, "done.mp4");
    record("other.mp4", 30, 15, End::Finalized).write(&dir, "other.mp4");
    let cut = record("cut.mp4", 45, 15, End::Cancelled);
    cut.write(&dir, "cut.mp4");
    fs::write(dir.join("cut.recovered.mp4"), &cut.media).unwrap();

    let index = Arc::new(HeldIndex::default());
    let indexed = library().with_index(Arc::clone(&index) as _);
    let plain = library().list(&dir, &[]).unwrap();
    assert_eq!(indexed.list(&dir, &[]).unwrap(), plain);
    assert_eq!(
        index.names(),
        ["cut.recovered.mp4", "done.mp4", "other.mp4"],
        "an interrupted recording is read each time"
    );
    // Taken from the index, the list is the same.
    assert_eq!(indexed.list(&dir, &[]).unwrap(), plain);
    index.mark();
    assert_eq!(
        taken_from_the_index(&indexed, &dir),
        ["cut.recovered.mp4", "done.mp4", "other.mp4"]
    );

    // A recording that changed, or whose journal did, is read again; one
    // that is gone is no longer listed nor kept.
    index.mark();
    let journal = dir.join("done.mp4.orjournal");
    fs::remove_file(&journal).unwrap();
    record("other.mp4", 60, 15, End::Finalized).write(&dir, "other.mp4");
    fs::remove_file(dir.join("cut.recovered.mp4")).unwrap();
    assert_eq!(taken_from_the_index(&indexed, &dir), Vec::<String>::new());
    assert_eq!(index.names(), ["done.mp4", "other.mp4"]);
    let listed = indexed.list(&dir, &[]).unwrap();
    assert_eq!(listed, library().list(&dir, &[]).unwrap());
    assert_eq!(
        entry(&listed.entries, "other.mp4").duration,
        Some(Duration::from_secs(2))
    );

    // One being recorded is never taken from the index.
    index.mark();
    let recording = indexed.list(&dir, &[dir.join("done.mp4")]).unwrap();
    assert_eq!(
        entry(&recording.entries, "done.mp4").state,
        LibraryState::Recording
    );
    assert_eq!(index.names(), ["other.mp4"]);
}

#[test]
fn a_recording_changed_just_now_is_not_kept_by_the_index() {
    let dir = fresh_dir("library-index-recent");
    record("done.mp4", 30, 15, End::Finalized).write(&dir, "done.mp4");
    let index = Arc::new(HeldIndex::default());
    // The app's scanner, whose recent window the file is still within.
    let library = FileRecordingLibrary::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::from_secs(3_600),
        ..RecoveryConfig::default()
    }))
    .with_index(Arc::clone(&index) as _);
    assert_eq!(library.list(&dir, &[]).unwrap().entries.len(), 1);
    assert_eq!(index.names(), Vec::<String>::new());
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
    // A copy an earlier repair made of it, cut short: its length is
    // listed, nothing else.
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
    assert_eq!((copy.bytes, copy.duration), (Some(100), None));
    assert!(copy.modified.is_some());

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
        (finished.media.len() + cut_at + 10 + 100) as u64
    );
}

#[test]
fn the_app_s_library_does_not_read_the_media_of_an_interrupted_recording() {
    let dir = fresh_dir("library-headers");
    // Interrupted after its last fragment, with one changed byte of
    // sample data: only a read of the whole file would see it.
    let mut whole = record("whole.mp4", 45, 15, End::Cancelled);
    let inside = usize::try_from(whole.checkpoints[8].bytes_written).unwrap() - 1;
    whole.media[inside] ^= 0x01;
    whole.write(&dir, "whole.mp4");
    let checked = library().list(&dir, &[]).unwrap();
    assert!(
        entry(&checked.entries, "whole.mp4").duration < Some(Duration::from_millis(1_500)),
        "a scan that reads it whole leaves the changed fragment out"
    );
    let listed = FileRecordingLibrary::default().list(&dir, &[]).unwrap();
    let whole = entry(&listed.entries, "whole.mp4");
    assert_eq!(whole.state, LibraryState::Interrupted);
    assert_eq!(whole.duration, Some(Duration::from_millis(1_500)));
}

#[test]
fn the_name_a_conversion_took_is_not_listed_as_an_unreadable_file() {
    let dir = fresh_dir("library-converting");
    record("clip.mp4", 30, 15, End::Finalized).write(&dir, "clip.mp4");
    // What a conversion holds while it writes (and leaves when it is
    // killed): its name, empty, and its data under another one.
    fs::write(dir.join("clip.remuxed.mp4"), b"").unwrap();
    fs::write(dir.join("clip.remuxed.mp4.partial"), b"unfinished").unwrap();
    // An empty file of no conversion is still said to be unreadable.
    fs::write(dir.join("empty.mp4"), b"").unwrap();
    let listed = library().list(&dir, &[]).unwrap();
    let mut names: Vec<_> = listed
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["clip.mp4", "empty.mp4"]);
    assert_eq!(
        entry(&listed.entries, "empty.mp4").state,
        LibraryState::Unreadable(UnrecoverableReason::Empty)
    );
}

#[cfg(windows)]
#[test]
fn a_recording_another_program_still_writes_is_listed_as_being_recorded() {
    let dir = fresh_dir("library-elsewhere");
    record("live.mp4", 30, 15, End::Cancelled).write(&dir, "live.mp4");
    record("done.mp4", 30, 15, End::Finalized).write(&dir, "done.mp4");
    let writing = |name: &str| {
        fs::File::options()
            .append(true)
            .open(dir.join(name))
            .unwrap()
    };
    let (live, done) = (writing("live.mp4"), writing("done.mp4"));
    // Not in the list of files this process records.
    let state = |name: &str| {
        let listed = library().list(&dir, &[]).unwrap();
        entry(&listed.entries, name).state
    };
    assert_eq!(state("live.mp4"), LibraryState::Recording);
    assert_eq!(state("done.mp4"), LibraryState::Complete);
    drop((live, done));
    assert_eq!(state("live.mp4"), LibraryState::Interrupted);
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

#[test]
fn a_whole_repaired_copy_is_listed_with_its_duration_tracks_and_source() {
    let dir = fresh_dir("library-copy");
    // 60 frames at 30 fps with one audio track, and a whole copy of it a
    // repair made, which has no journal of its own.
    let recording = record_multitrack("take.mp4", 60, 15, 1, End::Finalized).recording;
    recording.write(&dir, "take.mp4");
    fs::write(dir.join("take.recovered.mp4"), &recording.media).unwrap();

    let before = snapshot(&dir);
    let listed = library().list(&dir, &[]).unwrap();
    assert_same(&before, &snapshot(&dir));

    let copy = entry(&listed.entries, "take.recovered.mp4");
    assert_eq!(copy.state, LibraryState::RepairedCopy);
    assert_eq!(copy.copy_of, Some(dir.join("take.mp4")));
    assert_eq!(copy.bytes, Some(recording.media.len() as u64));
    assert!(copy.modified.is_some());
    assert_eq!(copy.duration, Some(Duration::from_secs(2)));
    assert_eq!((copy.video_tracks, copy.audio_tracks), (1, 1));
    assert_eq!(copy.container, Some(Container::FMp4));
    let original = entry(&listed.entries, "take.mp4");
    assert_eq!(original.duration, copy.duration);
    assert_eq!(original.codecs, copy.codecs);
}

#[test]
fn a_video_only_recording_remuxes_and_the_library_lists_the_copy() {
    let dir = fresh_dir("library-remux");
    // 90 frames at 30 fps, a keyframe every 15: the single-track writer.
    let recording = record("clip.mp4", 90, 15, End::Finalized);
    recording.write(&dir, "clip.mp4");
    let source = dir.join("clip.mp4");

    let plan = FileRemuxer
        .plan(&source, Container::Mp4)
        .expect("a finished single-track recording remuxes");
    assert_eq!((plan.tracks, plan.samples), (1, 90));
    assert_eq!(plan.duration, Duration::from_secs(3));
    let (_keep, cancel) = cancellation_pair();
    let done = FileRemuxer.remux(&plan, &cancel).unwrap();
    assert_eq!(done.output, dir.join("clip.remuxed.mp4"));
    assert_eq!(fs::metadata(&done.output).unwrap().len(), plan.output_len);
    assert_eq!(fs::read(&source).unwrap(), recording.media);

    // The classic copy has no journal and no fragments: its `moov` says
    // that Open Record wrote it (`library_classic.rs`).
    let listed = library().list(&dir, &[]).unwrap();
    let mut names: Vec<_> = listed
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["clip.mp4", "clip.remuxed.mp4"]);

    let present = Command::new("ffprobe")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !present {
        println!("SKIPPED: ffprobe is not on the PATH");
        return;
    }
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_entries",
            "stream=codec_type,nb_read_packets:format=format_name",
            "-of",
            "csv=p=0",
        ])
        .arg(&done.output)
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    println!("ffprobe: {}", text.trim());
    assert!(text.contains("video,90"), "{text}");
    assert!(text.contains("mp4"), "{text}");
}
