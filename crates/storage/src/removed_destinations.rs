//! The destinations removed while the audio routing was closed, in a
//! small text file next to it (ADR-0021, ADR-0265).
//!
//! [`FileRemovedDestinations`] keeps [`REMOVED_DESTINATIONS_FILE`]: one
//! identifier per line. The next start that opens the routing drops the
//! mixes of those destinations, then empties the list, which removes the
//! file. A missing file is an empty list; a line that is not an
//! identifier is left out. The file is replaced atomically and holds
//! identifiers only.

use std::fs;
use std::io;
use std::path::PathBuf;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::destinations::RemovedDestinations;
use openrecord_domain::ids::DestinationId;
use tracing::warn;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};

/// Name of the file inside the per-user config directory.
pub const REMOVED_DESTINATIONS_FILE: &str = "removed-destinations.txt";

/// The removed destinations in a file of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRemovedDestinations {
    path: PathBuf,
}

impl FileRemovedDestinations {
    /// The list in `path` (usually [`REMOVED_DESTINATIONS_FILE`] in the
    /// config directory). Nothing is read or written yet.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

fn adapter_error(what: &str, error: &io::Error) -> ApplicationError {
    ApplicationError::Adapter(format!(
        "the removed destinations could not be {what}: {error}"
    ))
}

impl RemovedDestinations for FileRemovedDestinations {
    fn list(&self) -> Result<Vec<DestinationId>, ApplicationError> {
        let text = match fs::read(&self.path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(adapter_error("read", &error)),
        };
        let mut removed = Vec::new();
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if let Ok(id) = line.parse() {
                removed.push(DestinationId::from_raw(id));
            } else {
                warn!("a line of the removed destinations is not an identifier");
            }
        }
        Ok(removed)
    }

    fn save(&self, removed: &[DestinationId]) -> Result<(), ApplicationError> {
        if removed.is_empty() {
            return match fs::remove_file(&self.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    Err(adapter_error("emptied", &error))
                }
                _ => Ok(()),
            };
        }
        let mut text = String::new();
        for id in removed {
            text.push_str(&id.get().to_string());
            text.push('\n');
        }
        create_private_dir_all(parent_dir(&self.path))
            .and_then(|()| write_atomic(&self.path, text.as_bytes()))
            .map_err(|error| adapter_error("written", &error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn the_list_survives_a_new_adapter_and_an_empty_one_removes_the_file() {
        let dir = TempDir::new("removed-destinations");
        let path = dir.path().join("nested").join(REMOVED_DESTINATIONS_FILE);
        let store = FileRemovedDestinations::new(&path);
        assert_eq!(store.list().unwrap(), Vec::new());
        store.save(&[]).unwrap();
        assert!(!path.exists());

        let ids = [2, 7].map(DestinationId::from_raw);
        store.save(&ids).unwrap();
        assert_eq!(FileRemovedDestinations::new(&path).list().unwrap(), ids);
        store.save(&[]).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn a_line_that_is_no_identifier_is_left_out() {
        let dir = TempDir::new("removed-destinations-bad");
        let path = dir.path().join(REMOVED_DESTINATIONS_FILE);
        fs::write(&path, b"3\n\xff\n-1\n\n5").unwrap();
        let ids = [3, 5].map(DestinationId::from_raw);
        assert_eq!(FileRemovedDestinations::new(&path).list().unwrap(), ids);
    }
}
