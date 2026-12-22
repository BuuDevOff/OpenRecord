//! A split recording on the program under the app's space watch
//! (ADR-0084, ADR-0176): the disk fills up while a later part is
//! written. That part's write gets the reserve back through the same
//! valve as the first file, the watch stops the recording, and every
//! part, the one written when the disk filled up included, is finished
//! and reads back whole. The hook the app tells the user through is
//! called once.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use openrecord_application::ports::recorder::{LocalTime, RecordingFolder};
use openrecord_application::services::recorder_space::{SpaceValve, STOPPED_FULL};
use openrecord_application::services::recording::{RecordingOutput, SplitLimits};

use super::*;

/// The recordings folder of this test, whose recordings split every
/// 400 ms (the settings' smallest split is a minute).
struct SplitFolder(PathBuf);

impl RecordingFolder for SplitFolder {
    fn directory(&self) -> Result<PathBuf, String> {
        Ok(self.0.clone())
    }

    fn local_time(&self) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 12,
            day: 22,
            hour: 9,
            minute: 0,
            second: 0,
        }
    }

    fn split_limits(&self) -> Option<SplitLimits> {
        Some(SplitLimits {
            max_bytes: None,
            max_duration: Some(Duration::from_millis(400)),
        })
    }
}

/// The recording's files in `dir`, sorted: the first and its parts.
fn media_in(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "mp4"))
        .collect();
    files.sort();
    files
}

#[test]
fn a_later_part_on_a_full_volume_gets_the_reserve_back_and_every_part_is_whole() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let scratch = Scratch::new("split-full-volume");
    let dir = scratch.0.join("Open Record");
    std::fs::create_dir_all(&dir).unwrap();
    let full = Arc::new(AtomicBool::new(false));
    let refused = Arc::new(AtomicU64::new(0));
    let valve = SpaceValve::new();
    let volume: super::super::launch::TestVolume = {
        let (dir, full, refused) = (dir.clone(), Arc::clone(&full), Arc::clone(&refused));
        Box::new(move |output: RecordingOutput| RecordingOutput {
            sink: Box::new(FillingVolume {
                inner: output.sink,
                dir: dir.clone(),
                full: Arc::clone(&full),
                refused: Arc::clone(&refused),
            }),
            journal: output.journal,
        })
    };
    let rig = rig(TestProgram::new(&clock));
    let launcher = rig.recorder.with_volume(volume).with_valve(valve.clone());
    let folder = Arc::new(SplitFolder(dir.clone()));
    let service = RecorderService::new(Arc::new(launcher), Arc::clone(&folder) as _);
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    // Told once the watch stops it, as the app posts its notification.
    let stops = Arc::new(AtomicU64::new(0));
    let told = Arc::clone(&stops);
    let (recorder, _) = super::super::watch_space(
        Arc::new(service),
        folder as _,
        preferences,
        valve.clone(),
        Some(Arc::new(move || {
            told.fetch_add(1, Ordering::SeqCst);
        })),
    );

    let first = recorder.start().expect("the split recording starts");
    assert_eq!(reserves_in(&dir).len(), 1, "the reserve is held");
    // The disk fills up once a later part is written.
    let parted = wait_until(Duration::from_secs(30), || media_in(&dir).len() >= 2);
    assert!(parted, "no second part: {:?}", media_in(&dir));
    assert_eq!(refused.load(Ordering::SeqCst), 0);
    full.store(true, Ordering::SeqCst);
    let stopped = wait_until(Duration::from_secs(30), || {
        matches!(
            recorder.status(),
            RecorderStatus::Ready { problem: Some(ref problem), .. } if problem == STOPPED_FULL
        )
    });
    assert!(
        stopped,
        "the watch did not stop it: {:?}",
        recorder.status()
    );
    assert!(refused.load(Ordering::SeqCst) >= 1, "no write was refused");
    assert!(valve.opened(), "the reserve was not given back");
    assert!(
        wait_until(Duration::from_secs(30), || stops.load(Ordering::SeqCst)
            == 1),
        "the user was not told"
    );
    let file = recorder.stop().expect("the user's stop gets the file");
    assert_eq!(file.path, first);
    assert!(file.complete, "{file:?}");
    assert_eq!(reserves_in(&dir), Vec::<String>::new());

    let parts = media_in(&dir);
    assert!(parts.len() >= 2, "{parts:?}");
    let mut frames = 0;
    for part in &parts {
        let data = std::fs::read(part).unwrap();
        let read = frames_read_back(&data, RecordingContainer::FragmentedMp4);
        assert!(read > 0, "a part holds no frame");
        frames += read;
        let journal = read_journal(&std::fs::read(journal_path_for(part)).unwrap()).unwrap();
        let finalized = journal.finalized.expect("a final journal record");
        assert_eq!(finalized.committed.bytes_written, data.len() as u64);
    }
    assert_eq!(frames, file.frames, "frames over every part");
}
