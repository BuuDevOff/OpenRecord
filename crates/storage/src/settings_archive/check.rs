//! Checking settings files with their own readers, without touching the
//! settings folder.
//!
//! Each file is written into a fresh scratch folder of its own and opened
//! there with the repository that reads it in the running app, migrations
//! and invariants included. A file that repository would set aside as
//! corrupt, refuse as newer or not read fails the check. The scratch
//! folder is removed afterwards, whatever happened. The settings folder is
//! never read or written here: the live repositories hold claims on its
//! files, and a dry run must leave it as it was.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_device_settings::buffer_sizes::BufferSizeStore;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::settings_archive::{SettingsArchiveError, SettingsFile};

use super::entries::{is_collection_key, is_companion, is_current_file, path_of, Entry};
use crate::atomic::{create_private_dir_all, parent_dir};
use crate::audio_buffers::{JsonBufferSizeStore, AUDIO_BUFFERS_FILE};
use crate::audio_routing::{AudioRoutingFileError, JsonAudioRoutingRepository};
use crate::browser_switch::{read_switch, BROWSER_SWITCH_FILE};
use crate::destinations::{DestinationFileError, JsonDestinationRepository};
use crate::preferences::{JsonPreferencesStore, PreferencesFileError};
use crate::scenes::{JsonSceneFiles, JsonSceneRepository, SceneFileError};
use crate::studio_state::{JsonStudioStateStore, STUDIO_STATE_FILE};
use crate::upload_settings::{JsonUploadSettingsStore, UPLOAD_SETTINGS_FILE};
use crate::workspace::{JsonWorkspaceStore, Unread};

/// Makes scratch folder names unique within the process.
static SCRATCH_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Largest `current` file of a scene collection folder, in bytes, as the
/// scene library reads it.
const MAX_CURRENT_BYTES: usize = 256;

/// Names tried before giving up on a scratch folder.
const SCRATCH_ATTEMPTS: u32 = 64;

/// A private folder under the system's temporary folder, removed when
/// dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// A new folder under `root`, created by this call (owner only on
    /// Unix). A name already taken, by an earlier process with the same
    /// id or by another user of a shared temporary folder, is skipped,
    /// never reused or removed.
    fn new(root: &Path) -> io::Result<Self> {
        #[cfg(unix)]
        let builder = {
            let mut builder = fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        let mut attempt = 1;
        loop {
            let path = root.join(format!(
                "openrecord-settings-check-{}-{}",
                std::process::id(),
                SCRATCH_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && attempt < SCRATCH_ATTEMPTS =>
                {
                    attempt += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Whether the store of the companion `name` reads the file at `path`.
fn companion_reads(name: &str, path: &Path) -> bool {
    match name {
        STUDIO_STATE_FILE => {
            JsonStudioStateStore::open(path).is_ok_and(|opened| opened.unread.is_none())
        }
        AUDIO_BUFFERS_FILE => JsonBufferSizeStore::new(path).load().is_ok(),
        BROWSER_SWITCH_FILE => read_switch(path).is_some(),
        UPLOAD_SETTINGS_FILE => {
            JsonUploadSettingsStore::open(path).is_ok_and(|opened| opened.unread.is_none())
        }
        _ => false,
    }
}

/// Check the files of `kind` with their own reader, in a scratch folder
/// under `scratch_root`. Returns the number of destinations they hold
/// (zero for the other kinds).
pub(super) fn check_kind(
    kind: SettingsFile,
    entries: &[Entry],
    scratch_root: &Path,
) -> Result<usize, SettingsArchiveError> {
    let scratch = Scratch::new(scratch_root).map_err(|_| SettingsArchiveError::Unwritable)?;
    let mut paths = Vec::with_capacity(entries.len());
    for entry in entries {
        let path = path_of(&scratch.0, &entry.name);
        create_private_dir_all(parent_dir(&path))
            .and_then(|()| fs::write(&path, entry.text.as_bytes()))
            .map_err(|_| SettingsArchiveError::Unwritable)?;
        paths.push((entry, path));
    }
    let damaged = SettingsArchiveError::DamagedFile(kind);
    let newer = SettingsArchiveError::NewerFile(kind);
    let mut destinations = 0;
    for (entry, path) in &paths {
        if is_companion(&entry.name) {
            if !companion_reads(&entry.name, path) {
                return Err(damaged);
            }
            continue;
        }
        match kind {
            SettingsFile::Preferences => match JsonPreferencesStore::open(path) {
                Ok(opened) if opened.set_aside.is_none() => {}
                Err(PreferencesFileError::NewerSchema { .. }) => return Err(newer),
                Ok(_) | Err(_) => return Err(damaged),
            },
            SettingsFile::Workspace => match JsonWorkspaceStore::open(path) {
                Ok(opened) => match opened.unread {
                    None => {}
                    Some(Unread::OtherVersion(_)) => {
                        return Err(SettingsArchiveError::UnsupportedFile(kind))
                    }
                    Some(Unread::Corrupt | Unread::Inaccessible) => return Err(damaged),
                },
                Err(_) => return Err(damaged),
            },
            SettingsFile::Scenes => match JsonSceneRepository::open(path) {
                Ok(opened) if opened.set_aside.is_none() => {}
                Err(SceneFileError::NewerSchema { .. }) => return Err(newer),
                Ok(_) | Err(_) => return Err(damaged),
            },
            SettingsFile::SceneCollections if is_current_file(&entry.name) => {
                let key = entry.text.trim();
                if entry.text.len() > MAX_CURRENT_BYTES || !is_collection_key(key) {
                    return Err(damaged);
                }
            }
            SettingsFile::SceneCollections => match JsonSceneFiles::new().read_file(path) {
                Ok(_) => {}
                Err(SceneFileError::NewerSchema { .. }) => return Err(newer),
                Err(_) => return Err(damaged),
            },
            SettingsFile::AudioRouting => match JsonAudioRoutingRepository::open(path) {
                Ok(opened) if opened.set_aside.is_none() => {}
                Err(AudioRoutingFileError::NewerSchema { .. }) => return Err(newer),
                Ok(_) | Err(_) => return Err(damaged),
            },
            SettingsFile::Destinations => match JsonDestinationRepository::open(path) {
                Ok(opened) if opened.set_aside.is_none() => {
                    destinations += opened.repository.list().map_err(|_| damaged.clone())?.len();
                }
                Err(DestinationFileError::NewerSchema { .. }) => return Err(newer),
                Ok(_) | Err(_) => return Err(damaged),
            },
        }
    }
    Ok(destinations)
}
