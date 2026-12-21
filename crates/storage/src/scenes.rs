//! The user's scene collection in a JSON file (ADR-0026).
//!
//! [`JsonSceneRepository`] implements the application's
//! [`SceneCollectionRepository`] port over one file, normally
//! [`crate::paths::SCENES_FILE`] in [`crate::paths::config_dir`]. It
//! follows the destination list of ADR-0014:
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen under
//!   one lock. What [`SceneCollectionRepository::load`] returns is what the
//!   file holds: memory changes only after the disk did.
//! - **Opening** creates nothing: a missing file means nothing is saved,
//!   and the file and its directory are created by the first save.
//! - **A corrupt file** (not JSON, not a scene collection, or a collection
//!   that breaks an invariant) is moved aside to `scenes.json.corrupt-<unix
//!   seconds>` (with `-1`, `-2`... if that name is taken) and nothing is
//!   loaded; the caller is told where the file went. If it cannot be
//!   moved, opening fails, so it is never overwritten.
//! - **A newer format**, or **a file larger than 16 MiB** (which this build
//!   never writes, so it may come from a newer one), makes opening fail and
//!   leaves the file untouched.
//! - **An older format** is migrated in memory when it is opened, and the
//!   original is copied to `scenes.json.v<version>` (never replacing a
//!   file) just before the first save overwrites it. If the copy fails, the
//!   save fails.
//! - **One instance per file** in a process: opening a path that is already
//!   open fails. Two processes writing the same file are not coordinated;
//!   the last writer wins.
//!
//! [`JsonSceneFiles`] implements the [`SceneCollectionFiles`] port, for
//! import and export, in the same format: it reads a file the user picked
//! as untrusted and never changes it.
//!
//! [`JsonSceneLibrary`] implements the [`SceneCollectionLibrary`] port:
//! several collections in one directory, one file each in the same
//! format, and the key of the one to open next (ADR-0129).
//!
//! The collection holds image paths and capture labels such as window
//! titles, so no error message of this module contains a path or anything
//! read from a file; callers log the path of the file they opened.
//!
//! Saving syncs the disk, so call the ports from a background executor,
//! never from the UI thread.
//!
//! [`SceneCollectionFiles`]: openrecord_application::ports::scenes::SceneCollectionFiles
//! [`SceneCollectionLibrary`]: openrecord_application::ports::scenes::SceneCollectionLibrary

mod files;
mod library;
mod schema;

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scenes::{SceneCollectionRepository, SceneDocument};
use openrecord_domain::scene::SceneError;
use thiserror::Error;
use tracing::info;

use crate::atomic::{create_private_dir_all, parent_dir, sibling, write_atomic, write_new};
use crate::claim::{set_aside, unix_seconds, PathClaim};
pub use files::JsonSceneFiles;
pub use library::{JsonSceneLibrary, CURRENT_FILE};
use schema::{DecodeError, Decoded, EncodeError, MAX_FILE_BYTES};

/// Parses a scene file: [`schema::decode`], or a test's own.
type Decoder = fn(&[u8]) -> Result<Decoded, DecodeError>;

/// Largest scene file read or written, in bytes (16 MiB).
pub const MAX_SCENE_FILE_BYTES: u64 = MAX_FILE_BYTES;

/// Why a scene file could not be opened, read or written.
///
/// Messages never contain a path or anything read from the file, so they
/// can be logged and shown as they are.
#[derive(Debug, Error)]
pub enum SceneFileError {
    /// The file or its directory could not be read or written.
    #[error("cannot access the scene file: {0}")]
    Io(#[source] io::Error),
    /// The file was written by a newer version of Open Record.
    #[error(
        "the scene file was written by a newer Open Record (format version {found}; this build reads version {supported})"
    )]
    NewerSchema {
        /// Format version found in the file.
        found: u64,
        /// Format version this build reads.
        supported: u64,
    },
    /// The file is not a valid scene collection and could not be moved
    /// aside.
    #[error("the scene file is not valid and could not be moved aside: {0}")]
    Corrupt(#[source] io::Error),
    /// The file is already open in this process.
    #[error("the scene file is already open in this process")]
    AlreadyOpen,
    /// The file is larger than [`MAX_SCENE_FILE_BYTES`].
    #[error("the scene file is larger than {} MiB", .limit / (1024 * 1024))]
    TooLarge {
        /// The largest size read, in bytes.
        limit: u64,
    },
    /// The collection would be larger than [`MAX_SCENE_FILE_BYTES`] once
    /// written, so it is not written: this build could not read it back.
    #[error("the scene collection is larger than {} MiB once saved, so it was not saved", .limit / (1024 * 1024))]
    TooLargeToWrite {
        /// The largest size written, in bytes.
        limit: u64,
    },
    /// The collection could not be encoded.
    #[error("the scene collection could not be encoded")]
    Encode,
    /// The file is not an Open Record scene file.
    #[error("the file is not an Open Record scene file")]
    NotSceneFile,
    /// The file is a scene file this build cannot use: a field is missing
    /// or malformed, or the collection breaks an invariant.
    #[error("the file is not a valid scene collection{}", problem_suffix(.0.as_ref()))]
    Invalid(Option<SceneError>),
}

/// `: <problem>`, or nothing. A [`SceneError`] message never contains user
/// content.
fn problem_suffix(problem: Option<&SceneError>) -> String {
    problem.map_or_else(String::new, |problem| format!(": {problem}"))
}

impl From<EncodeError> for SceneFileError {
    fn from(error: EncodeError) -> Self {
        match error {
            EncodeError::TooLarge => Self::TooLargeToWrite {
                limit: MAX_FILE_BYTES,
            },
            EncodeError::Failed => Self::Encode,
        }
    }
}

fn adapter(error: &SceneFileError) -> ApplicationError {
    ApplicationError::Adapter(error.to_string())
}

/// Result of [`JsonSceneRepository::open`].
#[derive(Debug)]
pub struct OpenedScenes {
    /// The repository.
    pub repository: JsonSceneRepository,
    /// Where a corrupt file was moved, if the file was corrupt. Nothing is
    /// loaded then.
    pub set_aside: Option<PathBuf>,
    /// The format version of an older file that was migrated. The original
    /// is copied to `<file>.v<version>` before the first save.
    pub migrated_from: Option<u64>,
}

/// The original bytes of a migrated file, kept until the first save.
struct Backup {
    version: u64,
    bytes: Vec<u8>,
}

struct Stored {
    document: Option<SceneDocument>,
    backup: Option<Backup>,
}

/// The user's scene collection, kept in a JSON file.
pub struct JsonSceneRepository {
    path: PathBuf,
    stored: Mutex<Stored>,
    _claim: PathClaim,
}

impl fmt::Debug for JsonSceneRepository {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The collection is left out: it holds image paths and window
        // titles.
        f.debug_struct("JsonSceneRepository")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl JsonSceneRepository {
    /// Open the scene collection at `path`. See the module documentation
    /// for what happens to a missing, corrupt, older or newer file.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedScenes, SceneFileError> {
        Self::open_with(path.as_ref(), schema::decode)
    }

    /// [`JsonSceneRepository::open`] with another decoder: tests pass one
    /// with their own migration table.
    fn open_with(path: &Path, decode: Decoder) -> Result<OpenedScenes, SceneFileError> {
        let path = std::path::absolute(path).map_err(SceneFileError::Io)?;
        let claim = PathClaim::acquire(&path).map_err(|_| SceneFileError::AlreadyOpen)?;
        let mut stored = Stored {
            document: None,
            backup: None,
        };
        let mut aside = None;
        let mut migrated_from = None;
        if let Some(bytes) = read_capped(&path).map_err(SceneFileError::Io)? {
            match decode(&bytes) {
                Ok(decoded) => {
                    stored.document = Some(decoded.document);
                    migrated_from = decoded.migrated_from;
                    stored.backup = decoded
                        .migrated_from
                        .map(|version| Backup { version, bytes });
                }
                Err(DecodeError::Newer(found)) => {
                    return Err(SceneFileError::NewerSchema {
                        found,
                        supported: schema::VERSION,
                    })
                }
                Err(DecodeError::TooLarge) => {
                    return Err(SceneFileError::TooLarge {
                        limit: MAX_FILE_BYTES,
                    })
                }
                Err(DecodeError::NotSceneFile | DecodeError::Invalid(_)) => {
                    aside =
                        Some(set_aside(&path, unix_seconds()).map_err(SceneFileError::Corrupt)?);
                }
            }
        }
        Ok(OpenedScenes {
            repository: Self {
                path,
                stored: Mutex::new(stored),
                _claim: claim,
            },
            set_aside: aside,
            migrated_from,
        })
    }

    /// The file, as an absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> MutexGuard<'_, Stored> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left it consistent with the file.
        self.stored.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write `document` to the file: what
    /// [`SceneCollectionRepository::save`] does, with this module's error.
    pub fn write(&self, document: &SceneDocument) -> Result<(), SceneFileError> {
        let bytes = schema::encode(document)?;
        let mut stored = self.lock();
        create_private_dir_all(parent_dir(&self.path)).map_err(SceneFileError::Io)?;
        if let Some(backup) = &stored.backup {
            let kept = write_backup(&self.path, backup).map_err(SceneFileError::Io)?;
            info!(
                from_version = backup.version,
                backup = %kept.file_name().map_or_default(|name| name.to_string_lossy()),
                "the scene file was migrated; its original was kept"
            );
            stored.backup = None;
        }
        write_atomic(&self.path, &bytes).map_err(SceneFileError::Io)?;
        stored.document = Some(document.clone());
        Ok(())
    }
}

impl SceneCollectionRepository for JsonSceneRepository {
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        Ok(self.lock().document.clone())
    }

    fn save(&self, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.write(document).map_err(|error| adapter(&error))
    }
}

/// Copy the original of a migrated file to a free `<file>.v<version>[-n]`
/// name next to `path`, never replacing a file, and return that name.
fn write_backup(path: &Path, backup: &Backup) -> io::Result<PathBuf> {
    let base = format!(".v{}", backup.version);
    for attempt in 0..1000_u32 {
        let candidate = if attempt == 0 {
            sibling(path, &base)
        } else {
            sibling(path, &format!("{base}-{attempt}"))
        };
        match write_new(&candidate, &backup.bytes) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name to keep the original of the migrated file",
    ))
}

/// The bytes of `path`, at most [`MAX_FILE_BYTES`] + 1 of them so that a
/// larger file is seen without being read whole; `None` when it does not
/// exist.
fn read_capped(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod tests;
