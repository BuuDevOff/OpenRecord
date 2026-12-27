//! Free space on the volume that holds a folder (ADR-0063), read from the
//! operating system.
//!
//! The standard library has no free-space query, and this crate forbids
//! unsafe code, so the query goes through `fs4`, as
//! `openrecord-recovery` does (ADR-0025): `statvfs` on Unix,
//! `GetDiskFreeSpaceExW` on Windows. Both report the bytes available to
//! the calling user, so per-user quotas count.
//!
//! Logs carry the kind of error only, never the folder: it holds the
//! account name.

use std::io;
use std::path::Path;

use openrecord_application::ports::volume_space::{
    VolumeSpace, VolumeSpaceError, VolumeSpaceProbe,
};
use tracing::{debug, warn};

/// Reads free space through the operating system.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsVolumeSpace;

impl VolumeSpaceProbe for FsVolumeSpace {
    fn space(&self, folder: &Path) -> Result<VolumeSpace, VolumeSpaceError> {
        // Windows reads the space of the folder's volume even when the
        // folder is gone: a missing folder is checked first.
        let read = std::fs::metadata(folder)
            .and_then(|metadata| {
                if metadata.is_dir() {
                    fs4::statvfs(folder)
                } else {
                    Err(io::ErrorKind::NotADirectory.into())
                }
            })
            .map_err(|error| {
                let means = space_error(folder, &error);
                // A folder not made yet is asked about on purpose: the
                // Instant Delay's is made when the delay first starts, and
                // its page then reads the folder above. A warning is sent
                // as an error report; whoever needs the folder says so.
                if means == VolumeSpaceError::Unavailable {
                    debug!(kind = ?error.kind(), "no such folder to read free space of");
                } else {
                    warn!(kind = ?error.kind(), "free space could not be read");
                }
                means
            })?;
        Ok(VolumeSpace {
            available: read.available_space(),
            total: read.total_space(),
        })
    }
}

/// What `error`, met while reading free space on `folder`, means.
pub(crate) fn space_error(folder: &Path, error: &io::Error) -> VolumeSpaceError {
    if matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    ) || !root_exists(folder)
    {
        VolumeSpaceError::Unavailable
    } else {
        VolumeSpaceError::Unreadable
    }
}

/// Whether the root of `folder` (`D:\`, `\\server\share\`, `/`) exists.
pub(crate) fn root_exists(folder: &Path) -> bool {
    folder.ancestors().last().is_some_and(Path::exists)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn the_system_reports_space_where_tests_write() {
        let dir = TempDir::new("volume-space");
        let space = FsVolumeSpace.space(dir.path()).unwrap();
        assert!(space.available > 0);
        assert!(space.total >= space.available);
    }

    #[test]
    fn a_missing_folder_is_unavailable() {
        let dir = TempDir::new("volume-space-missing");
        let missing = dir.path().join("not-there");
        assert_eq!(
            FsVolumeSpace.space(&missing),
            Err(VolumeSpaceError::Unavailable)
        );
        // A file in the folder's place is no folder either.
        let file = dir.path().join("a-file");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            FsVolumeSpace.space(&file),
            Err(VolumeSpaceError::Unavailable)
        );
    }
}
