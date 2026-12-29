//! The next launch after the user moved, renamed or deleted finished
//! recordings in the file manager, over real files in a temporary folder:
//! their journals stay behind, and nothing is said of them.

use std::io::Write;

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::muxing::MuxSummary;
use openrecord_application::ports::recording_library::RecordingLibrary;
use openrecord_application::ports::recovery::RecoveryJournal;
use openrecord_application::ports::startup_recovery::RecoveryStatus;
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_path_for, FileRecordingLibrary,
    JournalHeader,
};

use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-recovery-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Record `name` with its journal, stopped cleanly when `finished`.
    fn record(&self, name: &str, finished: bool) -> PathBuf {
        let path = self.0.join(name);
        let bytes = b"a recording";
        let mut file = create_recording_file(&path).unwrap();
        let header = JournalHeader {
            session: 1,
            media: path.file_name().unwrap().to_string_lossy().into_owned(),
            container: "fmp4".to_owned(),
        };
        let mut journal = create_journal_file(&path, &header).unwrap();
        file.write_all(bytes).unwrap();
        if finished {
            let summary = MuxSummary {
                bytes_written: bytes.len() as u64,
                fragments: 1,
                samples: 30,
                duration: Duration::from_secs(1),
            };
            journal.finalize(&summary, true).unwrap();
        }
        path
    }

    /// The files the next launch says need attention.
    fn next_launch(&self) -> Vec<String> {
        let preferences: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
        let recovery = start(
            Some(&self.0),
            Arc::new(OutputsInUse::default()),
            &preferences,
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let list = loop {
            match recovery.status() {
                RecoveryStatus::Scanned(list) => break list,
                other => assert!(std::time::Instant::now() < deadline, "{other:?}"),
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        list.recordings.into_iter().map(|item| item.name).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn finished_recordings_moved_or_deleted_by_the_user_are_not_told_at_the_next_launch() {
    let folder = Folder::new();
    let elsewhere = folder.0.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let moved = folder.record("moved.mp4", true);
    let deleted = folder.record("deleted.mp4", true);
    let lost = folder.record("lost.mp4", false);
    std::fs::rename(&moved, elsewhere.join("moved.mp4")).unwrap();
    std::fs::remove_file(&deleted).unwrap();
    std::fs::remove_file(&lost).unwrap();
    for path in [&moved, &deleted, &lost] {
        assert!(journal_path_for(path).exists(), "its journal stays");
    }
    // The one that was never finished is still told.
    assert_eq!(folder.next_launch(), ["lost.mp4"]);
}

/// Recordings went straight into the folder before it had one folder for
/// each kind of file (ADR-0421), clips in the folder of their game.
#[test]
fn files_of_the_old_and_the_new_folders_are_listed_and_recovered_alike() {
    let folder = Folder::new();
    for inner in ["CS2", "Record", "Replay", "Replay/CS2"] {
        std::fs::create_dir(folder.0.join(inner)).unwrap();
    }
    let mut names = Vec::new();
    for (name, finished) in [
        ("old.mp4", true),
        ("CS2/old clip.mp4", true),
        ("Record/new.mp4", true),
        ("Replay/CS2/new clip.mp4", true),
        ("old cut.mp4", false),
        ("Record/new cut.mp4", false),
    ] {
        names.push(folder.record(name, finished));
    }
    let mut told = folder.next_launch();
    told.sort();
    assert_eq!(told, ["new cut.mp4", "old cut.mp4"]);

    let library = FileRecordingLibrary::default()
        .list(&folder.0, &[])
        .unwrap();
    let mut listed: Vec<_> = library
        .entries
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    listed.sort();
    names.sort();
    assert_eq!(listed, names);
}
