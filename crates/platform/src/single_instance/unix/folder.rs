//! The folder of the instance's files, which only the user may open.

use std::fs::{DirBuilder, Permissions};
use std::io::{Error, ErrorKind, Result};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// A folder of the user's, closed to everyone else.
pub(super) struct Folder(PathBuf);

impl Folder {
    /// `openrecord` in the user's runtime folder (`XDG_RUNTIME_DIR`, which
    /// systemd makes for each user and empties when they leave), or `run`
    /// in Open Record's data folder where there is none, as on macOS. Never
    /// the temporary folder: others may write there, and the system may
    /// remove the files of an instance that runs for days.
    pub(super) fn open() -> Result<Self> {
        dirs::runtime_dir()
            .filter(|runtime| runtime.is_dir())
            .map(|runtime| runtime.join("openrecord"))
            .or_else(|| dirs::data_local_dir().map(|data| data.join("OpenRecord").join("run")))
            .ok_or_else(|| Error::from(ErrorKind::NotFound))
            .and_then(Self::at)
    }

    /// The folder at `path`, made when it is not there. Refused when it is
    /// a link or another user's.
    pub(super) fn at(path: PathBuf) -> Result<Self> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)?;
        let there = std::fs::symlink_metadata(&path)?;
        if !there.is_dir() || there.uid() != rustix::process::geteuid().as_raw() {
            return Err(Error::from(ErrorKind::PermissionDenied));
        }
        if there.mode() & 0o077 != 0 {
            std::fs::set_permissions(&path, Permissions::from_mode(0o700))?;
        }
        Ok(Self(path))
    }

    /// The path of its file `name`.
    pub(super) fn file(&self, name: &str) -> PathBuf {
        Path::join(&self.0, name)
    }
}
