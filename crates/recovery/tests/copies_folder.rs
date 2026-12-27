//! Repaired copies in the folder chosen for them (ADR-0344), on real
//! fragmented MP4 recordings written to disk.

mod support;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::recovery::{
    RecoveryError, RecoveryPort, RepairExtent, RepairOutput, SessionScan,
};
use openrecord_recovery::{FileRecovery, RecoveryConfig, SpaceProbe};
use support::{assert_same, fresh_dir, record, snapshot, End};

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

/// A folder holding `clip.mp4`, cut in its ninth fragment, with its
/// journal; and an empty folder for the copies.
fn folders(test: &str) -> (PathBuf, PathBuf) {
    let root = fresh_dir(test);
    let (recordings, copies) = (root.join("recordings"), root.join("copies"));
    fs::create_dir(&recordings).unwrap();
    fs::create_dir(&copies).unwrap();
    let recording = record("clip.mp4", 45, 15, End::Finalized);
    let cut = recording.moof(9).0 + 40;
    fs::write(recordings.join("clip.mp4"), &recording.media[..cut]).unwrap();
    fs::write(
        recordings.join("clip.mp4.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();
    (recordings, copies)
}

fn clip(recovery: &FileRecovery, recordings: &Path) -> SessionScan {
    let mut scan = recovery.scan(recordings, &[]).unwrap();
    assert_eq!(scan.sessions.len(), 1);
    scan.sessions.remove(0)
}

fn into(
    recovery: &FileRecovery,
    session: &SessionScan,
    folder: &Path,
) -> Result<RepairOutput, RecoveryError> {
    let (_canceller, cancel) = cancellation_pair();
    recovery.repair_into(session, RepairExtent::AllComplete, folder, &cancel)
}

#[test]
fn a_copy_in_another_folder_replaces_nothing_and_lets_the_original_go() {
    let (recordings, copies) = folders("copies_folder_repair");
    // A file of the user's under the first name a copy would take.
    fs::write(copies.join("clip.recovered.mp4"), b"the user's own").unwrap();
    let recovery = recovery();
    let session = clip(&recovery, &recordings);
    let before = snapshot(&recordings);

    let output = into(&recovery, &session, &copies).unwrap();
    assert_eq!(output.output, copies.join("clip.recovered-2.mp4"));
    assert_same(&before, &snapshot(&recordings));
    assert_eq!(
        fs::read(copies.join("clip.recovered.mp4")).unwrap(),
        b"the user's own"
    );
    let original = fs::read(recordings.join("clip.mp4")).unwrap();
    let copy = fs::read(&output.output).unwrap();
    assert!(!copy.is_empty() && original.starts_with(&copy));

    // Checked where it is, its check removes the original.
    let (_canceller, cancel) = cancellation_pair();
    let validation = recovery
        .validate(&session, &output.output, &cancel)
        .unwrap();
    assert!(validation.passed && validation.complete);
    recovery.discard(&session, &validation).unwrap();
    assert!(!recordings.join("clip.mp4").exists());
    assert_eq!(fs::read(&output.output).unwrap(), copy);
}

#[test]
fn a_copy_is_only_checked_elsewhere_where_this_recovery_put_or_found_it() {
    let (recordings, copies) = folders("copies_folder_found");
    let output = {
        let earlier = recovery();
        let session = clip(&earlier, &recordings);
        into(&earlier, &session, &copies).unwrap().output
    };
    // The next run of the app.
    let recovery = recovery();
    let session = clip(&recovery, &recordings);
    let (_canceller, cancel) = cancellation_pair();
    assert!(matches!(
        recovery.validate(&session, &output, &cancel),
        Err(RecoveryError::NotAnOutput { .. })
    ));
    assert_eq!(
        recovery.copies_in(&session, &copies),
        std::slice::from_ref(&output)
    );
    let validation = recovery.validate(&session, &output, &cancel).unwrap();
    assert!(validation.passed && validation.complete);
    // A file of that name that is not a copy of it fails its check.
    fs::write(&output, b"something else").unwrap();
    assert!(!recovery
        .validate(&session, &output, &cancel)
        .is_ok_and(|validation| validation.passed));
}

#[test]
fn a_folder_that_is_missing_is_refused_and_never_made() {
    let (recordings, copies) = folders("copies_folder_missing");
    fs::remove_dir(&copies).unwrap();
    let recovery = recovery();
    let session = clip(&recovery, &recordings);
    let before = snapshot(&recordings);
    let refused = into(&recovery, &session, &copies).unwrap_err();
    assert!(
        matches!(
            refused,
            RecoveryError::DirectoryUnreadable {
                kind: io::ErrorKind::NotFound,
                ..
            }
        ),
        "{refused:?}"
    );
    assert!(!copies.exists());
    assert_eq!(recovery.copies_in(&session, &copies), Vec::<PathBuf>::new());
    assert_same(&before, &snapshot(&recordings));
}

/// A volume with no room under one folder only.
#[derive(Debug)]
struct FullFolder(PathBuf);

impl SpaceProbe for FullFolder {
    fn available(&self, directory: &Path) -> io::Result<u64> {
        Ok(if directory == self.0 { 0 } else { u64::MAX })
    }
}

#[test]
fn a_full_folder_is_refused_and_keeps_nothing() {
    let (recordings, copies) = folders("copies_folder_full");
    let recovery = recovery().with_space_probe(Arc::new(FullFolder(copies.clone())));
    let session = clip(&recovery, &recordings);
    assert!(matches!(
        into(&recovery, &session, &copies),
        Err(RecoveryError::InsufficientSpace { .. })
    ));
    assert_eq!(fs::read_dir(&copies).unwrap().count(), 0);
}
