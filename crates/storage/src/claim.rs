//! File claims and set-aside copies shared by the JSON repositories
//! (ADR-0014, ADR-0026).
//!
//! - [`PathClaim`] makes a path open once per process: a second repository
//!   on the same file would lose the first one's writes.
//! - [`set_aside`] moves a corrupt file to a free
//!   `<file>.corrupt-<unix seconds>[-n]` name next to it, so it is never
//!   overwritten.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::atomic::{parent_dir, sibling, sync_dir_best_effort};

/// Seconds since the Unix epoch, or 0 when the clock is before it.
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

/// Paths open in this process.
static OPEN_PATHS: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The path is already claimed in this process. Each repository maps it
/// to its own error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AlreadyOpen;

/// Holds a path in [`OPEN_PATHS`] until dropped. Paths are compared as
/// spelled, after `std::path::absolute`.
#[derive(Debug)]
pub(crate) struct PathClaim(PathBuf);

impl PathClaim {
    pub(crate) fn acquire(path: &Path) -> Result<Self, AlreadyOpen> {
        let mut open = OPEN_PATHS.lock().unwrap_or_else(PoisonError::into_inner);
        if !open.insert(path.to_path_buf()) {
            return Err(AlreadyOpen);
        }
        Ok(Self(path.to_path_buf()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn a_path_is_claimed_once_until_released() {
        let dir = TempDir::new("claim");
        let path = dir.path().join("file.json");
        let claim = PathClaim::acquire(&path).unwrap();
        assert_eq!(PathClaim::acquire(&path).unwrap_err(), AlreadyOpen);
        drop(claim);
        assert!(PathClaim::acquire(&path).is_ok());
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
