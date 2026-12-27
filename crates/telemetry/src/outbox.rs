//! The statistics written and not sent yet (ADR-0369): one small file
//! each, in a folder of the per-user config directory, so that a computer
//! without a connection, or an exit right after a recording, loses none.
//!
//! The folder is bounded: [`MOST_WAITING`] files of [`MOST_BYTES`], none
//! older than [`LONGEST_WAIT`]. Beside them the last performance summary is
//! kept, sent or not, for the user to read what was told. Turning a kind of
//! statistics off deletes everything of that kind.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::errors::ApplicationError;

use crate::state_files::{adapter_error, read, replace};

/// Name of the folder inside the per-user config directory.
pub const OUTBOX_DIR: &str = "statistics";
/// The most files that wait; the oldest go first.
pub const MOST_WAITING: usize = 20;
/// The largest text kept: what the server takes.
pub const MOST_BYTES: usize = 64 * 1024;
/// How long one waits before it is dropped.
pub const LONGEST_WAIT: Duration = Duration::from_hours(14 * 24);

/// What a text tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// How a recording or stream went.
    Performance,
    /// How often things were used.
    Usage,
}

impl Told {
    const fn word(self) -> &'static str {
        match self {
            Self::Performance => "performance",
            Self::Usage => "usage",
        }
    }

    /// Its file kept for the user to read.
    const fn last(self) -> &'static str {
        match self {
            Self::Performance => "last-performance.json",
            Self::Usage => "last-usage.json",
        }
    }
}

/// The folder of the texts that wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbox {
    dir: PathBuf,
}

/// A text that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    path: PathBuf,
    /// What it tells.
    pub told: Told,
    /// What is to be sent, to the letter.
    pub text: String,
}

impl Outbox {
    /// The outbox in `dir` (usually [`OUTBOX_DIR`] in the config
    /// directory). Nothing is read or written yet.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Keep `text` until it is sent, and as the last one of its kind.
    ///
    /// # Errors
    ///
    /// When it is too long or cannot be written.
    pub fn put(&self, told: Told, text: &str, now: SystemTime) -> Result<(), ApplicationError> {
        if text.len() > MOST_BYTES {
            return Err(ApplicationError::Adapter(
                "a statistics summary is too long to be sent".into(),
            ));
        }
        let failed = |error| adapter_error("a statistics summary could not be kept", &error);
        let written = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let mut stamp = written.as_millis();
        let mut path = self.named(stamp, told);
        while path.exists() {
            stamp += 1;
            path = self.named(stamp, told);
        }
        replace(&path, text).map_err(failed)?;
        replace(&self.dir.join(told.last()), text).map_err(failed)?;
        let waiting = self.list();
        for (path, ..) in &waiting[..waiting.len().saturating_sub(MOST_WAITING)] {
            let _ = fs::remove_file(path);
        }
        Ok(())
    }

    /// The oldest text that waits. Those that waited too long at `now`, and
    /// those that do not read, are dropped.
    #[must_use]
    pub fn oldest(&self, now: SystemTime) -> Option<Waiting> {
        Self::first_of(self.list(), now)
    }

    /// The oldest text of that kind that waits, as [`Self::oldest`].
    #[must_use]
    pub fn oldest_of(&self, told: Told, now: SystemTime) -> Option<Waiting> {
        let mut waiting = self.list();
        waiting.retain(|(_, _, kind)| *kind == told);
        Self::first_of(waiting, now)
    }

    fn first_of(waiting: Vec<(PathBuf, u64, Told)>, now: SystemTime) -> Option<Waiting> {
        waiting.into_iter().find_map(|(path, stamp, told)| {
            let written = UNIX_EPOCH + Duration::from_millis(stamp);
            let too_old = now
                .duration_since(written)
                .is_ok_and(|age| age > LONGEST_WAIT);
            let short = fs::symlink_metadata(&path)
                .is_ok_and(|file| file.is_file() && file.len() <= MOST_BYTES as u64);
            if let (false, true, Ok(text)) = (too_old, short, fs::read_to_string(&path)) {
                return Some(Waiting { path, told, text });
            }
            let _ = fs::remove_file(&path);
            None
        })
    }

    /// `waiting` was sent, or never will be. Whether it is gone: one that
    /// stays would be sent again.
    pub fn done(&self, waiting: &Waiting) -> bool {
        match fs::remove_file(&waiting.path) {
            Ok(()) => true,
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        }
    }

    /// The last text of that kind, sent or not.
    #[must_use]
    pub fn last(&self, told: Told) -> Option<String> {
        read(&self.dir.join(told.last())).ok().flatten()
    }

    /// Delete everything of that kind.
    pub fn clear(&self, told: Told) {
        for (path, _, kind) in self.list() {
            if kind == told {
                let _ = fs::remove_file(path);
            }
        }
        let _ = fs::remove_file(self.dir.join(told.last()));
    }

    fn named(&self, stamp: u128, told: Told) -> PathBuf {
        self.dir.join(format!("{stamp:013}-{}.json", told.word()))
    }

    /// What waits, the oldest first.
    fn list(&self) -> Vec<(PathBuf, u64, Told)> {
        let Ok(files) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut waiting: Vec<_> = files
            .flatten()
            .filter_map(|file| {
                let path = file.path();
                let (stamp, told) = of_name(&path)?;
                Some((path, stamp, told))
            })
            .collect();
        waiting.sort();
        waiting
    }
}

impl PartialOrd for Told {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Told {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.word().cmp(other.word())
    }
}

/// When a file of the outbox was written and what it tells; `None` for any
/// other file.
fn of_name(path: &Path) -> Option<(u64, Told)> {
    let name = path.file_name()?.to_str()?.strip_suffix(".json")?;
    let (stamp, word) = name.split_once('-')?;
    let told = [Told::Performance, Told::Usage]
        .into_iter()
        .find(|told| told.word() == word)?;
    Some((stamp.parse().ok()?, told))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("openrecord-outbox-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(2_000_000_000 + seconds)
    }

    #[test]
    fn texts_wait_in_order_until_they_are_sent() {
        let dir = TempDir::new("order");
        let outbox = Outbox::new(&dir.0);
        assert_eq!(outbox.oldest(at(0)), None);
        // Two in the same instant are both kept.
        outbox.put(Told::Performance, "one", at(0)).unwrap();
        outbox.put(Told::Performance, "two", at(0)).unwrap();
        outbox.put(Told::Usage, "three", at(9)).unwrap();
        for text in ["one", "two", "three"] {
            let waiting = outbox.oldest(at(10)).unwrap();
            assert_eq!(waiting.text, text);
            assert!(outbox.done(&waiting));
        }
        assert_eq!(outbox.oldest(at(10)), None);
        assert_eq!(outbox.last(Told::Performance).as_deref(), Some("two"));
        assert_eq!(outbox.last(Told::Usage).as_deref(), Some("three"));
    }

    #[test]
    fn it_holds_few_short_and_recent_texts() {
        let dir = TempDir::new("bounds");
        let outbox = Outbox::new(&dir.0);
        assert!(outbox
            .put(Told::Performance, &"x".repeat(MOST_BYTES + 1), at(0))
            .is_err());
        for n in 0..25 {
            outbox
                .put(Told::Performance, &n.to_string(), at(n))
                .unwrap();
        }
        assert_eq!(outbox.list().len(), MOST_WAITING);
        assert_eq!(outbox.oldest(at(30)).unwrap().text, "5");
        let later = at(10) + LONGEST_WAIT;
        assert_eq!(outbox.oldest(later).unwrap().text, "10");
        assert_eq!(outbox.list().len(), 15, "the older ones are gone");
    }

    #[test]
    fn a_no_deletes_that_kind_and_leaves_other_files_alone() {
        let dir = TempDir::new("clear");
        let outbox = Outbox::new(&dir.0);
        outbox.put(Told::Performance, "p", at(0)).unwrap();
        outbox.put(Told::Usage, "u", at(1)).unwrap();
        let other = dir.0.join("notes.json");
        fs::write(&other, "mine").unwrap();
        outbox.clear(Told::Performance);
        assert_eq!(outbox.last(Told::Performance), None);
        assert_eq!(outbox.oldest(at(2)).unwrap().told, Told::Usage);
        assert!(other.exists());
    }
}
