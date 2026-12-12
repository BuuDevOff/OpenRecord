//! Crash-safe replacement of small files (ADR-0014).
//!
//! A file is never rewritten in place. The new contents go to a temporary
//! file next to it, which is flushed and synced, then renamed over the
//! target: after a crash the target holds either the old or the new
//! contents, never a mix. `std::fs::rename` replaces an existing target on
//! every supported system (`MoveFileExW` on Windows, `rename(2)` on Unix).
//! On Unix the directory is synced afterwards so that the rename itself is
//! durable; the standard library offers no directory sync on Windows,
//! where NTFS journals the rename with its own metadata (as in ADR-0013).
//!
//! A temporary file left by a crash is named `<file>.tmp-<pid>-<n>` and is
//! never read. It is not deleted either: another instance could still be
//! writing it.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use tracing::warn;

/// Makes temporary file names unique within the process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Replace `path` with `bytes`, atomically. The parent directory must
/// exist. On error the previous file, if any, is untouched and the
/// temporary file is removed.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(path, bytes, |_| Ok(()))
}

/// [`write_atomic`], calling `before_rename` with the synced temporary
/// file just before it replaces `path`. Tests use it to inject failures.
pub(crate) fn write_atomic_with(
    path: &Path,
    bytes: &[u8],
    before_rename: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"))?;
    let parent = parent_dir(path);
    let temp = parent.join(temp_name(name));

    let written = write_new_file(&temp, bytes)
        .and_then(|()| before_rename(&temp))
        .and_then(|()| fs::rename(&temp, path));
    if let Err(error) = written {
        // Best effort: the temporary file may not exist.
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    sync_dir_best_effort(parent);
    Ok(())
}

fn temp_name(name: &std::ffi::OsStr) -> OsString {
    let mut temp = name.to_os_string();
    temp.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    temp
}

/// Create `path`, which must not exist, write `bytes` and sync them. On
/// Unix the file is readable and writable by its owner only.
fn write_new_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}

/// Create `dir` and its missing parents. On Unix the directories created
/// are accessible by their owner only; existing ones are left as they are.
pub(crate) fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Directory holding `path`; `.` for a bare file name.
pub(crate) fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Make the entries of `dir` durable (Unix only). A failure is logged: the
/// rename already happened, only its durability across a power cut is in
/// doubt.
pub(crate) fn sync_dir_best_effort(dir: &Path) {
    if let Err(error) = sync_dir(dir) {
        warn!(%error, "could not sync the settings directory");
    }
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(unix) {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// A sibling of `path` named `<file name><suffix>`.
pub(crate) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    parent_dir(path).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_a_new_file_and_leaves_no_temporary_file() {
        let dir = TempDir::new("atomic-new");
        let path = dir.path().join("settings.json");
        write_atomic(&path, b"{\"a\":1}\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{\"a\":1}\n");
        assert_eq!(entries(dir.path()), ["settings.json"]);
    }

    #[test]
    fn replaces_an_existing_file() {
        let dir = TempDir::new("atomic-replace");
        let path = dir.path().join("settings.json");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two, longer").unwrap();
        write_atomic(&path, b"3").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"3");
        assert_eq!(entries(dir.path()), ["settings.json"]);
    }

    #[test]
    fn a_failure_before_the_rename_keeps_the_original() {
        let dir = TempDir::new("atomic-fail");
        let path = dir.path().join("settings.json");
        write_atomic(&path, b"original").unwrap();

        let error = write_atomic_with(&path, b"replacement", |temp| {
            assert_eq!(fs::read(temp).unwrap(), b"replacement");
            Err(io::Error::other("injected failure"))
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "injected failure");
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(entries(dir.path()), ["settings.json"]);
    }

    #[test]
    fn a_missing_directory_is_an_error_not_a_panic() {
        let dir = TempDir::new("atomic-missing");
        let path = dir.path().join("absent").join("settings.json");
        assert!(write_atomic(&path, b"x").is_err());
        assert!(!dir.path().join("absent").exists());
    }

    #[test]
    fn private_directories_are_created_with_their_parents() {
        let dir = TempDir::new("atomic-dirs");
        let nested = dir.path().join("a").join("b");
        create_private_dir_all(&nested).unwrap();
        create_private_dir_all(&nested).unwrap();
        assert!(nested.is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&nested).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "group and others have no access");
        }
    }

    #[test]
    fn siblings_and_parents() {
        assert_eq!(
            sibling(Path::new("dir/file.json"), ".corrupt-1"),
            Path::new("dir").join("file.json.corrupt-1")
        );
        assert_eq!(parent_dir(Path::new("file.json")), Path::new("."));
    }
}
