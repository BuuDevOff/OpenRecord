//! The browser profile of a page's process (ADR-0313): a folder of its
//! own, apart from the app's files, empty when the process starts and
//! removed when it ends. Cookies and caches do not outlive the page.
//!
//! A folder left by a crash is removed the next time a page opens: beside
//! each one is a file its app holds locked, so a folder whose file can be
//! locked has no app any more.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Extension of the file held locked while its folder is in use.
const LOCK: &str = "lock";

/// Pause before a folder is removed again, while the browser's processes
/// end and let its files go.
const REMOVE_AGAIN: Duration = Duration::from_millis(250);

/// Times a folder is removed before it is left to [`ProfileFolder::sweep`].
const REMOVE_TRIES: u32 = 20;

/// The profile folder of one process.
#[derive(Debug)]
pub struct ProfileFolder {
    folder: PathBuf,
    /// Locked while the folder is in use.
    held: Option<File>,
}

impl ProfileFolder {
    /// A new, empty folder in `parent`, which is made if needed.
    pub fn create(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        make_parent(parent)?;
        let name = format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = parent.join(name);
        let held = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.with_extension(LOCK))?;
        held.try_lock()?;
        // One left by an earlier process of the same number.
        if !removed_now(&folder) {
            return Err(io::Error::other("an old profile folder stays"));
        }
        fs::create_dir(&folder)?;
        Ok(Self {
            folder,
            held: Some(held),
        })
    }

    /// The folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.folder
    }

    /// Remove the folder, trying again for a few seconds while the
    /// browser's processes end; `false` when it stays, for
    /// [`sweep`](Self::sweep) to remove at the next page.
    pub fn remove(mut self) -> bool {
        let mut removed = removed_now(&self.folder);
        for _ in 1..REMOVE_TRIES {
            if removed {
                break;
            }
            std::thread::sleep(REMOVE_AGAIN);
            removed = removed_now(&self.folder);
        }
        drop(self.held.take());
        if removed {
            let _ = fs::remove_file(self.folder.with_extension(LOCK));
        }
        removed
    }

    /// Remove the folders of `parent` whose app is gone.
    pub fn sweep(parent: &Path) {
        let Ok(entries) = fs::read_dir(parent) else {
            return;
        };
        for lock in entries.flatten().map(|entry| entry.path()) {
            if lock.extension().is_none_or(|extension| extension != LOCK) {
                continue;
            }
            let Ok(file) = OpenOptions::new().write(true).open(&lock) else {
                continue;
            };
            if file.try_lock().is_ok() && removed_now(&lock.with_extension("")) {
                drop(file);
                let _ = fs::remove_file(&lock);
            }
        }
    }
}

/// A folder whose process never started: removed at once.
impl Drop for ProfileFolder {
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            let removed = removed_now(&self.folder);
            drop(held);
            if removed {
                let _ = fs::remove_file(self.folder.with_extension(LOCK));
            }
        }
    }
}

/// Make the folder that holds the profiles, which no other user of the
/// computer may enter.
fn make_parent(parent: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(parent)
}

/// Whether `folder` is gone, removed now if it was there.
fn removed_now(folder: &Path) -> bool {
    match fs::remove_dir_all(folder) {
        Ok(()) => true,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, removed with it.
    struct Temporary(PathBuf);

    impl Temporary {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!(
                "openrecord-profile-test-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn each_process_has_an_empty_folder_removed_with_it() {
        let parent = Temporary::new("each");
        let one = ProfileFolder::create(&parent.0).unwrap();
        let two = ProfileFolder::create(&parent.0).unwrap();
        assert_ne!(one.path(), two.path());
        assert_eq!(fs::read_dir(one.path()).unwrap().count(), 0);
        fs::create_dir(one.path().join("Cache")).unwrap();
        fs::write(one.path().join("Cache").join("a"), "cookie").unwrap();
        assert!(one.remove());
        assert!(two.path().exists());
        assert!(two.remove());
        assert!(parent.names().is_empty(), "{:?}", parent.names());
    }

    #[test]
    fn only_the_folders_of_apps_that_ended_are_swept() {
        let parent = Temporary::new("sweep");
        let running = ProfileFolder::create(&parent.0).unwrap();
        // As a crash leaves them: the lock went with the process.
        let mut crashed = ProfileFolder::create(&parent.0).unwrap();
        fs::write(crashed.path().join("Cookies"), "a").unwrap();
        crashed.held = None;
        fs::write(parent.0.join("note.txt"), "not ours").unwrap();

        ProfileFolder::sweep(&parent.0);
        assert!(!crashed.path().exists());
        assert!(running.path().exists());
        assert_eq!(parent.names().len(), 3, "{:?}", parent.names());
        ProfileFolder::sweep(&parent.0.join("missing"));
    }
}
