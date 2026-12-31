//! Export, import and reset of the settings (ADR-0063, ADR-0159,
//! `TASK.md` 3.4).
//!
//! [`FsSettingsArchive`] implements the application's [`SettingsArchive`]
//! port over the settings folder ([`crate::paths::config_dir`]).
//!
//! - **What is in an archive**: `preferences.json`, `workspace.json`,
//!   `scenes.json`, the `scene-collections` folder, `audio-routing.json`
//!   and `destinations.json`, with the file kept beside the first and the
//!   last three when there is one (`browser-sources.json`, `studio.json`
//!   and `automation.json`, `audio-buffers.json`, `upload.json`),
//!   each byte for byte. Never a secret: stream
//!   keys, sign-in tokens and SRT passphrases are in the credential store,
//!   and `destinations.json` holds none (ADR-0014). Never the plugin trust
//!   store or the plugin state (ADR-0064), copies left by migrations,
//!   resets or imports, or anything outside the settings folder.
//! - **Export** checks each kind with its own reader and leaves out one
//!   this build cannot read, saying so. The archive replaces the file the
//!   user named atomically; a target inside the settings folder is
//!   refused.
//! - **Import** reads the archive as untrusted (at most 64 MiB, its format
//!   and version, then every file through its own reader in a scratch
//!   folder), as a dry run that writes nothing to the settings folder.
//!   Scheduling it checks it again and copies it into
//!   [`PENDING_SETTINGS_FILE`]. A saved secret serves an imported
//!   destination only when that destination is saved here as it is: the
//!   secrets of one the import changes or drops are deleted.
//! - **Reset** writes the kinds to reset into the same request.
//! - **The request is applied** by [`apply_pending`], which the
//!   composition root calls before any repository opens.
//!
//! Every call reads or writes the disk: call it from a background thread.
//! No error message and no log line holds a path or anything read from a
//! file.

mod apply;
mod check;
mod entries;
mod format;
mod pairing;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::ports::settings_archive::{
    ExportReport, ImportPreview, ImportedFile, PendingSettings, Scheduled, SettingsArchive,
    SettingsArchiveError, SettingsFile,
};

pub use apply::{apply_pending, AppliedSettings, PendingSettingsError, SecretsOf};

use self::check::{check_kind, clear_stale};
use self::entries::{gather, is_companion, kind_of, present, read_capped, Entry, MAX_FILE_BYTES};
use self::format::{
    decode_archive, decode_pending, encode_archive, encode_pending, version_of, Pending,
    PendingProblem, MAX_ARCHIVE_BYTES, MAX_PENDING_BYTES,
};
use crate::atomic::{create_private_dir_all, write_atomic};
use crate::paths::DESTINATIONS_FILE;

/// The request applied at the next start, in the settings folder.
pub const PENDING_SETTINGS_FILE: &str = "pending-settings.json";

/// Export, import and reset over one settings folder.
#[derive(Debug)]
pub struct FsSettingsArchive {
    dir: PathBuf,
    scratch_root: PathBuf,
    /// One call at a time: a schedule and a cancel never interleave.
    lock: Mutex<()>,
}

impl FsSettingsArchive {
    /// The archive of the settings folder `config_dir`. Imports are
    /// checked in the system's temporary folder.
    #[must_use]
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self::with_scratch(config_dir, std::env::temp_dir())
    }

    /// [`FsSettingsArchive::new`], checking imports under `scratch_root`.
    #[must_use]
    pub fn with_scratch(config_dir: impl Into<PathBuf>, scratch_root: impl Into<PathBuf>) -> Self {
        Self {
            dir: config_dir.into(),
            scratch_root: scratch_root.into(),
            lock: Mutex::new(()),
        }
    }

    /// Remove, at startup, the copies of settings a process killed while
    /// it checked an export or an import left in the temporary folder.
    /// Returns how many checks were removed.
    pub fn clear_stale_checks(&self) -> u32 {
        clear_stale(&self.scratch_root)
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `to` is inside the settings folder, where an archive could
    /// replace a settings file.
    fn inside_settings(&self, to: &Path) -> bool {
        let parent = to.parent().filter(|parent| !parent.as_os_str().is_empty());
        let Some(parent) = parent else {
            return false;
        };
        match (fs::canonicalize(parent), fs::canonicalize(&self.dir)) {
            (Ok(parent), Ok(dir)) => parent.starts_with(dir),
            _ => false,
        }
    }

    /// Read and check the archive at `from`: its entries and what
    /// importing them would do.
    fn load(&self, from: &Path) -> Result<(Vec<Entry>, ImportPreview), SettingsArchiveError> {
        let bytes = read_capped(from, MAX_ARCHIVE_BYTES)
            .map_err(|_| SettingsArchiveError::Unreadable)?
            .ok_or(SettingsArchiveError::Unreadable)?;
        let entries = decode_archive(&bytes)?;
        let mut by_kind: BTreeMap<SettingsFile, Vec<Entry>> = BTreeMap::new();
        for entry in &entries {
            if let Some(kind) = kind_of(&entry.name) {
                by_kind.entry(kind).or_default().push(entry.clone());
            }
        }
        let mut destinations = 0;
        for (kind, entries) in &by_kind {
            destinations += check_kind(*kind, entries, &self.scratch_root)?;
        }
        let saved = present(&self.dir).map_err(|_| SettingsArchiveError::SettingsUnreadable)?;
        let preview = ImportPreview {
            version: version_of(entries.iter().map(|entry| entry.name.as_str())),
            files: by_kind
                .keys()
                .map(|&file| ImportedFile {
                    file,
                    replaces: saved.contains(&file),
                })
                .collect(),
            kept: SettingsFile::ALL
                .into_iter()
                .filter(|file| !by_kind.contains_key(file))
                .collect(),
            destinations,
            keys_deleted: self.keys_deleted(by_kind.get(&SettingsFile::Destinations))?,
        };
        Ok((entries, preview))
    }

    /// How many destinations saved now lose their secrets to the import of
    /// `imported`.
    fn keys_deleted(&self, imported: Option<&Vec<Entry>>) -> Result<usize, SettingsArchiveError> {
        let imported =
            imported.and_then(|files| files.iter().find(|entry| entry.name == DESTINATIONS_FILE));
        let Some(imported) = imported else {
            return Ok(0);
        };
        let saved = read_capped(&self.dir.join(DESTINATIONS_FILE), MAX_FILE_BYTES)
            .map_err(|_| SettingsArchiveError::SettingsUnreadable)?;
        Ok(saved
            .and_then(|saved| pairing::unpaired(&saved, imported.text.as_bytes()))
            .map_or(0, |unpaired| unpaired.replaced))
    }

    fn write_pending(&self, pending: &Pending) -> Result<(), SettingsArchiveError> {
        create_private_dir_all(&self.dir)
            .and_then(|()| {
                write_atomic(
                    &self.dir.join(PENDING_SETTINGS_FILE),
                    &encode_pending(pending),
                )
            })
            .map_err(|_| SettingsArchiveError::Unwritable)
    }
}

impl SettingsArchive for FsSettingsArchive {
    fn export(&self, to: &Path) -> Result<ExportReport, SettingsArchiveError> {
        let _guard = self.lock();
        if self.inside_settings(to) {
            return Err(SettingsArchiveError::InsideSettingsFolder);
        }
        let mut gathered =
            gather(&self.dir).map_err(|_| SettingsArchiveError::SettingsUnreadable)?;
        // The app starts without a companion it cannot read, so one leaves
        // its kind whole.
        for (&kind, entries) in &mut gathered.entries {
            entries.retain(|entry| {
                !is_companion(&entry.name)
                    || check_kind(kind, std::slice::from_ref(entry), &self.scratch_root).is_ok()
            });
        }
        let mut report = ExportReport::default();
        let mut included = Vec::new();
        for kind in SettingsFile::ALL {
            if gathered.unreadable.contains(&kind) {
                report.left_out.push(kind);
                continue;
            }
            let Some(entries) = gathered.entries.get(&kind) else {
                continue;
            };
            match check_kind(kind, entries, &self.scratch_root) {
                Ok(destinations) => {
                    report.files.push(kind);
                    report.destinations += destinations;
                    included.extend(entries.iter());
                }
                Err(SettingsArchiveError::Unwritable) => {
                    return Err(SettingsArchiveError::Unwritable)
                }
                Err(_) => report.left_out.push(kind),
            }
        }
        if report.files.is_empty() {
            return Err(SettingsArchiveError::NothingToExport);
        }
        let bytes = encode_archive(included);
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_ARCHIVE_BYTES {
            // Never write an archive this build would refuse to read.
            return Err(SettingsArchiveError::Unwritable);
        }
        write_atomic(to, &bytes).map_err(|_| SettingsArchiveError::Unwritable)?;
        Ok(report)
    }

    fn check_import(&self, from: &Path) -> Result<ImportPreview, SettingsArchiveError> {
        let _guard = self.lock();
        self.load(from).map(|(_, preview)| preview)
    }

    fn schedule(&self, request: &PendingSettings) -> Result<(), SettingsArchiveError> {
        let _guard = self.lock();
        let pending = match request {
            PendingSettings::Import { from } => Pending::Import(self.load(from)?.0),
            PendingSettings::Reset(files) => {
                let mut files = files.clone();
                files.sort();
                files.dedup();
                if files.is_empty() {
                    return Err(SettingsArchiveError::Empty);
                }
                Pending::Reset(files)
            }
        };
        self.write_pending(&pending)
    }

    fn scheduled(&self) -> Result<Option<Scheduled>, SettingsArchiveError> {
        let _guard = self.lock();
        let bytes = read_capped(&self.dir.join(PENDING_SETTINGS_FILE), MAX_PENDING_BYTES)
            .map_err(|_| SettingsArchiveError::SettingsUnreadable)?;
        let Some(bytes) = bytes else {
            return Ok(None);
        };
        match decode_pending(&bytes) {
            Ok(Pending::Import(entries)) => {
                let mut files: Vec<SettingsFile> = entries
                    .iter()
                    .filter_map(|entry| kind_of(&entry.name))
                    .collect();
                files.sort();
                files.dedup();
                Ok(Some(Scheduled::Import(files)))
            }
            Ok(Pending::Reset(files)) => Ok(Some(Scheduled::Reset(files))),
            Err(PendingProblem::Newer(found)) => Err(SettingsArchiveError::NewerArchive {
                found,
                supported: format::PENDING_VERSION,
            }),
            Err(PendingProblem::Corrupt) => Err(SettingsArchiveError::Damaged),
        }
    }

    fn cancel(&self) -> Result<(), SettingsArchiveError> {
        let _guard = self.lock();
        match fs::remove_file(self.dir.join(PENDING_SETTINGS_FILE)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(SettingsArchiveError::Unwritable),
        }
    }
}
