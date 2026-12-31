//! The look for unfinished recordings at startup follows the switch of
//! Settings > Recovery (ADR-0249).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{
    DiskSpaceLimits, PreferencesStore, RecoveryPreferences,
};
use openrecord_application::ports::recovery::{
    Discarded, RecoveryError, RecoveryPort, RecoveryScan, RepairExtent, RepairOutput, SessionScan,
    Validation,
};
use openrecord_application::ports::startup_recovery::{RecoveryList, RecoveryStatus};
use openrecord_recovery::SpaceProbe;

use super::{start, start_over, OutputsInUse, RepairSpace};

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
fn switched(on: bool) -> Arc<dyn PreferencesStore> {
    let preferences = InMemoryPreferencesStore::default();
    preferences
        .save_recovery_preferences(RecoveryPreferences { scan_at_start: on })
        .unwrap();
    Arc::new(preferences)
}

fn folder() -> PathBuf {
    PathBuf::from("Videos/Open Record")
}

#[test]
fn turned_off_nothing_is_scanned_until_the_user_asks() {
    let port = Arc::new(Port::default());
    let (recovery, scan) = start_over(
        Arc::clone(&port) as _,
        (Some(folder()), Vec::new()),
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
    let never_chosen: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    for preferences in [switched(true), never_chosen] {
        let port = Arc::new(Port::default());
        let (recovery, scan) = start_over(
            Arc::clone(&port) as _,
            (Some(folder()), Vec::new()),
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
fn a_repair_leaves_the_stop_level_of_the_settings_free() {
    const GIB: u64 = 1 << 30;
    let preferences: Arc<dyn PreferencesStore> = Arc::new(InMemoryPreferencesStore::default());
    let space = RepairSpace(Arc::clone(&preferences));
    assert_eq!(space.keep_free(), GIB, "the default stop level");
    // Raised in Settings after the start: the next repair follows it.
    preferences
        .save_disk_space_limits(Some(DiskSpaceLimits {
            warn_below_gib: 30,
            stop_below_gib: 20,
        }))
        .unwrap();
    assert_eq!(space.keep_free(), 20 * GIB);
}

#[test]
fn the_app_s_own_recovery_honours_the_switch() {
    let directory = std::env::temp_dir().join(format!(
        "openrecord-startup-scan-off-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let preferences = switched(false);
    let recovery = start(
        Some(&directory),
        Vec::new(),
        Arc::new(OutputsInUse::default()),
        &preferences,
    );
    assert_eq!(recovery.status(), RecoveryStatus::NotScanned);
    recovery.scan().unwrap();
    assert_eq!(
        recovery.status(),
        RecoveryStatus::Scanned(RecoveryList::default())
    );
    std::fs::remove_dir_all(&directory).unwrap();
}
