//! The look for unfinished recordings at startup follows the switch of
//! Settings > Recovery (ADR-0249).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{PreferencesStore, RecoveryPreferences};
use openrecord_application::ports::recovery::{
    Discarded, RecoveryError, RecoveryPort, RecoveryScan, RepairExtent, RepairOutput, SessionScan,
    Validation,
};
use openrecord_application::ports::startup_recovery::{RecoveryList, RecoveryStatus};

use super::{start, start_over, OutputsInUse};

/// A recovery port that finds nothing and counts its scans.
#[derive(Default)]
struct Port {
    scans: AtomicUsize,
}

impl RecoveryPort for Port {
    fn scan(&self, directory: &Path, _: &[PathBuf]) -> Result<RecoveryScan, RecoveryError> {
        self.scans.fetch_add(1, Ordering::SeqCst);
        Ok(RecoveryScan {
            directory: directory.to_owned(),
            ..RecoveryScan::default()
        })
    }

    fn repair(
        &self,
        _: &SessionScan,
        _: RepairExtent,
        _: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        unreachable!("nothing to repair")
    }

    fn validate(
        &self,
        _: &SessionScan,
        _: &Path,
        _: &CancellationToken,
    ) -> Result<Validation, RecoveryError> {
        unreachable!("nothing to validate")
    }

    fn discard(&self, _: &SessionScan, _: &Validation) -> Result<Discarded, RecoveryError> {
        unreachable!("nothing is removed")
    }
}

/// Preferences with the switch set to `on`.
fn switched(on: bool) -> InMemoryPreferencesStore {
    let preferences = InMemoryPreferencesStore::default();
    preferences
        .save_recovery_preferences(RecoveryPreferences { scan_at_start: on })
        .unwrap();
    preferences
}

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from("Videos/Open Record"))
}

#[test]
fn turned_off_nothing_is_scanned_until_the_user_asks() {
    let port = Arc::new(Port::default());
    let (recovery, scan) = start_over(
        Arc::clone(&port) as _,
        folder(),
        Arc::new(OutputsInUse::default()),
        &switched(false),
    );
    // No thread was started, so nothing can change the status later.
    assert!(scan.is_none());
    assert_eq!(recovery.status(), RecoveryStatus::NotScanned);
    assert_eq!(port.scans.load(Ordering::SeqCst), 0);
    // Scan now of the page still looks.
    recovery.scan().unwrap();
    assert_eq!(port.scans.load(Ordering::SeqCst), 1);
    assert_eq!(
        recovery.status(),
        RecoveryStatus::Scanned(RecoveryList::default())
    );
}

#[test]
fn turned_on_or_never_chosen_the_folder_is_scanned_at_startup() {
    for preferences in [switched(true), InMemoryPreferencesStore::default()] {
        let port = Arc::new(Port::default());
        let (recovery, scan) = start_over(
            Arc::clone(&port) as _,
            folder(),
            Arc::new(OutputsInUse::default()),
            &preferences,
        );
        scan.expect("a scan was started").join().unwrap();
        assert_eq!(port.scans.load(Ordering::SeqCst), 1);
        assert_eq!(
            recovery.status(),
            RecoveryStatus::Scanned(RecoveryList::default())
        );
    }
}

#[test]
fn the_app_s_own_recovery_honours_the_switch() {
    let directory = std::env::temp_dir().join(format!(
        "openrecord-startup-scan-off-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let recovery = start(
        Some(&directory),
        Arc::new(OutputsInUse::default()),
        &switched(false),
    );
    assert_eq!(recovery.status(), RecoveryStatus::NotScanned);
    recovery.scan().unwrap();
    assert_eq!(
        recovery.status(),
        RecoveryStatus::Scanned(RecoveryList::default())
    );
    std::fs::remove_dir_all(&directory).unwrap();
}
