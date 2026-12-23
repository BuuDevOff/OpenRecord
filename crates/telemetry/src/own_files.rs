//! The crash logs as files Open Record wrote for itself (ADR-0344): how
//! many there are, and the old ones deleted.
//!
//! Only a regular file with a name [`CrashLogFolder::write`] gives is
//! ever counted or deleted, and its age is the time in that name, so a
//! copy or a restored backup keeps the age of its crash.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::own_files::{FileTally, OwnFileKind, OwnFileStore};

use crate::crash_log::{stamp_of, CrashLogFolder};

impl CrashLogFolder {
    /// The logs made at least `age` before `now`, with their length; all
    /// of them for no age, whatever the clock says.
    fn old(&self, age: Duration, now: SystemTime) -> io::Result<Vec<(PathBuf, u64)>> {
        Ok(self
            .logs()?
            .into_iter()
            .filter(|path| {
                stamp_of(path).is_some_and(|stamp| {
                    let made = UNIX_EPOCH + Duration::from_millis(stamp);
                    age.is_zero() || now.duration_since(made).is_ok_and(|old| old >= age)
                })
            })
            .filter_map(|path| {
                let len = fs::symlink_metadata(&path).ok()?.len();
                Some((path, len))
            })
            .collect())
    }
}

impl OwnFileStore for CrashLogFolder {
    fn kind(&self) -> OwnFileKind {
        OwnFileKind::CrashLogs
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

    /// A crash logs folder of a test, deleted when dropped.
    struct Scratch(CrashLogFolder);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "openrecord-own-files-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            Self(CrashLogFolder::new(dir).with_keep(100))
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.0.dir())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.dir());
        }
    }

    #[test]
    fn only_the_old_crash_logs_go_and_nothing_else_in_the_folder() {
        let scratch = Scratch::new("old");
        let folder = &scratch.0;
        let now = UNIX_EPOCH + DAY * 1_000;
        // No folder yet: nothing to count.
        assert!(folder.older_than(Duration::ZERO, now).unwrap().is_empty());

        let day = DAY.as_millis();
        folder.write("old", 900 * day, 7).unwrap();
        let recent = folder.write("recent", 999 * day, 7).unwrap();
        // Later than the clock: never old, still one the user can delete.
        folder.write("ahead", 1_001 * day, 7).unwrap();
        for other in ["crash-notes.log", "crash-1-2-3.log", "recording.mp4"] {
            fs::write(folder.dir().join(other), b"the user's").unwrap();
        }

        assert_eq!(
            folder.older_than(DAY * 30, now).unwrap(),
            FileTally { files: 1, bytes: 3 }
        );
        assert_eq!(folder.remove_older_than(DAY * 30, now).unwrap().files, 1);
        assert!(recent.exists());
        assert!(folder.older_than(DAY * 30, now).unwrap().is_empty());

        assert_eq!(folder.older_than(Duration::ZERO, now).unwrap().files, 2);
        assert_eq!(
            folder.remove_older_than(Duration::ZERO, now).unwrap().files,
            2
        );
        assert_eq!(
            scratch.names(),
            ["crash-1-2-3.log", "crash-notes.log", "recording.mp4"]
        );
    }
}
