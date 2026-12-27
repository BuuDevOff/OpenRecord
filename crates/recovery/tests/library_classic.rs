//! Classic MP4 and MOV files in the recording library, made by the app's
//! own writers in a temporary folder: a recording finished in place
//! (ADR-0264) with its length and tracks, the same one moved or renamed
//! without its journal, and a conversion next to its recording
//! (ADR-0122). A classic file of another program is left out.
//!
//! With ffprobe on `PATH`, the lengths listed are compared with the ones
//! it reads. Without it, that check prints `SKIPPED`.

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::library_index::{IndexedRecording, LibraryIndex};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{
    LibraryEntry, LibraryError, LibraryState, RecordingLibrary,
};
use openrecord_application::ports::remux::Remuxer;
use openrecord_muxing::{finish_in_place, ClassicFlavor, FileRemuxer};
use openrecord_recovery::{crc32, FileRecordingLibrary, FileRecovery, RecoveryConfig};
use support::{fresh_dir, record_multitrack, End};

/// Pictures at 30 fps in each recording, and the time they take.
const FRAMES: i64 = 45;
const LENGTH: Duration = Duration::from_millis(1_500);

fn library() -> FileRecordingLibrary {
    FileRecordingLibrary::new(FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    }))
}

/// Write `name` in `dir` as the app leaves a classic recording at its
/// stop: finished in place, with the journal that names `container`.
fn classic(dir: &Path, name: &str, flavor: ClassicFlavor, container: &str) {
    let recording = record_multitrack(name, FRAMES, 15, 2, End::Finalized).recording;
    let journal = &recording.journal;
    let header_end = journal.iter().position(|&byte| byte == b'\n').unwrap() + 1;
    let header = format!(
        "{{\"type\":\"header\",\"version\":2,\"session\":7,\"media\":\"{name}\",\
         \"container\":\"{container}\"}}"
    );
    let header = format!("{header} {:08x}\n", crc32(header.as_bytes()));
    let journal = [header.as_bytes(), &journal[header_end..]].concat();
    fs::write(dir.join(name), &recording.media).unwrap();
    fs::write(dir.join(format!("{name}.orjournal")), journal).unwrap();
    finish_in_place(&dir.join(name), flavor).unwrap();
}

fn listed(library: &FileRecordingLibrary, dir: &Path) -> Vec<LibraryEntry> {
    let mut entries = library.list(dir, &[]).unwrap().entries;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

fn names(entries: &[LibraryEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

/// `entry` is a whole recording of [`LENGTH`] in `container`, with its
/// picture and its two audio tracks.
fn assert_whole(entry: &LibraryEntry, container: Container) {
    let name = &entry.name;
    assert_eq!(entry.state, LibraryState::Complete, "{name}");
    assert_eq!(entry.container, Some(container), "{name}");
    assert_eq!((entry.video_tracks, entry.audio_tracks), (1, 2), "{name}");
    assert_eq!(entry.codecs, ["av01", "mp4a", "mp4a"], "{name}");
    let duration = entry
        .duration
        .unwrap_or_else(|| panic!("{name}: no length"));
    assert!(
        duration.abs_diff(LENGTH) < Duration::from_millis(50),
        "{name}: {duration:?}"
    );
    assert_eq!(entry.bytes, Some(fs::metadata(&entry.path).unwrap().len()));
    same_as_ffprobe(&entry.path, duration);
}

/// ffprobe reads the length the library lists.
fn same_as_ffprobe(path: &Path, duration: Duration) {
    let output = Command::new("ffprobe")
        .args(["-v", "fatal", "-show_entries", "format=duration"])
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output();
    let Ok(output) = output else {
        println!("SKIPPED: ffprobe is not on PATH");
        return;
    };
    assert!(output.status.success());
    let read: f64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap();
    println!("ffprobe: {read} s, listed: {duration:?}");
    assert!((read - duration.as_secs_f64()).abs() < 0.05);
}

#[test]
fn a_classic_recording_is_listed_with_its_length_and_tracks() {
    let dir = fresh_dir("library-classic-finished");
    classic(&dir, "take.mov", ClassicFlavor::QuickTime, "mov");
    classic(&dir, "take.mp4", ClassicFlavor::Mp4, "mp4");
    let entries = listed(&library(), &dir);
    assert_eq!(names(&entries), ["take.mov", "take.mp4"]);
    assert_whole(&entries[0], Container::Mov);
    assert_whole(&entries[1], Container::Mp4);
}

#[test]
fn a_classic_recording_renamed_or_moved_without_its_journal_stays_listed() {
    let dir = fresh_dir("library-classic-renamed");
    classic(&dir, "take.mov", ClassicFlavor::QuickTime, "mov");
    classic(&dir, "take.mp4", ClassicFlavor::Mp4, "mp4");
    let moved = dir.join("best of");
    fs::create_dir(&moved).unwrap();
    fs::rename(dir.join("take.mov"), moved.join("take.mov")).unwrap();
    fs::rename(dir.join("take.mp4"), dir.join("My best game.mp4")).unwrap();
    let entries = listed(&library(), &dir);
    assert_eq!(names(&entries), ["My best game.mp4", "take.mov"]);
    assert_whole(&entries[0], Container::Mp4);
    assert_whole(&entries[1], Container::Mov);
}

#[test]
fn a_conversion_is_listed_next_to_its_recording() {
    let dir = fresh_dir("library-classic-converted");
    let recording = record_multitrack("clip.mp4", FRAMES, 15, 2, End::Finalized).recording;
    recording.write(&dir, "clip.mp4");
    let plan = FileRemuxer
        .plan(&dir.join("clip.mp4"), Container::Mp4)
        .unwrap();
    let (_keep, cancel) = cancellation_pair();
    FileRemuxer.remux(&plan, &cancel).unwrap();
    let entries = listed(&library(), &dir);
    assert_eq!(names(&entries), ["clip.mp4", "clip.remuxed.mp4"]);
    assert_whole(&entries[0], Container::FMp4);
    assert_whole(&entries[1], Container::Mp4);
}

#[test]
fn a_classic_file_of_another_program_is_not_listed() {
    let dir = fresh_dir("library-classic-foreign");
    classic(&dir, "take.mp4", ClassicFlavor::Mp4, "mp4");
    let mut film = fs::read(dir.join("take.mp4")).unwrap();
    let ours = b"Open Record video";
    let mut renamed = 0;
    for at in 0..film.len() - ours.len() {
        if film[at..].starts_with(ours) {
            film[at..at + ours.len()].copy_from_slice(b"GPAC ISO Video Ha");
            renamed += 1;
        }
    }
    assert!(renamed > 0);
    fs::write(dir.join("film.mp4"), film).unwrap();
    assert_eq!(names(&listed(&library(), &dir)), ["take.mp4"]);
}

/// An index made by a version that did not read classic files.
#[derive(Debug, Default)]
struct Old(Mutex<Vec<IndexedRecording>>);

impl LibraryIndex for Old {
    fn recordings(&self, _: &Path) -> Vec<IndexedRecording> {
        let mut kept = self.0.lock().unwrap().clone();
        for recording in &mut kept {
            recording.entry.duration = None;
        }
        kept
    }

    fn replace(&self, _: &Path, recordings: Vec<IndexedRecording>) {
        *self.0.lock().unwrap() = recordings;
    }
}

#[test]
fn an_index_without_the_length_is_read_again() {
    let dir = fresh_dir("library-classic-index");
    classic(&dir, "take.mp4", ClassicFlavor::Mp4, "mp4");
    let index = std::sync::Arc::new(Old::default());
    let library = library().with_index(std::sync::Arc::clone(&index) as _);
    for _ in 0..2 {
        assert_whole(&listed(&library, &dir)[0], Container::Mp4);
    }
    assert_eq!(index.0.lock().unwrap().len(), 1);
}

#[test]
fn a_folder_moved_away_is_told_from_one_that_cannot_be_reached() {
    let dir = fresh_dir("library-classic-folder");
    let folder = dir.join("Open Record");
    let refused = |folder: &Path| library().list(folder, &[]).unwrap_err();
    // Not made yet, moved, renamed or deleted: what it goes in is there.
    assert_eq!(refused(&folder), LibraryError::Missing);
    fs::create_dir(&folder).unwrap();
    assert_eq!(library().list(&folder, &[]).unwrap().entries, []);
    fs::rename(&folder, dir.join("Elsewhere")).unwrap();
    assert_eq!(refused(&folder), LibraryError::Missing);
    // No path in what the user reads.
    assert!(!refused(&folder).to_string().contains("Elsewhere"));
}

/// A drive letter nothing has, as an unplugged drive leaves it.
#[cfg(windows)]
#[test]
fn a_folder_of_an_unplugged_drive_cannot_be_reached() {
    let Some(away) = ('E'..='Z')
        .rev()
        .map(|letter| format!("{letter}:\\"))
        .find(|drive| !Path::new(drive).exists())
    else {
        println!("SKIPPED: every drive letter is taken");
        return;
    };
    let folder = Path::new(&away).join("Videos").join("Open Record");
    assert_eq!(
        library().list(&folder, &[]).unwrap_err(),
        LibraryError::Unreachable
    );
}
