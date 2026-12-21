//! Several scene collections in one directory (ADR-0129).
//!
//! [`JsonSceneLibrary`] implements the application's
//! [`SceneCollectionLibrary`] port. Each collection is one file in the
//! format of [`super::JsonSceneRepository`], named after its key:
//! `collection-000001.json`, `collection-000002.json`…; the key of the
//! collection to open at the next start is in a file named
//! [`CURRENT_FILE`].
//!
//! - **Keys** are `collection-` and six or more digits, handed out above
//!   every key in use. Any other key is refused before a path is built
//!   from it, and a `current` file naming one is read as naming none, so
//!   a tampered file cannot point outside the directory.
//! - **Reading** treats every file as untrusted, as
//!   [`super::JsonSceneFiles`] does: at most 16 MiB, the format, the
//!   version and every invariant are checked. A file that fails is listed
//!   without a name and is never moved, renamed or written, so a newer
//!   build's file survives an older one. An older format is migrated in
//!   memory; its original is copied to `<file>.v<version>` (never
//!   replacing a file) just before the first save overwrites it.
//! - **Writes** are atomic (temporary file, sync, rename) and serialised
//!   by one lock. Creating a collection never replaces a file.
//! - **Deleting** renames the file to `<file>.deleted-<unix seconds>`
//!   (with `-1`, `-2`… if taken): it leaves the list but can be restored
//!   by hand.
//! - **Opening** creates nothing; the directory is created by the first
//!   write. One instance per directory in a process.
//!
//! No error message holds a path or anything read from a file.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scenes::{
    CollectionKey, CollectionSummary, SceneCollectionLibrary, SceneDocument,
};

use super::schema::{self, DecodeError, MAX_FILE_BYTES};
use super::{adapter, read_capped, write_backup, Backup, Decoder, SceneFileError};
use crate::atomic::{
    create_private_dir_all, sibling, sync_dir_best_effort, write_atomic, write_new,
};
use crate::claim::{unix_seconds, PathClaim};

/// The file holding the key of the collection to open at the next start.
pub const CURRENT_FILE: &str = "current";

/// The start of every key, and of every collection file name.
const KEY_PREFIX: &str = "collection-";

/// The extension of collection files.
const EXTENSION: &str = "json";

/// Fewest digits of a key; more are used past 999 999.
const KEY_DIGITS: usize = 6;

/// Longest key read or accepted.
const MAX_KEY_CHARS: usize = 32;

/// Largest `current` file read, in bytes.
const MAX_CURRENT_BYTES: u64 = 256;

/// The number of `key` if it is a key this adapter hands out.
fn key_number(key: &str) -> Option<u64> {
    let digits = key.strip_prefix(KEY_PREFIX)?;
    let valid = key.len() <= MAX_KEY_CHARS
        && digits.len() >= KEY_DIGITS
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    if valid {
        digits.parse().ok()
    } else {
        None
    }
}

fn key_of(number: u64) -> CollectionKey {
    CollectionKey::new(format!("{KEY_PREFIX}{number:0KEY_DIGITS$}"))
}

fn invalid_key() -> SceneFileError {
    SceneFileError::Io(io::Error::new(
        io::ErrorKind::InvalidInput,
        "not a scene collection key",
    ))
}

fn unknown_key() -> SceneFileError {
    SceneFileError::Io(io::Error::new(
        io::ErrorKind::NotFound,
        "no scene collection has this key",
    ))
}

/// The error of a file `decode` refused.
fn refused(error: DecodeError) -> SceneFileError {
    match error {
        DecodeError::TooLarge => SceneFileError::TooLarge {
            limit: MAX_FILE_BYTES,
        },
        DecodeError::NotSceneFile => SceneFileError::NotSceneFile,
        DecodeError::Newer(found) => SceneFileError::NewerSchema {
            found,
            supported: schema::VERSION,
        },
        DecodeError::Invalid(problem) => SceneFileError::Invalid(problem),
    }
}

/// Several scene collections, one file each, in a directory.
pub struct JsonSceneLibrary {
    dir: PathBuf,
    decode: Decoder,
    /// Serialises writes, and holds the originals of migrated files until
    /// their first save.
    backups: Mutex<HashMap<CollectionKey, Backup>>,
    _claim: PathClaim,
}

impl fmt::Debug for JsonSceneLibrary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonSceneLibrary")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl JsonSceneLibrary {
    /// The library in `dir`, which need not exist yet. Fails when it is
    /// already open in this process.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, SceneFileError> {
        Self::open_with(dir.as_ref(), schema::decode)
    }

    /// [`JsonSceneLibrary::open`] with another decoder: tests pass one
    /// with their own migration table.
    fn open_with(dir: &Path, decode: Decoder) -> Result<Self, SceneFileError> {
        let dir = std::path::absolute(dir).map_err(SceneFileError::Io)?;
        let claim = PathClaim::acquire(&dir).map_err(|_| SceneFileError::AlreadyOpen)?;
        Ok(Self {
            dir,
            decode,
            backups: Mutex::new(HashMap::new()),
            _claim: claim,
        })
    }

    /// The directory, as an absolute path.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<CollectionKey, Backup>> {
        // Memory changes only after a successful write.
        self.backups.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn file_of(&self, key: &CollectionKey) -> Result<PathBuf, SceneFileError> {
        key_number(key.as_str()).ok_or_else(invalid_key)?;
        Ok(self.dir.join(format!("{}.{EXTENSION}", key.as_str())))
    }

    /// The keys of every collection file, in key order.
    fn keys(&self) -> Result<Vec<(u64, CollectionKey)>, SceneFileError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(SceneFileError::Io(error)),
        };
        let mut keys = Vec::new();
        for entry in entries {
            let entry = entry.map_err(SceneFileError::Io)?;
            let name = entry.file_name();
            let Some(stem) = name
                .to_str()
                .and_then(|name| name.strip_suffix(&format!(".{EXTENSION}")))
            else {
                continue;
            };
            let Some(number) = key_number(stem) else {
                continue;
            };
            if entry.file_type().map_err(SceneFileError::Io)?.is_file() {
                keys.push((number, CollectionKey::new(stem)));
            }
        }
        keys.sort();
        Ok(keys)
    }

    /// Read the collection `key`: what [`SceneCollectionLibrary::load`]
    /// does, with this module's error.
    pub fn read(&self, key: &CollectionKey) -> Result<SceneDocument, SceneFileError> {
        let path = self.file_of(key)?;
        let bytes = read_capped(&path)
            .map_err(SceneFileError::Io)?
            .ok_or_else(unknown_key)?;
        let decoded = (self.decode)(&bytes).map_err(refused)?;
        if let Some(version) = decoded.migrated_from {
            self.lock()
                .entry(key.clone())
                .or_insert(Backup { version, bytes });
        }
        Ok(decoded.document)
    }

    /// Replace the collection `key`: what [`SceneCollectionLibrary::save`]
    /// does, with this module's error. The collection must exist.
    pub fn write(
        &self,
        key: &CollectionKey,
        document: &SceneDocument,
    ) -> Result<(), SceneFileError> {
        let path = self.file_of(key)?;
        let bytes = schema::encode(document)?;
        let mut backups = self.lock();
        if !path.is_file() {
            return Err(unknown_key());
        }
        if let Some(backup) = backups.get(key) {
            write_backup(&path, backup).map_err(SceneFileError::Io)?;
            backups.remove(key);
        }
        write_atomic(&path, &bytes).map_err(SceneFileError::Io)
    }

    /// Store `document` under a new key: what
    /// [`SceneCollectionLibrary::create`] does, with this module's error.
    pub fn add(&self, document: &SceneDocument) -> Result<CollectionKey, SceneFileError> {
        let bytes = schema::encode(document)?;
        let _backups = self.lock();
        create_private_dir_all(&self.dir).map_err(SceneFileError::Io)?;
        let mut number = self
            .keys()?
            .last()
            .map_or(1, |(number, _)| number.saturating_add(1));
        for _ in 0..1000_u32 {
            let key = key_of(number);
            match write_new(&self.file_of(&key)?, &bytes) {
                Ok(()) => return Ok(key),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    number = number.saturating_add(1);
                }
                Err(error) => return Err(SceneFileError::Io(error)),
            }
        }
        Err(SceneFileError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free scene collection key",
        )))
    }

    /// Move the collection `key` aside: what
    /// [`SceneCollectionLibrary::delete`] does, with this module's error.
    /// Returns where the file went.
    pub fn remove(&self, key: &CollectionKey) -> Result<PathBuf, SceneFileError> {
        let path = self.file_of(key)?;
        let mut backups = self.lock();
        if !path.is_file() {
            return Err(unknown_key());
        }
        let aside = move_aside(&path, &format!(".deleted-{}", unix_seconds()))
            .map_err(SceneFileError::Io)?;
        backups.remove(key);
        Ok(aside)
    }

    /// The key in [`CURRENT_FILE`], or `None` when the file is missing or
    /// does not hold a key.
    pub fn read_current(&self) -> Result<Option<CollectionKey>, SceneFileError> {
        let file = match File::open(self.dir.join(CURRENT_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(SceneFileError::Io(error)),
        };
        let mut bytes = Vec::new();
        file.take(MAX_CURRENT_BYTES)
            .read_to_end(&mut bytes)
            .map_err(SceneFileError::Io)?;
        let key = std::str::from_utf8(&bytes)
            .ok()
            .map(str::trim)
            .filter(|key| key_number(key).is_some());
        Ok(key.map(CollectionKey::new))
    }

    /// Write `key` to [`CURRENT_FILE`]; the collection must exist.
    pub fn write_current(&self, key: &CollectionKey) -> Result<(), SceneFileError> {
        let path = self.file_of(key)?;
        let _backups = self.lock();
        if !path.is_file() {
            return Err(unknown_key());
        }
        write_atomic(&self.dir.join(CURRENT_FILE), key.as_str().as_bytes())
            .map_err(SceneFileError::Io)
    }

    /// Bring the single collection file of ADR-0026 into an empty
    /// library: when the library has no collection file and `legacy` holds
    /// a readable collection, store a copy as a new collection, record it
    /// as current and return its key. `legacy` itself is never changed. A
    /// missing `legacy`, or a library that already has a collection
    /// (readable or not), gives `None`; an unreadable `legacy` gives its
    /// error and is left as it is.
    pub fn adopt(&self, legacy: &Path) -> Result<Option<CollectionKey>, SceneFileError> {
        if !self.keys()?.is_empty() {
            return Ok(None);
        }
        let Some(bytes) = read_capped(legacy).map_err(SceneFileError::Io)? else {
            return Ok(None);
        };
        let document = (self.decode)(&bytes).map_err(refused)?.document;
        let key = self.add(&document)?;
        self.write_current(&key)?;
        Ok(Some(key))
    }
}

/// Rename `path` to the first free `<path><suffix>[-n]`, never replacing
/// a file, and return the new name.
fn move_aside(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    for attempt in 0..1000_u32 {
        let candidate = if attempt == 0 {
            sibling(path, suffix)
        } else {
            sibling(path, &format!("{suffix}-{attempt}"))
        };
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // `rename` replaces an existing file on Windows, hence the
                // check above.
                fs::rename(path, &candidate)?;
                if let Some(dir) = path.parent() {
                    sync_dir_best_effort(dir);
                }
                return Ok(candidate);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name to move the scene collection aside",
    ))
}

impl SceneCollectionLibrary for JsonSceneLibrary {
    fn list(&self) -> Result<Vec<CollectionSummary>, ApplicationError> {
        let keys = self.keys().map_err(|error| adapter(&error))?;
        Ok(keys
            .into_iter()
            .map(|(_, key)| {
                let name = self
                    .read(&key)
                    .ok()
                    .map(|document| document.collection.name().to_owned());
                CollectionSummary { key, name }
            })
            .collect())
    }

    fn load(&self, key: &CollectionKey) -> Result<SceneDocument, ApplicationError> {
        self.read(key).map_err(|error| adapter(&error))
    }

    fn save(&self, key: &CollectionKey, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.write(key, document).map_err(|error| adapter(&error))
    }

    fn create(&self, document: &SceneDocument) -> Result<CollectionKey, ApplicationError> {
        self.add(document).map_err(|error| adapter(&error))
    }

    fn delete(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        self.remove(key).map(drop).map_err(|error| adapter(&error))
    }

    fn current(&self) -> Result<Option<CollectionKey>, ApplicationError> {
        self.read_current().map_err(|error| adapter(&error))
    }

    fn set_current(&self, key: &CollectionKey) -> Result<(), ApplicationError> {
        self.write_current(key).map_err(|error| adapter(&error))
    }
}

#[cfg(test)]
mod tests;
