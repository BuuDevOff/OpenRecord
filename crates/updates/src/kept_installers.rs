//! The update installers left in the download folder, as files Open
//! Record wrote for itself (ADR-0344): an update that was refused or cut
//! short leaves its installer until the next one. How many there are, and
//! the old ones deleted.
//!
//! Only a regular file named as a release's installer is ever counted or
//! deleted, by the time it was last written, and never the one noted as
//! started: it may be about to replace the program.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use openrecord_application::ports::own_files::{FileTally, OwnFileKind, OwnFileStore};

use crate::installer::{is_release_file, STARTED_FILE};

/// The installers in the folder updates are downloaded to.
#[derive(Clone)]
pub struct KeptInstallers {
    folder: PathBuf,
}

impl std::fmt::Debug for KeptInstallers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The folder names the account: never printed.
        f.debug_struct("KeptInstallers").finish_non_exhaustive()
    }
}

impl KeptInstallers {
    /// The installers of `folder`, the one given to
    /// [`DownloadingInstaller`](crate::DownloadingInstaller).
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The installers written at least `age` before `now`, with their
    /// length.
    fn old(&self, age: Duration, now: SystemTime) -> io::Result<Vec<(PathBuf, u64)>> {
        let entries = match fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let started = fs::read_to_string(self.folder.join(STARTED_FILE)).unwrap_or_default();
        Ok(entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| is_release_file(name) && name != started)
            })
            .filter_map(|entry| {
                let path = entry.path();
                let metadata = fs::symlink_metadata(&path).ok()?;
                let written = metadata.modified().ok()?;
                (metadata.is_file() && now.duration_since(written).is_ok_and(|old| old >= age))
                    .then(|| (path, metadata.len()))
            })
            .collect())
    }
}

impl OwnFileStore for KeptInstallers {
    fn kind(&self) -> OwnFileKind {
        OwnFileKind::UpdateInstallers
    }

    fn older_than(&self, age: Duration, now: SystemTime) -> io::Result<FileTally> {
        let mut tally = FileTally::default();
        for (_, len) in self.old(age, now)? {
            tally.add(len);
        }
        Ok(tally)
    }

    fn remove_older_than(&self, age: Duration, now: SystemTime) -> io::Result<FileTally> {
        let mut tally = FileTally::default();
        for (path, len) in self.old(age, now)? {
            if fs::remove_file(path).is_ok() {
                tally.add(len);
            }
        }
        Ok(tally)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    #[test]
    fn only_old_installers_go_and_never_the_one_just_started() {
        let folder =
            std::env::temp_dir().join(format!("openrecord-kept-installers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let kept = KeptInstallers::new(folder.clone());
        let now = SystemTime::now();
        assert!(kept.older_than(Duration::ZERO, now).unwrap().is_empty());

        fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, days: u32| {
            let path = folder.join(name);
            fs::write(&path, b"setup").unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(now - DAY * days)
                .unwrap();
        };
        write("OpenRecord-0.1.0-windows-x64-setup.exe", 40);
        write("OpenRecord-0.1.1-windows-x64-setup.exe.part", 40);
        write("OpenRecord-0.1.2-windows-x64-setup.exe", 40);
        write("OpenRecord-0.1.3-windows-x64-setup.exe", 2);
        write("someone-elses-file.txt", 400);
        fs::write(
            folder.join(STARTED_FILE),
            "OpenRecord-0.1.2-windows-x64-setup.exe",
        )
        .unwrap();

        let expected = FileTally {
            files: 2,
            bytes: 10,
        };
        assert_eq!(kept.older_than(DAY * 30, now).unwrap(), expected);
        assert_eq!(kept.remove_older_than(DAY * 30, now).unwrap(), expected);
        let mut left: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "OpenRecord-0.1.2-windows-x64-setup.exe",
                "OpenRecord-0.1.3-windows-x64-setup.exe",
                "someone-elses-file.txt",
                "started.txt",
            ]
        );
        fs::remove_dir_all(&folder).unwrap();
    }
}
