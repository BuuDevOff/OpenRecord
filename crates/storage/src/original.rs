//! The settings file a build found, kept before a save replaces it with
//! one that build, or the next one, cannot read back (ADR-0351).
//!
//! Up to three kinds of files are kept, next to the settings file:
//!
//! - `<file>.last-v<version>`: the last file in an older format version,
//!   which this build read. After an update it is the one the version
//!   before still reads. There is one per version: the next file kept in
//!   that version replaces it, for some stores write the lowest version
//!   that holds what the user set up, which goes up and down for as long
//!   as they use the app.
//! - `<file>.v<version>[-n]`: a file in a version this build does not
//!   read. After going back to an older version it is the one the newer
//!   version left. Never replaced, nor deleted by Open Record; the
//!   scenes keep the originals they migrate under these names too.
//! - `<file>.corrupt-<unix seconds>[-n]`: a file that is not valid. Never
//!   replaced, nor deleted by Open Record.
//!
//! The names differ because the same version can be kept both ways, by
//! two builds: only the name says which copy may be replaced.
//!
//! A file that was not there when its store opened is this run's own: no
//! other version of Open Record ever read it, so nothing is kept of it.
//!
//! A save whose copy fails is refused: the only copy of what the user set
//! up is never the price of a new setting.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use tracing::info;

use crate::atomic::{sibling, write_atomic, write_new};
use crate::claim::{set_aside, unix_seconds};

/// What the file on disk is to this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// There was none, or it was moved aside: one that is there now was
    /// written by this run.
    Nothing,
    /// This build read it, or saved over one it read, in this version.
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
        *found = match *found {
            Found::Nothing => Found::Nothing,
            Found::Read(version) => {
                let writing = version_of(next).unwrap_or(version);
                if writing > version {
                    keep_last(path, writing)?;
                }
                Found::Read(writing)
            }
            Found::OtherVersion(version) => {
                if let Some(bytes) = read_if_there(path)? {
                    keep_unread(path, version, &bytes)?;
                }
                Found::Nothing
            }
            Found::Damaged => {
                keep_damaged(path)?;
                Found::Nothing
            }
        };
        Ok(())
    }
}

/// Keep the file at `path`, before one in format `writing` replaces it,
/// as the last of its own older version, in place of the one kept before.
fn keep_last(path: &Path, writing: u64) -> io::Result<()> {
    let Some(bytes) = read_if_there(path)? else {
        return Ok(());
    };
    match version_of(&bytes) {
        Some(version) if version < writing => {
            write_atomic(&sibling(path, &format!(".last-v{version}")), &bytes)?;
            info!(
                version,
                "the last settings file in an older format was kept"
            );
            Ok(())
        }
        Some(version) if version == writing => Ok(()),
        // Another program wrote it since: no file this build knows, so it
        // takes no other's place.
        Some(version) => keep_unread(path, version, &bytes),
        None => keep_damaged(path),
    }
}

/// Move the file at `path`, which is not valid, aside for good.
fn keep_damaged(path: &Path) -> io::Result<()> {
    match set_aside(path, unix_seconds()) {
        Ok(_) => info!("a settings file that could not be read was kept aside"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

/// Keep `bytes`, the file at `path` in a format `version` this build does
/// not read, for good.
fn keep_unread(path: &Path, version: u64, bytes: &[u8]) -> io::Result<()> {
    write_version_copy(path, version, bytes)?;
    info!(
        version,
        "a settings file in another format version was kept"
    );
    Ok(())
}

/// The bytes of the file at `path`; `None` when it was deleted since it
/// was opened, and nothing is replaced.
fn read_if_there(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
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

    /// Save `next` over the file at `path`, as a store does.
    fn save(original: &Original, path: &Path, next: &[u8]) {
        original.keep_before(path, next).unwrap();
        fs::write(path, next).unwrap();
    }

    #[test]
    fn the_last_file_of_the_older_version_is_kept_before_a_newer_one_replaces_it() {
        let dir = TempDir::new("original-older");
        let path = dir.path().join("a.json");
        fs::write(&path, file(1, "old")).unwrap();
        let original = Original::read(&file(1, "old"));

        // Saved in its own version, it stays readable: nothing to keep.
        save(&original, &path, &file(1, "changed since"));
        assert_eq!(copies(dir.path()), []);

        // What the older version finds again is the newest it can read.
        save(&original, &path, &file(2, "new"));
        save(&original, &path, &file(2, "newer"));
        assert_eq!(
            copies(dir.path()),
            [("a.json.last-v1".into(), file(1, "changed since"))]
        );
    }

    #[test]
    fn a_version_that_goes_up_and_down_keeps_one_copy_of_each() {
        let dir = TempDir::new("original-up-and-down");
        let path = dir.path().join("a.json");
        fs::write(&path, file(1, "first")).unwrap();
        for start in 0..4 {
            let original = Original::read(&fs::read(&path).unwrap());
            for turn in 0..4 {
                let said = format!("{start}-{turn}");
                save(&original, &path, &file(2, &said));
                save(&original, &path, &file(3, &said));
                save(&original, &path, &file(1, &said));
            }
        }
        assert_eq!(
            copies(dir.path()),
            [
                // Of the turn before the last, which rose from it.
                ("a.json.last-v1".into(), file(1, "3-2")),
                ("a.json.last-v2".into(), file(2, "3-3")),
            ]
        );
    }

    #[test]
    fn nothing_is_kept_of_a_file_this_run_made() {
        let dir = TempDir::new("original-own");
        let path = dir.path().join("a.json");
        let original = Original::none();
        for version in [1, 2, 1, 3] {
            save(&original, &path, &file(version, "own"));
        }
        assert_eq!(copies(dir.path()), []);
    }

    #[test]
    fn a_newer_file_and_a_damaged_one_are_kept_and_replace_no_copy() {
        let dir = TempDir::new("original-newer");
        let path = dir.path().join("a.json");
        fs::write(sibling(&path, ".v9"), "an earlier copy").unwrap();
        fs::write(&path, file(9, "ahead")).unwrap();
        save(&Original::unread(Some(9)), &path, &file(2, "new"));
        let unread = [
            ("a.json.v9".into(), b"an earlier copy".to_vec()),
            ("a.json.v9-1".into(), file(9, "ahead")),
        ];
        assert_eq!(copies(dir.path()), unread);

        // Nor does a later version, which reads version 9 and leaves it.
        fs::write(&path, file(9, "read")).unwrap();
        save(&Original::read(&file(9, "read")), &path, &file(10, "new"));
        let mut kept = vec![("a.json.last-v9".into(), file(9, "read"))];
        kept.extend(unread);
        assert_eq!(copies(dir.path()), kept);

        let dir = TempDir::new("original-damaged");
        let path = dir.path().join("a.json");
        fs::write(&path, "not json").unwrap();
        save(&Original::unread(None), &path, &file(2, "new"));
        let kept = copies(dir.path());
        assert_eq!(kept.len(), 1);
        assert!(kept[0].0.starts_with("a.json.corrupt-"), "{}", kept[0].0);
        assert_eq!(kept[0].1, b"not json");
    }

    #[test]
    fn a_file_another_program_wrote_since_takes_the_place_of_no_copy() {
        let dir = TempDir::new("original-since");
        let path = dir.path().join("a.json");
        fs::write(sibling(&path, ".last-v1"), file(1, "last")).unwrap();
        let original = Original::read(&file(1, "old"));
        fs::write(&path, file(9, "ahead")).unwrap();
        save(&original, &path, &file(2, "new"));
        assert_eq!(
            copies(dir.path()),
            [
                ("a.json.last-v1".into(), file(1, "last")),
                ("a.json.v9".into(), file(9, "ahead")),
            ]
        );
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
