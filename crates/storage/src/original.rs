//! The settings file a build found, kept before the first save replaces
//! it with one that build, or the next one, cannot read back.
//!
//! Two files are kept, next to the settings file, and never deleted by
//! Open Record:
//!
//! - `<file>.v<version>[-n]`: a file in another format version. After an
//!   update it is the one the version before still reads; after going back
//!   to an older version it is the one the newer version left, which the
//!   older one could not read.
//! - `<file>.corrupt-<unix seconds>[-n]`: a file that is not valid.
//!
//! A save whose copy fails is refused: the only copy of what the user set
//! up is never the price of a new setting.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use tracing::info;

use crate::atomic::{sibling, write_new};
use crate::claim::{set_aside, unix_seconds};

/// What the file on disk is to this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// There is none, or it was moved aside already.
    Nothing,
    /// This build read it, in this version.
    Read(u64),
    /// Its version is one this build does not read.
    OtherVersion(u64),
    /// It is not valid, or could not be read.
    Damaged,
}

/// The settings file as a store found it at opening.
#[derive(Debug)]
pub(crate) struct Original(Mutex<Found>);

impl Original {
    /// There is nothing to keep: no file, or one moved aside.
    pub(crate) const fn none() -> Self {
        Self(Mutex::new(Found::Nothing))
    }

    /// The file held `bytes`, which this build read.
    pub(crate) fn read(bytes: &[u8]) -> Self {
        Self(Mutex::new(
            version_of(bytes).map_or(Found::Nothing, Found::Read),
        ))
    }

    /// The file was not read: `version` is the one it is in when that is
    /// why.
    pub(crate) fn unread(version: Option<u64>) -> Self {
        Self(Mutex::new(
            version.map_or(Found::Damaged, Found::OtherVersion),
        ))
    }

    /// Keep the file at `path`, if saving `next` over it would lose what
    /// it holds to a build that reads its version. Call it just before
    /// each write.
    pub(crate) fn keep_before(&self, path: &Path, next: &[u8]) -> io::Result<()> {
        let mut found = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let writing = version_of(next);
        match *found {
            Found::Nothing => {}
            Found::Read(version) => {
                if writing.is_some_and(|writing| writing > version) {
                    keep_version(path, version)?;
                }
            }
            Found::OtherVersion(version) => keep_version(path, version)?,
            Found::Damaged => match set_aside(path, unix_seconds()) {
                Ok(_) => info!("a settings file that could not be read was kept aside"),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            },
        }
        // What is on disk from here on is this build's own.
        *found = writing.map_or(Found::Nothing, Found::Read);
        Ok(())
    }
}

/// Copy the file at `path`, in format `version`, beside itself.
fn keep_version(path: &Path, version: u64) -> io::Result<()> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        // Deleted since it was opened: nothing is replaced.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    write_version_copy(path, version, &bytes)?;
    info!(
        version,
        "a settings file in another format version was kept"
    );
    Ok(())
}

/// Write `bytes`, the file at `path` in format `version`, to a free
/// `<file>.v<version>[-n]` name next to it, never replacing a file, and
/// return that name.
pub(crate) fn write_version_copy(path: &Path, version: u64, bytes: &[u8]) -> io::Result<PathBuf> {
    let base = format!(".v{version}");
    for attempt in 0..1000_u32 {
        let candidate = if attempt == 0 {
            sibling(path, &base)
        } else {
            sibling(path, &format!("{base}-{attempt}"))
        };
        match write_new(&candidate, bytes) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name to keep the original of the file",
    ))
}

/// The `version` field of a settings file.
fn version_of(bytes: &[u8]) -> Option<u64> {
    #[derive(Deserialize)]
    struct Envelope {
        version: u64,
    }
    serde_json::from_slice::<Envelope>(bytes)
        .ok()
        .map(|envelope| envelope.version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn file(version: u64, said: &str) -> Vec<u8> {
        format!(r#"{{"version":{version},"said":"{said}"}}"#).into_bytes()
    }

    /// The names in `dir` other than the settings file, and what they hold.
    fn copies(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut kept: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    fs::read(entry.path()).unwrap(),
                )
            })
            .filter(|(name, _)| name != "a.json")
            .collect();
        kept.sort();
        kept
    }

    #[test]
    fn an_older_file_is_copied_once_before_a_newer_one_replaces_it() {
        let dir = TempDir::new("original-older");
        let path = dir.path().join("a.json");
        fs::write(&path, file(1, "old")).unwrap();
        let original = Original::read(&file(1, "old"));

        // Saved in its own version, it stays readable: nothing to keep.
        original.keep_before(&path, &file(1, "same")).unwrap();
        assert_eq!(copies(dir.path()), []);

        original.keep_before(&path, &file(2, "new")).unwrap();
        fs::write(&path, file(2, "new")).unwrap();
        original.keep_before(&path, &file(2, "newer")).unwrap();
        assert_eq!(copies(dir.path()), [("a.json.v1".into(), file(1, "old"))]);
    }

    #[test]
    fn a_newer_file_and_a_damaged_one_are_kept_and_replace_no_copy() {
        let dir = TempDir::new("original-newer");
        let path = dir.path().join("a.json");
        fs::write(sibling(&path, ".v9"), "an earlier copy").unwrap();
        fs::write(&path, file(9, "ahead")).unwrap();
        Original::unread(Some(9))
            .keep_before(&path, &file(2, "new"))
            .unwrap();
        assert_eq!(
            copies(dir.path()),
            [
                ("a.json.v9".into(), b"an earlier copy".to_vec()),
                ("a.json.v9-1".into(), file(9, "ahead")),
            ]
        );

        let dir = TempDir::new("original-damaged");
        let path = dir.path().join("a.json");
        fs::write(&path, "not json").unwrap();
        Original::unread(None)
            .keep_before(&path, &file(2, "new"))
            .unwrap();
        let kept = copies(dir.path());
        assert_eq!(kept.len(), 1);
        assert!(kept[0].0.starts_with("a.json.corrupt-"), "{}", kept[0].0);
        assert_eq!(kept[0].1, b"not json");
    }

    #[test]
    fn nothing_is_kept_of_a_file_that_is_not_there() {
        let dir = TempDir::new("original-gone");
        let path = dir.path().join("a.json");
        for original in [
            Original::none(),
            Original::read(&file(1, "old")),
            Original::unread(Some(9)),
            Original::unread(None),
        ] {
            original.keep_before(&path, &file(2, "new")).unwrap();
        }
        assert_eq!(copies(dir.path()), []);
    }
}
