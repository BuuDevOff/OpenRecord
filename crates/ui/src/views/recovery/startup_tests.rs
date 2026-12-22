//! The recovery notice when the look at startup is turned off
//! (ADR-0249): it reads the status once, and never again on its own.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, TestAppContext};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{PreferencesStore, RecoveryPreferences};
use openrecord_application::ports::startup_recovery::{
    ConfirmedRemoval, RecordingKey, RecoveryActionError, RecoveryStatus, StartupRecovery,
};

use super::RecoveryView;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// A recovery port nothing scans, which counts the reads of its status.
#[derive(Default)]
struct Unscanned {
    reads: AtomicUsize,
}

impl StartupRecovery for Unscanned {
    fn status(&self) -> RecoveryStatus {
        self.reads.fetch_add(1, Ordering::SeqCst);
        RecoveryStatus::NotScanned
    }

    fn scan(&self) -> Result<(), RecoveryActionError> {
        unreachable!("nothing asks for a scan")
    }

    fn repair(&self, _: RecordingKey) -> Result<(), RecoveryActionError> {
        unreachable!("nothing to repair")
    }

    fn remove_original(&self, _: &ConfirmedRemoval) -> Result<(), RecoveryActionError> {
        unreachable!("nothing to remove")
    }

    fn keep_as_is(&self, _: RecordingKey) -> Result<(), RecoveryActionError> {
        unreachable!("nothing to keep")
    }
}

/// How many times the notice read the status in its first minute, with
/// the look at startup `on` or off.
fn reads(on: bool) -> usize {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_recovery_preferences(RecoveryPreferences { scan_at_start: on })
        .expect("kept in memory");
    let port = Arc::new(Unscanned::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        recovery: Arc::clone(&port) as Arc<dyn StartupRecovery>,
        preferences,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let _window = app.open_window(size(px(1200.0), px(800.0)), |_, cx| RecoveryView::new(cx));
    app.run_until_parked();
    for _ in 0..60 {
        app.executor().advance_clock(Duration::from_secs(1));
        app.run_until_parked();
    }
    port.reads.load(Ordering::SeqCst)
}

#[test]
fn the_notice_waits_for_the_startup_scan_only_when_one_is_coming() {
    assert!(reads(true) > 10, "read again until the scan is over");
    assert_eq!(reads(false), 1, "no scan is coming: nothing to wait for");
}
