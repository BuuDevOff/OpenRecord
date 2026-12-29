//! The library index file: what comes back, what is kept, and the files
//! it must not overwrite.

use super::*;
use crate::test_support::TempDir;

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::new(seconds, 123_456_700)
}

fn recording(folder: &Path, name: &str) -> IndexedRecording {
    let path = folder.join(name);
    IndexedRecording {
        entry: LibraryEntry {
            name: display_name(&path),
            path,
            container: Some(Container::FMp4),
            bytes: Some(1_048_576),
            modified: Some(at(1_766_400_000)),
            duration: Some(Duration::from_millis(1_500)),
            video_tracks: 1,
            audio_tracks: 2,
            codecs: vec!["av01".to_owned(), "mp4a".to_owned(), "mp4a".to_owned()],
            state: LibraryState::Complete,
            copy_of: None,
            made_here: true,
            brought: None,
            pixels: None,
        },
        journal: Some(FileFingerprint {
            len: 512,
            modified: Some(at(1_766_400_001)),
        }),
    }
}

fn copy(folder: &Path, name: &str, source: &str) -> IndexedRecording {
    let mut copy = recording(folder, name);
    copy.entry.state = LibraryState::RepairedCopy;
    copy.entry.copy_of = Some(folder.join(source));
    copy.entry.duration = None;
    copy.entry.container = Some(Container::WebM);
    copy.journal = None;
    copy
}

fn names(recordings: &[IndexedRecording]) -> Vec<&str> {
    recordings
        .iter()
        .map(|recording| recording.entry.name.as_str())
        .collect()
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn what_was_kept_comes_back_in_the_next_run() {
    let dir = TempDir::new("library-index");
    let path = dir.path().join("data").join(LIBRARY_INDEX_FILE);
    let folder = dir.path().join("videos");
    let kept = vec![
        recording(&folder, "a.mp4"),
        copy(&folder, "b.recovered.webm", "b.webm"),
        recording(&folder.join("2026"), "a.mp4"),
    ];
    let index = FsLibraryIndex::new(path.clone());
    assert_eq!(index.recordings(&folder), []);
    assert!(!dir.path().join("data").exists(), "reading creates nothing");
    index.replace(&folder, kept.clone());

    let again = FsLibraryIndex::new(path.clone());
    let mut read = again.recordings(&folder);
    read.sort_by_key(|recording| recording.entry.path.components().count());
    assert_eq!(read.len(), 3);
    for recording in &kept {
        assert!(read.contains(recording), "{recording:?}");
    }
    assert_eq!(again.recordings(&dir.path().join("other")), []);

    // The same recordings are not written again.
    fs::remove_file(&path).unwrap();
    again.replace(&folder, kept);
    assert!(!path.exists());
    // One less is.
    again.replace(&folder, vec![recording(&folder, "a.mp4")]);
    assert_eq!(
        names(&FsLibraryIndex::new(path).recordings(&folder)),
        ["a.mp4"]
    );
}

#[test]
fn only_finished_files_that_a_change_would_show_on_are_kept() {
    let dir = TempDir::new("library-index-states");
    let folder = dir.path().join("videos");
    let mut refused = Vec::new();
    for state in [
        LibraryState::Interrupted,
        LibraryState::Recording,
        LibraryState::NewerVersion,
    ] {
        let mut other = recording(&folder, "state.mp4");
        other.entry.state = state;
        refused.push(other);
    }
    let mut no_length = recording(&folder, "length.mp4");
    no_length.entry.bytes = None;
    let mut no_time = recording(&folder, "time.mp4");
    no_time.entry.modified = None;
    let mut old = recording(&folder, "old.mp4");
    old.entry.modified = UNIX_EPOCH.checked_sub(Duration::from_secs(1));
    let mut journal = recording(&folder, "journal.mp4");
    journal.journal = Some(FileFingerprint {
        len: 1,
        modified: None,
    });
    let elsewhere = recording(dir.path(), "elsewhere.mp4");
    refused.extend([no_length, no_time, old, journal, elsewhere]);
    refused.push(recording(&folder, "kept.mp4"));
    let index = FsLibraryIndex::new(dir.path().join(LIBRARY_INDEX_FILE));
    index.replace(&folder, refused);
    assert_eq!(names(&index.recordings(&folder)), ["kept.mp4"]);
}

#[test]
fn a_damaged_index_is_set_aside_and_started_again() {
    for damaged in [
        &b"{\"format\":\"openrecord.library\",\"version\":1,"[..],
        b"{\"format\":\"openrecord.scenes\",\"version\":1}",
        b"{\"format\":\"openrecord.library\",\"version\":0}",
        b"\xff\xfe",
        b"",
    ] {
        let dir = TempDir::new("library-index-damaged");
        let path = dir.path().join(LIBRARY_INDEX_FILE);
        let folder = dir.path().join("videos");
        fs::write(&path, damaged).unwrap();
        let index = FsLibraryIndex::new(path.clone());
        assert_eq!(index.recordings(&folder), []);
        let aside = files(dir.path());
        assert_eq!(aside.len(), 1);
        assert!(aside[0].starts_with("library.json.corrupt-"), "{aside:?}");
        assert_eq!(fs::read(dir.path().join(&aside[0])).unwrap(), damaged);
        index.replace(&folder, vec![recording(&folder, "a.mp4")]);
        assert_eq!(
            names(&FsLibraryIndex::new(path).recordings(&folder)),
            ["a.mp4"]
        );
    }
}

#[test]
fn a_newer_or_larger_index_is_never_overwritten() {
    let dir = TempDir::new("library-index-newer");
    let path = dir.path().join(LIBRARY_INDEX_FILE);
    let folder = dir.path().join("videos");
    let newer = br#"{"format":"openrecord.library","version":2,"later":true}"#.to_vec();
    let larger = vec![b' '; 100];
    for (bytes, max_bytes) in [(newer, MAX_BYTES), (larger, 99)] {
        fs::write(&path, &bytes).unwrap();
        let index = FsLibraryIndex {
            max_bytes,
            ..FsLibraryIndex::new(path.clone())
        };
        index.replace(&folder, vec![recording(&folder, "a.mp4")]);
        assert_eq!(
            names(&index.recordings(&folder)),
            ["a.mp4"],
            "kept in memory for the run"
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(files(dir.path()), [LIBRARY_INDEX_FILE]);
    }
}

#[test]
fn an_index_too_large_to_be_read_back_is_not_written() {
    let dir = TempDir::new("library-index-cap");
    let path = dir.path().join(LIBRARY_INDEX_FILE);
    let folder = dir.path().join("videos");
    let index = FsLibraryIndex {
        max_bytes: 200,
        ..FsLibraryIndex::new(path.clone())
    };
    index.replace(&folder, vec![recording(&folder, "a.mp4")]);
    assert!(!path.exists());
    assert_eq!(names(&index.recordings(&folder)), ["a.mp4"]);
}

#[test]
fn a_recording_kept_before_its_maker_was_said_is_read_again() {
    let dir = TempDir::new("library-index-maker");
    let path = dir.path().join(LIBRARY_INDEX_FILE);
    let folder = dir.path().join("videos");
    FsLibraryIndex::new(path.clone()).replace(&folder, vec![recording(&folder, "a.mp4")]);
    let mut kept: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let said = kept
        .pointer_mut("/roots/0/recordings/0")
        .and_then(serde_json::Value::as_object_mut)
        .unwrap()
        .remove("made_here");
    assert_eq!(said, Some(serde_json::Value::Bool(true)));
    fs::write(&path, serde_json::to_vec(&kept).unwrap()).unwrap();
    assert_eq!(FsLibraryIndex::new(path).recordings(&folder), []);
}

#[test]
fn what_another_version_of_open_record_read_is_not_used() {
    let folder = Path::new("videos");
    let root = Root {
        path: "videos".to_owned(),
        recordings: vec![Recording::of(folder, &recording(folder, "a.mp4")).unwrap()],
    };
    let bytes = encode(std::slice::from_ref(&root), "1.0.0").unwrap();
    assert_eq!(decode(&bytes, "1.0.0"), FileRead::Roots(vec![root]));
    assert_eq!(decode(&bytes, "1.0.1"), FileRead::Roots(Vec::new()));
}

#[test]
fn the_folders_listed_last_are_kept() {
    let dir = TempDir::new("library-index-folders");
    let index = FsLibraryIndex::new(dir.path().join(LIBRARY_INDEX_FILE));
    let folder = |n: usize| dir.path().join(format!("videos-{n}"));
    for n in 0..=MAX_FOLDERS {
        index.replace(&folder(n), vec![recording(&folder(n), "a.mp4")]);
    }
    assert_eq!(index.recordings(&folder(0)), []);
    for n in 1..=MAX_FOLDERS {
        assert_eq!(index.recordings(&folder(n)).len(), 1, "{n}");
    }
}

#[test]
fn a_name_never_leads_out_of_its_folder() {
    let folder = Path::new("videos");
    assert_eq!(
        join(folder, "2026/a.mp4"),
        Some(folder.join("2026").join("a.mp4"))
    );
    for name in ["", "../a.mp4", "2026/../../a.mp4", "/a.mp4", ".", "a//b"] {
        assert_eq!(join(folder, name), None, "{name}");
    }
    if cfg!(windows) {
        for name in ["C:\\a.mp4", "C:a.mp4", "..\\a.mp4", "2026\\a.mp4"] {
            assert_eq!(join(folder, name), None, "{name}");
        }
    }
    assert_eq!(below(folder, Path::new("other/a.mp4")), None);
    assert_eq!(below(folder, folder), None);
}

#[test]
fn a_file_that_does_not_parse_never_panics() {
    // Every cut of a valid index, and every byte of it changed.
    let folder = Path::new("videos");
    let root = Root {
        path: "videos".to_owned(),
        recordings: vec![
            Recording::of(folder, &recording(folder, "a.mp4")).unwrap(),
            Recording::of(folder, &copy(folder, "b.recovered.mp4", "b.mp4")).unwrap(),
        ],
    };
    let bytes = encode(std::slice::from_ref(&root), READER).unwrap();
    let mut inputs: Vec<Vec<u8>> = (0..bytes.len()).map(|len| bytes[..len].to_vec()).collect();
    for index in 0..bytes.len() {
        for with in [b'9', b'"', b'}', 0] {
            let mut changed = bytes.clone();
            changed[index] = with;
            inputs.push(changed);
        }
    }
    for input in inputs {
        if let FileRead::Roots(roots) = decode(&input, READER) {
            for root in roots {
                for recording in root.recordings {
                    let _ = recording.restore(folder);
                }
            }
        }
    }
}
