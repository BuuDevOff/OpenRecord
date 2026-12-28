//! The settings backup at startup (ADR-0159): the import or reset the
//! user scheduled in Settings > Advanced is applied before any store
//! opens a file in the settings folder, and the Settings backup section
//! is handed the archive over that folder. The copies of settings that a
//! crash during an export or an import left in the temporary folder are
//! removed too.
//!
//! Nothing here opens the credential store unless a reset of the
//! destinations is waiting: the store is asked for only to delete the
//! stream keys of the destinations being reset. Log lines name the kind
//! of outcome, never a path; the window says it too, with what to do.

use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::destinations::{CredentialStore, RemovedDestinations as _};
use openrecord_application::ports::settings_archive::SettingsFile;
use openrecord_application::stand_ins::UnavailableSettingsArchive;
use openrecord_storage::settings_archive::{PendingSettingsError, SecretsOf};
use openrecord_storage::{
    FileRemovedDestinations, FsSettingsArchive, OsCredentialStore, REMOVED_DESTINATIONS_FILE,
};
use openrecord_ui::{SettingsNews, UiServices};
use tracing::{error, info, warn};

use crate::notices;

/// `services` with the change waiting in the per-user settings folder
/// applied and the settings archive over that folder. Without a folder,
/// or in a debug session that keeps its settings in memory, nothing is
/// applied and the archive refuses every call, saying why.
pub(crate) fn applied(services: UiServices) -> UiServices {
    let in_memory = cfg!(debug_assertions)
        && super::DEBUG_UI_VARIABLES
            .iter()
            .any(|name| super::debug_variable_set(name));
    let dir = (!in_memory).then(openrecord_storage::config_dir).flatten();
    let system_store =
        |profile: &str| -> Arc<dyn CredentialStore> { Arc::new(OsCredentialStore::new(profile)) };
    applied_in(services, dir.as_deref(), &system_store)
}

/// `services` with the change waiting in `dir` applied, the stream keys
/// of reset destinations deleted from the store `secrets` gives, and the
/// archive over `dir`; with no folder, the unavailable archive.
pub(crate) fn applied_in(
    mut services: UiServices,
    dir: Option<&Path>,
    secrets: SecretsOf<'_>,
) -> UiServices {
    let Some(dir) = dir else {
        return UiServices {
            settings_archive: Arc::new(UnavailableSettingsArchive),
            ..services
        };
    };
    if let Some(news) = apply_pending(dir, secrets) {
        notices::tell_settings_change(&mut services, news);
    }
    let archive = FsSettingsArchive::new(dir);
    let removed = archive.clear_stale_checks();
    if removed > 0 {
        info!(
            removed,
            "copies of settings left by an unfinished check were removed"
        );
    }
    UiServices {
        settings_archive: Arc::new(archive),
        ..services
    }
}

/// Apply the change waiting in `dir`, if any, and return what the user is
/// told of it. Startup goes on whatever happens; the storage logs what was
/// applied.
fn apply_pending(dir: &Path, secrets: SecretsOf<'_>) -> Option<SettingsNews> {
    match openrecord_storage::apply_pending(dir, secrets) {
        Ok(Some(applied)) => {
            // The mixes to drop were in the routing just replaced.
            if applied.files.contains(&SettingsFile::AudioRouting) {
                let noted = FileRemovedDestinations::new(dir.join(REMOVED_DESTINATIONS_FILE));
                if let Err(error) = noted.save(&[]) {
                    warn!(%error, "the destinations removed before the settings change stay noted");
                }
            }
            Some(if applied.import {
                SettingsNews::Imported
            } else if applied.secrets_left > 0 {
                SettingsNews::ResetKeysLeft
            } else {
                SettingsNews::Reset
            })
        }
        Ok(None) => None,
        Err(PendingSettingsError::Corrupt { .. }) => {
            error!("the settings change waiting for this start was damaged and was set aside; nothing was applied");
            Some(SettingsNews::ChangeUnreadable)
        }
        Err(PendingSettingsError::Newer { found }) => {
            warn!(
                found,
                "the settings change waiting for this start was made by a newer Open Record; nothing was applied"
            );
            Some(SettingsNews::ChangeNewer)
        }
        Err(PendingSettingsError::Io(_)) => {
            warn!("the settings change waiting for this start could not be applied; it is tried again at the next start");
            Some(SettingsNews::ChangeWaits)
        }
    }
}

#[cfg(test)]
#[path = "settings_backup_tests.rs"]
mod tests;
