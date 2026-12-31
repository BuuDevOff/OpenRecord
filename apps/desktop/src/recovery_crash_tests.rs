//! The next launch when the drive of the recordings folder is not there,
//! through the app's own recovery over a real folder.

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::startup_recovery::{RecoveryList, RecoveryStatus};
use openrecord_recovery::{create_journal_file, create_recording_file, JournalHeader};
use openrecord_ui::service_sentence;

use super::*;

/// What the recovery started over `folder` says once it looked.
fn looked(recovery: &Arc<dyn StartupRecovery>) -> RecoveryStatus {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match recovery.status() {
            RecoveryStatus::NotScanned | RecoveryStatus::Scanning => {
                assert!(Instant::now() < deadline, "the scan did not end");
                std::thread::sleep(Duration::from_millis(1));
            }
            status => return status,
        }
    }
}

#[test]
fn a_recording_on_a_drive_that_is_not_connected_is_found_once_it_is() {
    let drive = std::env::temp_dir().join(format!("openrecord-crash-drive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&drive);
    let folder = drive.join("Recordings");
    let preferences: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    let launch = || start(Some(&folder), Vec::new(), Arc::default(), &preferences);

    // The default folder, never made: nothing was recorded, nothing is said.
    assert_eq!(
        looked(&launch()),
        RecoveryStatus::Scanned(RecoveryList::default())
    );

    // The folder the user chose, with its drive pulled out.
    preferences.save_recordings_folder(Some(&folder)).unwrap();
    let recovery = launch();
    let RecoveryStatus::ScanFailed { reason } = looked(&recovery) else {
        panic!("nothing was said of the missing folder");
    };
    assert!(reason.contains("connect its drive"), "{reason}");
    let french = service_sentence(&reason, "fr").expect("said in French");
    assert!(french.contains("branchez son disque"), "{french}");

    // Connected again, with what the crash left: Check again finds it.
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("take.mp4");
    let header = JournalHeader {
        session: 1,
        media: "take.mp4".to_owned(),
        container: "fmp4".to_owned(),
    };
    drop(create_recording_file(&path).unwrap());
    drop(create_journal_file(&path, &header).unwrap());
    recovery.scan().unwrap();
    let RecoveryStatus::Scanned(list) = recovery.status() else {
        panic!("the folder is back");
    };
    assert_eq!(list.recordings.len(), 1);
    assert_eq!(list.recordings[0].name, "take.mp4");
    let _ = std::fs::remove_dir_all(&drive);
}
