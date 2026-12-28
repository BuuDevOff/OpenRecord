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
use std::path::{Path, PathBuf};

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

/// Whether the root of `folder` (`D:\`, `\\server\share\`, `/`) exists. On
/// Linux and macOS every volume is under `/`: for a folder where the system
/// mounts drives, the drive's own folder must be there too. It goes when the
/// drive is unplugged, and making it again would write to the system disk.
pub(crate) fn root_exists(folder: &Path) -> bool {
    folder.ancestors().last().is_some_and(Path::exists)
        && drive_folder(folder).is_none_or(|drive| drive.exists())
}

/// The folder a drive that holds `folder` is mounted on, where the system
/// mounts drives by itself.
fn drive_folder(folder: &Path) -> Option<PathBuf> {
    // The folder the drives are in, and how many names tell one there: the
    // user's, then the drive's.
    const MOUNTS: &[(&str, usize)] = if cfg!(target_os = "macos") {
        &[("/Volumes", 1)]
    } else if cfg!(target_os = "linux") {
        &[("/run/media", 2), ("/media", 2), ("/mnt", 1)]
    } else {
        &[]
    };
    MOUNTS.iter().find_map(|(mounts, names)| {
        let inside = folder.strip_prefix(mounts).ok()?;
        let drive: PathBuf = inside.components().take(*names).collect();
        (drive.components().count() == *names).then(|| Path::new(mounts).join(drive))
    })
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
    fn the_root_of_an_existing_folder_exists() {
        let dir = TempDir::new("volume-root");
        assert!(root_exists(dir.path()));
        assert!(!root_exists(Path::new("")));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_drive_that_is_not_mounted_is_not_there() {
        let gone = if cfg!(target_os = "macos") {
            "/Volumes/No such drive"
        } else {
            "/run/media/nobody/No such drive"
        };
        let folder = Path::new(gone).join("Videos/Open Record");
        assert_eq!(drive_folder(&folder).as_deref(), Some(Path::new(gone)));
        assert!(!root_exists(&folder));
        // The folder of the drives, and any other, are the system's own.
        assert_eq!(drive_folder(Path::new("/Volumes")), None);
        assert_eq!(drive_folder(Path::new("/media/user")), None);
        assert!(root_exists(Path::new("/home/user/Videos")));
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
