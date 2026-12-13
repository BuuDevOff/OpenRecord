//! Helpers shared by the JSON files opened once per process: a claim on
//! the path, and moving a corrupt file aside (ADR-0014).
//!
//! The destination list keeps its own copies of these for now; they
//! behave the same.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::atomic::{parent_dir, sibling, sync_dir_best_effort};

/// Paths open in this process.
static OPEN_PATHS: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Holds a path until dropped. Paths are compared as spelled, after
/// `std::path::absolute`.
#[derive(Debug)]
pub(crate) struct PathClaim(PathBuf);

impl PathClaim {
    /// Claim `path`; `None` if it is already claimed in this process.
    pub(crate) fn acquire(path: &Path) -> Option<Self> {
        let mut open = OPEN_PATHS.lock().unwrap_or_else(PoisonError::into_inner);
        open.insert(path.to_path_buf())
            .then(|| Self(path.to_path_buf()))
    }
}

impl Drop for PathClaim {
    fn drop(&mut self) {
        OPEN_PATHS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

/// Seconds since the Unix epoch (0 if the clock is before it).
pub(crate) fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Move the corrupt file `path` to a free `.corrupt-<seconds>[-n]` name
/// next to it and return that name.
pub(crate) fn set_aside(path: &Path, seconds: u64) -> io::Result<PathBuf> {
    let base = format!(".corrupt-{seconds}");
    for attempt in 0..1000_u32 {
        let suffix = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}-{attempt}")
        };
        let candidate = sibling(path, &suffix);
        match fs::symlink_metadata(&candidate) {
            // Taken: try the next suffix.
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // `rename` replaces an existing file on Windows, hence the
                // check above.
                fs::rename(path, &candidate)?;
                sync_dir_best_effort(parent_dir(path));
                return Ok(candidate);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name to set the corrupt file aside",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn a_path_is_claimed_once_until_released() {
        let dir = TempDir::new("claim");
        let path = dir.path().join("file.json");
        let claim = PathClaim::acquire(&path).unwrap();
        assert!(PathClaim::acquire(&path).is_none());
        drop(claim);
        assert!(PathClaim::acquire(&path).is_some());
    }

    #[test]
    fn corrupt_files_go_to_a_free_name() {
        let dir = TempDir::new("aside");
        let path = dir.path().join("file.json");
        fs::write(&path, b"one").unwrap();
        let first = set_aside(&path, 42).unwrap();
        fs::write(&path, b"two").unwrap();
        let second = set_aside(&path, 42).unwrap();
        assert_eq!(first, dir.path().join("file.json.corrupt-42"));
        assert_eq!(second, dir.path().join("file.json.corrupt-42-1"));
        assert_eq!(fs::read(first).unwrap(), b"one");
        assert_eq!(fs::read(second).unwrap(), b"two");
        assert!(!path.exists());
    }
}
