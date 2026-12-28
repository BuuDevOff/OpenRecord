//! Whether a folder can take recordings (ADR-0027), checked on disk.
//!
//! [`FsFolderCheck`] makes the folder when it is missing, then creates a
//! uniquely named empty file in it with `create_new` (so an existing file
//! is never opened, let alone replaced) and deletes that file. Nothing
//! else in the folder is read or changed. The probe's name starts with a
//! dot and ends in `.tmp`, so it is never taken for a recording or a
//! journal.
//!
//! Logs carry the kind of error only, never the folder: it holds the
//! account name.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::recordings_folder::{FolderCheck, FolderProblem};
use tracing::warn;

use crate::volume_space::root_exists;

/// Start of the probe file's name.
const PROBE_PREFIX: &str = ".openrecord-write-check-";
/// End of the probe file's name.
const PROBE_SUFFIX: &str = ".tmp";
/// Names tried before giving up when each one is taken.
const PROBE_ATTEMPTS: u32 = 8;

/// Numbers the probes of this process.
static PROBES: AtomicU64 = AtomicU64::new(0);

/// Checks folders on the local file system.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsFolderCheck;

impl FolderCheck for FsFolderCheck {
    fn prepare(&self, folder: &Path) -> Result<(), FolderProblem> {
        make(folder)?;
        probe(folder)
    }
}

/// Make `folder` and the folders above it if they are missing.
fn make(folder: &Path) -> Result<(), FolderProblem> {
    match fs::metadata(folder) {
        Ok(metadata) if metadata.is_dir() => return Ok(()),
        Ok(_) => return Err(FolderProblem::NotAFolder),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            warn!(kind = ?error.kind(), "the recordings folder could not be read");
            return Err(problem(folder, &error, FolderProblem::Unavailable));
        }
    }
    // The folder of a drive that is not mounted could be made on the system
    // disk in its place, and the recordings would go there.
    if !root_exists(folder) {
        warn!("the drive of the recordings folder is not there");
        return Err(FolderProblem::Unavailable);
    }
    fs::create_dir_all(folder).map_err(|error| {
        warn!(kind = ?error.kind(), "the recordings folder could not be made");
        problem(folder, &error, FolderProblem::NotMade)
    })
}

/// Create a uniquely named file in `folder` and delete it.
fn probe(folder: &Path) -> Result<(), FolderProblem> {
    for _ in 0..PROBE_ATTEMPTS {
        let path = folder.join(probe_name());
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                drop(file);
                if let Err(error) = fs::remove_file(&path) {
                    warn!(kind = ?error.kind(), "the write check file could not be removed");
                }
                return Ok(());
            }
            // Never touched: another name is tried.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                warn!(kind = ?error.kind(), "the recordings folder cannot be written");
                return Err(problem(folder, &error, FolderProblem::NotWritable));
            }
        }
    }
    warn!("every write check name was taken");
    Err(FolderProblem::NotWritable)
}

/// A name no other probe of any process uses: the process, the time and
/// a counter.
fn probe_name() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let count = PROBES.fetch_add(1, Ordering::Relaxed);
    format!(
        "{PROBE_PREFIX}{}-{nanos}-{count}{PROBE_SUFFIX}",
        std::process::id()
    )
}

/// What `error`, met while making or writing in `folder`, means for the
/// user; `otherwise` when it says nothing more precise.
fn problem(folder: &Path, error: &io::Error, otherwise: FolderProblem) -> FolderProblem {
    // A drive that is not there (unplugged, a share offline) makes every
    // error look different on each system; its root is missing on all.
    if !root_exists(folder) {
        return FolderProblem::Unavailable;
    }
    match error.kind() {
        io::ErrorKind::PermissionDenied => FolderProblem::Denied,
        io::ErrorKind::ReadOnlyFilesystem => FolderProblem::ReadOnly,
        io::ErrorKind::StorageFull => FolderProblem::Full,
        io::ErrorKind::NotADirectory => FolderProblem::NotAFolder,
        io::ErrorKind::NotFound if refused_as_missing(folder) => FolderProblem::Protected,
        io::ErrorKind::NotFound => FolderProblem::Unavailable,
        _ => otherwise,
    }
}

/// Whether "not found", answered while making or writing in `folder`, is
/// Windows' controlled folder access. It answers so for a folder it
/// protects, Videos among them, while everything is there: the folder, or
/// the one it was to be made in.
fn refused_as_missing(folder: &Path) -> bool {
    cfg!(windows)
        && (folder.is_dir()
            || folder
                .ancestors()
                .skip(1)
                .find(|above| fs::symlink_metadata(above).is_ok())
                .is_some_and(Path::is_dir))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::ffi::OsString;

    use super::*;
    use crate::test_support::TempDir;

    /// The names in `dir`.
    fn names(dir: &Path) -> BTreeSet<OsString> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }

    #[test]
    fn a_writable_folder_passes_and_keeps_exactly_what_it_held() {
        let dir = TempDir::new("check-writable");
        fs::write(
            dir.path().join("Open Record 2026-12-13 09-05-01.mp4"),
            b"keep",
        )
        .unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let before = names(dir.path());
        assert_eq!(FsFolderCheck.prepare(dir.path()), Ok(()));
        assert_eq!(names(dir.path()), before);
        assert_eq!(
            fs::read(dir.path().join("Open Record 2026-12-13 09-05-01.mp4")).unwrap(),
            b"keep"
        );
    }

    #[test]
    fn a_missing_folder_is_made_and_left_empty() {
        let dir = TempDir::new("check-missing");
        let folder = dir.path().join("Videos").join("Open Record");
        assert_eq!(FsFolderCheck.prepare(&folder), Ok(()));
        assert!(folder.is_dir());
        assert!(names(&folder).is_empty());
        // A second check finds it.
        assert_eq!(FsFolderCheck.prepare(&folder), Ok(()));
        assert!(names(&folder).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn not_found_where_everything_is_there_is_windows_protection() {
        let dir = TempDir::new("check-protected");
        let missing = io::Error::from(io::ErrorKind::NotFound);
        for folder in [
            dir.path().to_path_buf(),
            dir.path().join("Open Record"),
            dir.path().join("Clips").join("Open Record"),
        ] {
            assert_eq!(
                problem(&folder, &missing, FolderProblem::NotMade),
                FolderProblem::Protected
            );
        }
        let gone = Path::new(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\Videos");
        assert_eq!(
            problem(gone, &missing, FolderProblem::NotMade),
            FolderProblem::Unavailable
        );
    }

    #[test]
    fn a_file_in_the_way_is_refused_and_left_alone() {
        let dir = TempDir::new("check-file");
        let blocker = dir.path().join("Open Record");
        fs::write(&blocker, b"not a folder").unwrap();
        assert_eq!(
            FsFolderCheck.prepare(&blocker),
            Err(FolderProblem::NotAFolder)
        );
        assert_eq!(fs::read(&blocker).unwrap(), b"not a folder");

        // A file in place of a folder above it: refused too (Windows calls
        // the path missing, Unix "not a directory").
        let below = blocker.join("Recordings");
        let refused = FsFolderCheck.prepare(&below).unwrap_err();
        assert!(
            matches!(
                refused,
                FolderProblem::NotAFolder | FolderProblem::Unavailable | FolderProblem::NotMade
            ),
            "{refused:?}"
        );
        assert_eq!(fs::read(&blocker).unwrap(), b"not a folder");
        assert_eq!(names(dir.path()).len(), 1);
    }

    /// A drive letter with nothing behind it stands for an unplugged drive.
    #[cfg(windows)]
    #[test]
    fn a_folder_on_a_missing_drive_is_unavailable() {
        use std::path::PathBuf;

        let Some(root) = ('D'..='Z')
            .rev()
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .find(|root| !root.exists())
        else {
            // Every letter is in use; nothing to check on this machine.
            return;
        };
        let folder = root.join("Open Record");
        assert_eq!(
            FsFolderCheck.prepare(&folder),
            Err(FolderProblem::Unavailable)
        );
        assert!(!root.exists());
    }

    /// Run as root this one would make the folder if it were not refused.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_folder_on_a_drive_that_is_not_mounted_is_unavailable_and_not_made() {
        let drive = Path::new(if cfg!(target_os = "macos") {
            "/Volumes/No such drive"
        } else {
            "/mnt/no-such-drive"
        });
        assert_eq!(
            FsFolderCheck.prepare(&drive.join("Open Record")),
            Err(FolderProblem::Unavailable)
        );
        assert!(!drive.exists());
    }

    /// Unix only: on Windows a directory's read-only attribute does not
    /// stop files being created in it, and taking the right away needs an
    /// access control list, which the standard library cannot set.
    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new("check-read-only");
        let folder = dir.path().join("locked");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let result = FsFolderCheck.prepare(&folder);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        if result.is_ok() {
            // Running as root, which writes anywhere.
            return;
        }
        assert_eq!(result, Err(FolderProblem::Denied));
        assert!(names(&folder).is_empty());
    }

    #[test]
    fn probe_names_differ_and_are_never_taken_for_a_recording() {
        let first = probe_name();
        let second = probe_name();
        assert_ne!(first, second);
        for name in [first, second] {
            assert!(name.starts_with(PROBE_PREFIX), "{name}");
            assert!(name.ends_with(PROBE_SUFFIX), "{name}");
            assert!(!name.contains(".mp4") && !name.contains(".orjournal"));
        }
    }
}
