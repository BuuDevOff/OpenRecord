//! The rules of Advanced Automation (ADR-0466), in a JSON file, normally
//! [`AUTOMATION_FILE`] in [`crate::paths::config_dir`], and the files of
//! rules the user gives to someone.
//!
//! - **Writes** are atomic (temporary file, sync, rename).
//! - **Opening** reads the file once and creates nothing. A corrupt file or
//!   one of a newer version is not read: there are no rules then, the
//!   caller is told why, and the first save keeps a copy of it beside the
//!   file (`crate::original`).
//! - **A file someone else wrote** is read the same way, its size bounded
//!   first, and every rule is checked by the domain.
//!
//! The file holds what the user chose: names of programs, scenes, items and
//! sounds. No error and no log line holds any of it, nor a path.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.automation",
//!   "version": 1,
//!   "on": true,
//!   "next_id": 2,
//!   "variables": [{ "name": "score", "value": "0" }],
//!   "rules": [{
//!     "id": 1,
//!     "name": "Game in front",
//!     "group": "Games",
//!     "enabled": true,
//!     "at_start": false,
//!     "cooldown_ms": 0,
//!     "collection": "collection-000001",
//!     "when": { "join": "all", "of": [
//!       { "type": "program_in_front", "program": "doom", "title": "",
//!         "negated": false, "for_ms": 1000 },
//!       { "type": "group", "join": "any", "of": [] }
//!     ] },
//!     "then": [
//!       { "type": "pick_scene", "canvases": "both", "scene": { "id": 3, "name": "Game" } },
//!       { "type": "wait", "ms": 500 }
//!     ],
//!     "else": []
//!   }]
//! }
//! ```
//!
//! What a rule does not say is off, empty or 0. A kind of check or step this
//! build does not know makes the file unreadable: a change that adds one
//! must raise `version`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::automation::{AutomationStore, RulesFileError, RulesFiles};
use openrecord_domain::automation::Automation;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::original::Original;

mod format;
#[cfg(test)]
mod tests;

/// The file's name in the per-user config directory.
pub const AUTOMATION_FILE: &str = "automation.json";

/// The largest file read. A hundred full rules are smaller.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Why an existing file was not read. It stays as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// It could not be read from the disk.
    Inaccessible,
    /// It is not a file of rules, or one that does not validate.
    Corrupt,
    /// A newer version wrote it.
    Newer(u64),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inaccessible => f.write_str("the file could not be read"),
            Self::Corrupt => f.write_str("the file is not a valid file of rules"),
            Self::Newer(version) => write!(f, "the file is in format version {version}"),
        }
    }
}

/// Result of [`JsonAutomationStore::open`].
#[derive(Debug)]
pub struct OpenedAutomation {
    /// The store.
    pub store: JsonAutomationStore,
    /// The rules, or none.
    pub rules: Automation,
    /// Why an existing file was not read.
    pub unread: Option<Unread>,
}

/// The rules kept in a JSON file.
pub struct JsonAutomationStore {
    path: PathBuf,
    original: Original,
}

impl fmt::Debug for JsonAutomationStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonAutomationStore")
            .finish_non_exhaustive()
    }
}

impl JsonAutomationStore {
    /// Open the file at `path`; see the module for one that is missing or
    /// cannot be read.
    ///
    /// # Errors
    ///
    /// When the path cannot be made absolute.
    pub fn open(path: impl AsRef<Path>) -> io::Result<OpenedAutomation> {
        let path = std::path::absolute(path.as_ref())?;
        let (original, rules, unread) = match read(&path) {
            Ok((bytes, rules)) => (Original::read(&bytes), rules, None),
            Err(None) => (Original::none(), Automation::default(), None),
            Err(Some(unread)) => {
                let version = match unread {
                    Unread::Newer(version) => Some(version),
                    Unread::Inaccessible | Unread::Corrupt => None,
                };
                let original = Original::unread(version);
                (original, Automation::default(), Some(unread))
            }
        };
        Ok(OpenedAutomation {
            store: Self { path, original },
            rules,
            unread,
        })
    }
}

impl AutomationStore for JsonAutomationStore {
    fn save(&self, automation: &Automation) -> Result<(), ApplicationError> {
        let write = || -> io::Result<()> {
            let bytes = format::encode(automation)?;
            create_private_dir_all(parent_dir(&self.path))?;
            self.original.keep_before(&self.path, &bytes)?;
            write_atomic(&self.path, &bytes)
        };
        write().map_err(|error| {
            ApplicationError::Adapter(format!("cannot write the rules ({})", error.kind()))
        })
    }
}

/// The bytes and the rules of the file at `path`, `None` when there is no
/// file.
fn read(path: &Path) -> Result<(Vec<u8>, Automation), Option<Unread>> {
    use io::Read as _;
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(None),
        Err(_) => return Err(Some(Unread::Inaccessible)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Some(Unread::Inaccessible))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        return Err(Some(Unread::Corrupt));
    }
    let rules = format::decode(&bytes).map_err(Some)?;
    Ok((bytes, rules))
}

/// The files of rules the user exports and imports, in the format of
/// [`AUTOMATION_FILE`].
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonRulesFiles;

impl RulesFiles for JsonRulesFiles {
    fn write(&self, to: &Path, rules: &Automation) -> Result<(), RulesFileError> {
        format::encode(rules)
            .and_then(|bytes| write_atomic(to, &bytes))
            .map_err(|_| RulesFileError::Unwritable)
    }

    fn read(&self, from: &Path) -> Result<Automation, RulesFileError> {
        match read(from) {
            Ok((_, rules)) => Ok(rules),
            Err(Some(Unread::Newer(_))) => Err(RulesFileError::Newer),
            Err(Some(Unread::Corrupt)) => Err(RulesFileError::NotRules),
            Err(Some(Unread::Inaccessible) | None) => Err(RulesFileError::Unreadable),
        }
    }
}
