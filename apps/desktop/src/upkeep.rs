//! The files Open Record writes besides recordings (ADR-0344), wired to
//! Settings > Recovery and Settings > Privacy.
//!
//! - [`copies_folder`] and [`reserve_size`] read the folder of repaired
//!   copies and the size of the emergency reserve from the preferences as
//!   each repair and each recording starts, so a change applies to the
//!   next one.
//! - [`compose`] hands the pages their ports. The crash logs and the
//!   update installers older than the user chose are removed when the
//!   choice is saved and as the run ends ([`SweepAtExit`]); a start reads
//!   and removes nothing.

use std::path::PathBuf;
use std::sync::Arc;

use openrecord_application::ports::own_files::OwnFileStore;
use openrecord_application::ports::preferences::{reserve_bytes_of, PreferencesStore};
use openrecord_application::services::copies_folder::CopiesFolderService;
use openrecord_application::services::own_files::OwnFilesService;
use openrecord_application::services::recorder_space::ReserveSource;
use openrecord_application::services::startup_recovery::CopiesFolderSource;
use openrecord_storage::{FsFolderCheck, FsVolumeSpace};
use openrecord_telemetry::CrashLogFolder;
use openrecord_ui::{UiServices, UpkeepServices};
use openrecord_updates::KeptInstallers;
use tracing::warn;

use crate::lifecycle::FirstSteps;

/// The folder updates are downloaded to.
#[must_use]
pub fn update_folder() -> PathBuf {
    std::env::temp_dir().join("OpenRecord-update")
}

/// The folder `preferences` keep for repaired copies; next to each
/// recording when none is kept or it cannot be read.
#[must_use]
pub fn copies_folder(preferences: Arc<dyn PreferencesStore>) -> CopiesFolderSource {
    Arc::new(move || {
        preferences.repaired_copies_folder().unwrap_or_else(|_| {
            warn!("the folder of repaired copies could not be read; copying next to the recording");
            None
        })
    })
}

/// The size `preferences` keep for the emergency reserve; the default when
/// none is kept or it cannot be read.
#[must_use]
pub fn reserve_size(preferences: Arc<dyn PreferencesStore>) -> ReserveSource {
    Arc::new(move || {
        let kept = preferences.emergency_reserve_mib().unwrap_or_else(|_| {
            warn!("the size of the emergency reserve could not be read; using the default");
            None
        });
        reserve_bytes_of(kept)
    })
}

/// Hand `services` the two ports, for the run that began with `first`.
/// Reads nothing. What is returned removes the old files when it is
/// dropped, at the end of the run.
pub fn compose(services: &mut UiServices, first: &FirstSteps) -> SweepAtExit {
    compose_over(services, first.crash_log_folder(), update_folder())
}

/// [`compose`] over the preferences `services` already have, the crash
/// logs of this run (`None` when it writes none) and the update
/// installers left in `updates`.
fn compose_over(
    services: &mut UiServices,
    crash_logs: Option<CrashLogFolder>,
    updates: PathBuf,
) -> SweepAtExit {
    let folder = crash_logs.as_ref().map(|logs| logs.dir().to_path_buf());
    let mut stores: Vec<Arc<dyn OwnFileStore>> = Vec::new();
    if let Some(logs) = crash_logs {
        stores.push(Arc::new(logs));
    }
    stores.push(Arc::new(KeptInstallers::new(updates)));
    let preferences = &services.preferences;
    let own_files = Arc::new(OwnFilesService::new(
        Arc::clone(preferences),
        stores,
        folder,
    ));
    services.upkeep = UpkeepServices {
        copies: Arc::new(CopiesFolderService::new(
            Arc::clone(preferences),
            Arc::new(FsFolderCheck),
            Arc::new(FsVolumeSpace),
        )),
        own_files: Arc::clone(&own_files) as _,
    };
    SweepAtExit(own_files)
}

/// Removes Open Record's own old files when dropped, if the user asked
/// for that.
#[derive(Debug)]
pub struct SweepAtExit(Arc<OwnFilesService>);

impl Drop for SweepAtExit {
    fn drop(&mut self) {
        self.0.sweep();
    }
}

#[cfg(test)]
#[path = "upkeep_tests.rs"]
mod tests;
