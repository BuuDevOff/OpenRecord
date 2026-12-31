//! Checking settings files with their own readers, without touching the
//! settings folder.
//!
//! Each file is written into a fresh scratch folder of its own and opened
//! there with the repository that reads it in the running app, migrations
//! and invariants included. A file that repository would set aside as
//! corrupt, refuse as newer or not read fails the check. The scratch
//! folder is removed afterwards; one a killed process left is removed at
//! the next start ([`clear_stale`]). The settings folder is
//! never read or written here: the live repositories hold claims on its
//! files, and a dry run must leave it as it was.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_device_settings::buffer_sizes::BufferSizeStore;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::settings_archive::{SettingsArchiveError, SettingsFile};
use tracing::warn;

use super::entries::{is_collection_key, is_companion, is_current_file, path_of, Entry};
use crate::atomic::{create_private_dir_all, parent_dir};
use crate::audio_buffers::{JsonBufferSizeStore, AUDIO_BUFFERS_FILE};
use crate::audio_routing::{AudioRoutingFileError, JsonAudioRoutingRepository};
use crate::automation::{JsonAutomationStore, AUTOMATION_FILE};
use crate::browser_switch::{read_switch, BROWSER_SWITCH_FILE};
use crate::destinations::{DestinationFileError, JsonDestinationRepository};
use crate::preferences::{JsonPreferencesStore, PreferencesFileError};
use crate::scenes::{JsonSceneFiles, JsonSceneRepository, SceneFileError};
use crate::source_recordings::{JsonSourceRecordings, SOURCE_RECORDINGS_FILE};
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

/// Start of a scratch folder's name; the process and a number follow.
const SCRATCH_PREFIX: &str = "openrecord-settings-check-";

/// Extension of the file held locked beside a folder in use.
const LOCK: &str = "lock";

/// A private folder under the system's temporary folder, removed when
/// dropped. A file beside it is locked for as long, so that
/// [`clear_stale`] tells one a killed process left from one in use.
struct Scratch {
    folder: PathBuf,
    /// Locked while the folder is in use.
    held: Option<File>,
}

impl Scratch {
    /// A new folder under `root`, created by this call (owner only on
    /// Unix). A name already taken, by an earlier process with the same
    /// id or by another user of a shared temporary folder, is skipped,
    /// never reused or removed.
    fn new(root: &Path) -> io::Result<Self> {
        let mut attempt = 1;
        loop {
            let folder = root.join(format!(
                "{SCRATCH_PREFIX}{}-{}",
                std::process::id(),
                SCRATCH_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            match Self::claim(folder) {
                Err(error)
                    if error.kind() == io::ErrorKind::AlreadyExists
                        && attempt < SCRATCH_ATTEMPTS =>
                {
                    attempt += 1;
                }
                claimed => return claimed,
            }
        }
    }

    /// Lock the file beside `folder`, then make the folder: neither may
    /// exist.
    fn claim(folder: PathBuf) -> io::Result<Self> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let lock = folder.with_extension(LOCK);
        let held = options.open(&lock)?;
        // Another Open Record that starts may be looking at the file just
        // made. Where files cannot be locked, it cannot remove it either.
        if matches!(held.try_lock(), Err(TryLockError::WouldBlock)) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        #[cfg(unix)]
        let builder = {
            let mut builder = fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        if let Err(error) = builder.create(&folder) {
            drop(held);
            let _ = fs::remove_file(lock);
            return Err(error);
        }
        Ok(Self {
            folder,
            held: Some(held),
        })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let removed = fs::remove_dir_all(&self.folder).is_ok();
        drop(self.held.take());
        // One that stays keeps its file, for `clear_stale`.
        if removed {
            let _ = fs::remove_file(self.folder.with_extension(LOCK));
        }
    }
}

/// Whether `name` is one [`Scratch::new`] gives a folder.
fn is_scratch_name(name: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    name.strip_prefix(SCRATCH_PREFIX)
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(process, count)| number(process) && number(count))
}

/// Remove the scratch folders under `root` that a process killed during a
/// check left, with the copies of settings in them: only names of exactly
/// their form, only real folders, and only those no process holds. Returns
/// how many were removed.
pub(super) fn clear_stale(root: &Path) -> u32 {
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name
            .to_str()
            .and_then(|name| name.strip_suffix(LOCK)?.strip_suffix('.'))
            .filter(|name| is_scratch_name(name))
        else {
            continue;
        };
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(file) = OpenOptions::new().write(true).open(entry.path()) else {
            continue;
        };
        if file.try_lock().is_err() {
            continue;
        }
        let folder = root.join(name);
        let gone = match fs::symlink_metadata(&folder) {
            Ok(found) if found.is_dir() => match fs::remove_dir_all(&folder) {
                Ok(()) => {
                    removed += 1;
                    true
                }
                Err(error) => {
                    warn!(kind = ?error.kind(), "an old settings check could not be removed");
                    false
                }
            },
            Ok(_) => false,
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        };
        drop(file);
        if gone {
            let _ = fs::remove_file(entry.path());
        }
    }
    removed
}

/// Whether the store of the companion `name` reads the file at `path`.
fn companion_reads(name: &str, path: &Path) -> bool {
    match name {
        STUDIO_STATE_FILE => {
            JsonStudioStateStore::open(path).is_ok_and(|opened| opened.unread.is_none())
        }
        SOURCE_RECORDINGS_FILE => {
            JsonSourceRecordings::open(path).is_ok_and(|opened| opened.unread.is_none())
        }
        AUDIO_BUFFERS_FILE => JsonBufferSizeStore::new(path).load().is_ok(),
        BROWSER_SWITCH_FILE => read_switch(path).is_some(),
        AUTOMATION_FILE => {
            JsonAutomationStore::open(path).is_ok_and(|opened| opened.unread.is_none())
        }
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
        let path = path_of(&scratch.folder, &entry.name);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn names(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// A folder under check holding `text`, as [`check_kind`] fills it.
    fn filled(root: &Path, text: &str) -> Scratch {
        let scratch = Scratch::new(root).unwrap();
        fs::write(scratch.folder.join("destinations.json"), text).unwrap();
        scratch
    }

    /// End `scratch` as a killed process does: the lock goes, the files
    /// stay.
    fn killed(mut scratch: Scratch) -> PathBuf {
        drop(scratch.held.take());
        let folder = scratch.folder.clone();
        std::mem::forget(scratch);
        folder
    }

    #[test]
    fn the_copies_of_a_killed_check_go_and_those_in_use_stay() {
        let root = TempDir::new("check-stale");
        let left = killed(filled(root.path(), "rtmp://host/app/pasted_key_123"));
        let used = filled(root.path(), "in use");
        assert!(left.join("destinations.json").exists());

        assert_eq!(clear_stale(root.path()), 1);
        assert!(!left.exists());
        assert!(!left.with_extension(LOCK).exists());
        assert!(used.folder.join("destinations.json").exists());
        assert_eq!(clear_stale(root.path()), 0);

        drop(used);
        assert_eq!(names(root.path()), Vec::<String>::new());
    }

    #[test]
    fn nothing_but_a_settings_check_is_ever_removed() {
        let root = TempDir::new("check-others");
        assert_eq!(clear_stale(&root.path().join("missing")), 0);
        for name in [
            "openrecord-settings-check-1",
            "openrecord-settings-check-1-x",
            "openrecord-settings-check--2",
            "openrecord-settings-check-1-2-3",
            "other-1-2",
        ] {
            fs::create_dir(root.path().join(name)).unwrap();
            fs::write(root.path().join(format!("{name}.lock")), b"").unwrap();
        }
        // No lock file beside it: who made it is not known.
        fs::create_dir(root.path().join("openrecord-settings-check-1-2")).unwrap();
        // A file where the folder would be is not a check's.
        fs::write(root.path().join("openrecord-settings-check-1-3"), b"").unwrap();
        fs::write(root.path().join("openrecord-settings-check-1-3.lock"), b"").unwrap();
        let before = names(root.path());
        assert_eq!(clear_stale(root.path()), 0);
        assert_eq!(names(root.path()), before);
    }
}
