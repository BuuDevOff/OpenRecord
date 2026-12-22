//! Applying the pending request at startup, before any repository opens.
//!
//! Each file replaced or reset is first moved to a free
//! `<file>.import-<unix seconds>[-n]` or `<file>.reset-<unix seconds>[-n]`
//! beside it: that copy is the backup, never deleted by Open Record. Then
//! an import writes its files atomically, a reset leaves the folder empty
//! of that kind so the defaults apply. The file kept with a kind goes
//! aside with it even when the import brings none: the saved studio mode
//! names scenes by collection key and scene identifier (ADR-0273), which
//! other scene collections use again, and the audio buffer sizes name
//! inputs the same way (ADR-0285). Only the upload settings stay when an
//! imported destination list comes without any. The request file is
//! removed last, so a start cut short part way applies it again at the next start, which
//! ends in the same files.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository,
};
use openrecord_application::ports::live::upload::RELAY_CREDENTIAL;
use openrecord_application::ports::settings_archive::SettingsFile;
use openrecord_domain::ids::DestinationId;
use thiserror::Error;
use tracing::{info, warn};

use super::entries::{companion_in, names_in, path_of, read_capped, Entry, MAX_FILE_BYTES};
use super::format::{decode_pending, Pending, PendingProblem, MAX_PENDING_BYTES};
use super::pairing::unpaired;
use super::PENDING_SETTINGS_FILE;
use crate::atomic::{
    create_private_dir_all, parent_dir, sibling, sync_dir_best_effort, write_atomic,
};
use crate::browser_switch::BROWSER_SWITCH_FILE;
use crate::claim::{set_aside, unix_seconds};
use crate::destinations::{read_list, under_new_profile, JsonDestinationRepository};
use crate::paths::DESTINATIONS_FILE;
use crate::upload_settings::{relay_url, UPLOAD_SETTINGS_FILE};

/// The credential store of a destination list, from its profile
/// identifier. The composition root passes the system store's.
pub type SecretsOf<'a> = &'a dyn Fn(&str) -> Arc<dyn CredentialStore>;

/// What [`apply_pending`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedSettings {
    /// Whether it was an import (else a reset).
    pub import: bool,
    /// The kinds of settings replaced or reset.
    pub files: Vec<SettingsFile>,
    /// Where the files it replaced were moved, beside them.
    pub copies: Vec<PathBuf>,
    /// Secrets of reset destinations that could not be deleted from the
    /// credential store.
    pub secrets_left: usize,
}

/// Why the pending request was not applied. Startup goes on either way.
#[derive(Debug, Error)]
pub enum PendingSettingsError {
    /// The request was not one this build wrote; it was moved aside and
    /// nothing was applied.
    #[error("the pending settings request was damaged and was moved aside; nothing was applied")]
    Corrupt {
        /// Where it went.
        moved_to: Option<PathBuf>,
    },
    /// The request was made by a newer Open Record; it was left as it was
    /// and nothing was applied.
    #[error("the pending settings request was made by a newer Open Record (version {found}); nothing was applied")]
    Newer {
        /// Its version.
        found: u64,
    },
    /// A file could not be moved, written or removed. What was done stays
    /// done; the request stays and is applied again at the next start.
    #[error("the pending settings request could not be applied: {0}")]
    Io(#[source] io::Error),
}

/// Apply the request waiting in `config_dir`, if any. Call it at startup
/// before any repository opens a file there. `secrets` gives the
/// credential store of a destination list being reset or replaced, so that
/// its secrets are deleted first (ADR-0063): all of them for a reset,
/// those an imported destination must not be paired with for an import.
pub fn apply_pending(
    config_dir: &Path,
    secrets: SecretsOf<'_>,
) -> Result<Option<AppliedSettings>, PendingSettingsError> {
    let path = config_dir.join(PENDING_SETTINGS_FILE);
    let Some(bytes) = read_capped(&path, MAX_PENDING_BYTES).map_err(PendingSettingsError::Io)?
    else {
        return Ok(None);
    };
    let pending = match decode_pending(&bytes) {
        Ok(pending) => pending,
        Err(PendingProblem::Newer(found)) => return Err(PendingSettingsError::Newer { found }),
        Err(PendingProblem::Corrupt) => {
            let moved_to = set_aside(&path, unix_seconds()).ok();
            return Err(PendingSettingsError::Corrupt { moved_to });
        }
    };
    let seconds = unix_seconds();
    let applied = match pending {
        Pending::Import(entries) => import(config_dir, &entries, secrets, seconds),
        Pending::Reset(files) => reset(config_dir, &files, secrets, seconds),
    }
    .map_err(PendingSettingsError::Io)?;
    match fs::remove_file(&path) {
        Ok(()) => sync_dir_best_effort(config_dir),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(PendingSettingsError::Io(error)),
    }
    info!(
        import = applied.import,
        kinds = applied.files.len(),
        copies = applied.copies.len(),
        "pending settings applied"
    );
    Ok(Some(applied))
}

fn import(
    dir: &Path,
    entries: &[Entry],
    secrets: SecretsOf<'_>,
    seconds: u64,
) -> io::Result<AppliedSettings> {
    let mut by_kind: BTreeMap<SettingsFile, Vec<&Entry>> = BTreeMap::new();
    for entry in entries {
        if let Some(kind) = super::entries::kind_of(&entry.name) {
            by_kind.entry(kind).or_default().push(entry);
        }
    }
    let mut copies = Vec::new();
    for (kind, entries) in &by_kind {
        let named = |name: &str| entries.iter().copied().find(|entry| entry.name == name);
        let upload = named(UPLOAD_SETTINGS_FILE);
        let keys_apart = match named(DESTINATIONS_FILE) {
            Some(list) => {
                let channels = part_secrets(dir, list, secrets)?;
                channels & part_relay(dir, list, upload, secrets)?
            }
            None => true,
        };
        // What does not name what the import replaces stays when the
        // archive says nothing of it: the relay, and browser sources the
        // user turned off.
        let companion = match kind {
            SettingsFile::Destinations => upload.is_some(),
            SettingsFile::Preferences => named(BROWSER_SWITCH_FILE).is_some(),
            _ => true,
        };
        copies.extend(move_aside_all(dir, *kind, companion, "import", seconds)?);
        for entry in entries {
            let path = path_of(dir, &entry.name);
            create_private_dir_all(parent_dir(&path))?;
            if keys_apart || entry.name != DESTINATIONS_FILE {
                write_atomic(&path, entry.text.as_bytes())?;
            } else {
                write_atomic(&path, &under_new_profile(entry.text.as_bytes())?)?;
            }
        }
    }
    Ok(AppliedSettings {
        import: true,
        files: by_kind.into_keys().collect(),
        copies,
        secrets_left: 0,
    })
}

fn reset(
    dir: &Path,
    files: &[SettingsFile],
    secrets: SecretsOf<'_>,
    seconds: u64,
) -> io::Result<AppliedSettings> {
    let mut copies = Vec::new();
    let mut secrets_left = 0;
    for &kind in files {
        if kind == SettingsFile::Destinations {
            // The relay goes with the channels it forwards to (ADR-0179):
            // its key here, its URL and the entered upload below.
            secrets_left += forget_secrets(&dir.join(DESTINATIONS_FILE), secrets);
        }
        copies.extend(move_aside_all(dir, kind, true, "reset", seconds)?);
    }
    if secrets_left > 0 {
        warn!(
            count = secrets_left,
            "some secrets of the reset destinations stay in the credential store"
        );
    }
    Ok(AppliedSettings {
        import: false,
        files: files.to_vec(),
        copies,
        secrets_left,
    })
}

/// Delete the secrets the destination list `imported` must not find: those
/// saved in `dir` for a destination it changes or does not hold. Whether
/// they are all gone.
fn part_secrets(dir: &Path, imported: &Entry, secrets: SecretsOf<'_>) -> io::Result<bool> {
    let Some(saved) = read_capped(&dir.join(DESTINATIONS_FILE), MAX_FILE_BYTES)? else {
        return Ok(true);
    };
    let Some(unpaired) = unpaired(&saved, imported.text.as_bytes()) else {
        return Ok(true);
    };
    if unpaired.ids.is_empty() {
        return Ok(true);
    }
    let left = delete_secrets(secrets(&unpaired.profile).as_ref(), &unpaired.ids);
    if left > 0 {
        warn!(
            count = left,
            "some secrets of the replaced destinations stay in the credential store; \
             the imported destinations use none of the saved ones"
        );
    }
    Ok(left == 0)
}

/// Delete the relay's key saved with the destination list of `dir` when
/// the settings `upload` imported with `list` name another relay: an
/// archive is a file anyone can edit, and must not send a saved key to a
/// server of its own. Whether no such key is left.
fn part_relay(
    dir: &Path,
    list: &Entry,
    upload: Option<&Entry>,
    secrets: SecretsOf<'_>,
) -> io::Result<bool> {
    let Some(upload) = upload else {
        // The saved relay stays, with its key.
        return Ok(true);
    };
    let saved = read_capped(&dir.join(DESTINATIONS_FILE), MAX_FILE_BYTES)?;
    let profile = |bytes: &[u8]| read_list(bytes).map(|(profile, _)| profile);
    let Some(profile) = saved
        .and_then(|saved| profile(&saved))
        .filter(|saved| profile(list.text.as_bytes()).as_ref() == Some(saved))
    else {
        // The keys of two profiles never meet.
        return Ok(true);
    };
    let here = read_capped(&dir.join(UPLOAD_SETTINGS_FILE), MAX_FILE_BYTES)?;
    if here.and_then(|bytes| relay_url(&bytes)) == relay_url(upload.text.as_bytes()) {
        return Ok(true);
    }
    let gone = secrets(&profile).delete(RELAY_CREDENTIAL).is_ok();
    if !gone {
        warn!("the saved relay's key stays in the credential store; the imported settings do not use it");
    }
    Ok(gone)
}

/// Delete every secret of the destinations `ids` from `store`; the number
/// that could not be deleted.
fn delete_secrets(store: &dyn CredentialStore, ids: &[DestinationId]) -> usize {
    ids.iter()
        .flat_map(|&destination| {
            CredentialKind::ALL.map(|kind| CredentialKey { destination, kind })
        })
        .filter(|&key| store.delete(key).is_err())
        .count()
}

/// Delete every secret of the destinations listed in `path` from their
/// credential store, and the relay's key kept beside them (ADR-0179); the
/// number that could not be deleted. A list that cannot be read has no
/// secrets this build can name.
fn forget_secrets(path: &Path, secrets: SecretsOf<'_>) -> usize {
    let Ok(opened) = JsonDestinationRepository::open(path) else {
        return 0;
    };
    if opened.set_aside.is_some() {
        return 0;
    }
    let repository = opened.repository;
    let Ok(destinations) = repository.list() else {
        return 0;
    };
    let store = secrets(repository.profile_id());
    let ids: Vec<DestinationId> = destinations.iter().map(|d| d.id).collect();
    let mut left = delete_secrets(store.as_ref(), &ids);
    if store.delete(RELAY_CREDENTIAL).is_err() {
        left += 1;
    }
    left
}

/// Move every file of `kind` in `dir`, and with `companion` the file kept
/// with them, to a free `.<label>-<seconds>[-n]` name beside it; the names
/// they went to.
fn move_aside_all(
    dir: &Path,
    kind: SettingsFile,
    companion: bool,
    label: &str,
    seconds: u64,
) -> io::Result<Vec<PathBuf>> {
    let mut moved = Vec::new();
    if companion {
        if let Some(name) = companion_in(dir, kind)? {
            moved.push(move_aside(&dir.join(name), label, seconds)?);
        }
    }
    for name in names_in(dir, kind)? {
        moved.push(move_aside(&path_of(dir, &name), label, seconds)?);
    }
    Ok(moved)
}

/// Move `path` to a free `<file>.<label>-<seconds>[-n]` beside it.
fn move_aside(path: &Path, label: &str, seconds: u64) -> io::Result<PathBuf> {
    let base = format!(".{label}-{seconds}");
    for attempt in 0..1000_u32 {
        let suffix = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}-{attempt}")
        };
        let candidate = sibling(path, &suffix);
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // `rename` replaces a file on Windows, hence the check.
                fs::rename(path, &candidate)?;
                sync_dir_best_effort(parent_dir(path));
                return Ok(candidate);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name to keep the settings file aside",
    ))
}
