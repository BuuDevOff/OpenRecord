//! The space clips take (`TASK.md` 18.4d, ADR-0389): once the user set a
//! limit, the oldest clips go to the recycle bin when a new one is saved
//! past it, after a warning.
//!
//! What it never does:
//!
//! - remove a favourite, which does not count against the limit either: a
//!   shelf of favourites larger than the limit costs no other clip;
//! - remove the clip just saved;
//! - touch a file it does not know: a recording, a clip saved before this
//!   existed, one the user moved, renamed or changed since;
//! - remove anything before it warned about the limit in force, by an
//!   earlier save;
//! - delete for good: only the system's recycle bin takes files, and where
//!   there is none nothing is removed.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use tracing::{info, warn};

use crate::ports::clip_book::{same_file, ClipBook, ClipFile, ClipFiles, SavedClip};
use crate::ports::preferences::PreferencesStore;
use crate::services::recording_library::RecordingTrash;

const GIB: u64 = 1 << 30;

/// What a save says about the space of the clips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipSpaceNews {
    /// The clips are near the limit or past it: the next ones will make the
    /// oldest go.
    NearLimit,
    /// This many of the oldest went to the recycle bin.
    Removed(usize),
    /// The clips are past the limit and none could be moved to the recycle
    /// bin.
    NotRemoved,
}

/// Remembers the clips saved and keeps them within the user's limit.
pub struct ClipSpace {
    book: Arc<dyn ClipBook>,
    files: Arc<dyn ClipFiles>,
    trash: Arc<RecordingTrash>,
    preferences: Arc<dyn PreferencesStore>,
    /// One save at a time.
    turn: Mutex<()>,
}

impl fmt::Debug for ClipSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipSpace").finish_non_exhaustive()
    }
}

/// A clip that may go.
struct Oldest {
    path: PathBuf,
    bytes: u64,
    at: SystemTime,
}

impl ClipSpace {
    /// Remember clips in `book`, look at them through `files` and move them
    /// to `trash`, as `preferences` say.
    #[must_use]
    pub fn new(
        book: Arc<dyn ClipBook>,
        files: Arc<dyn ClipFiles>,
        trash: Arc<RecordingTrash>,
        preferences: Arc<dyn PreferencesStore>,
    ) -> Self {
        Self {
            book,
            files,
            trash,
            preferences,
            turn: Mutex::new(()),
        }
    }

    /// The clip at `path` was saved at `at`: remember it, then apply the
    /// limit. Returns what the user should be told. Blocks on the disk.
    pub fn saved(&self, path: &Path, at: SystemTime) -> Option<ClipSpaceNews> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if let ClipFile::There(bytes) = self.files.look(path) {
            if let Err(error) = self.book.saved(path, SavedClip { bytes, at }) {
                warn!(%error, "a clip saved could not be remembered");
            }
        }
        let limit = match self.preferences.clip_preferences() {
            Ok(clips) => clips.max_gib,
            Err(error) => {
                warn!(%error, "the limit on clips could not be read; none is removed");
                None
            }
        }?;
        if self.trash.unsupported_on().is_some() {
            return None;
        }
        self.apply(limit, path)
    }

    /// The clips that may go, oldest first, and what they take with the one
    /// at `newest`.
    fn counted(&self, newest: &Path) -> (Vec<Oldest>, u64) {
        let mut gone = Vec::new();
        let mut total = 0_u64;
        let mut oldest = Vec::new();
        for clip in self.book.clips() {
            let Some(saved) = clip.saved else { continue };
            match self.files.look(&clip.path) {
                // Changed since it was saved: it is not ours to remove.
                ClipFile::There(bytes) if bytes != saved.bytes => {}
                ClipFile::There(_) if clip.favourite => {}
                ClipFile::There(bytes) => {
                    total = total.saturating_add(bytes);
                    if !same_file(&clip.path, newest) {
                        oldest.push(Oldest {
                            path: clip.path,
                            bytes,
                            at: saved.at,
                        });
                    }
                }
                ClipFile::Gone => gone.push(clip.path),
                ClipFile::Unknown => {}
            }
        }
        if !gone.is_empty() {
            self.forget(&gone);
        }
        oldest.sort_by(|a, b| (a.at, &a.path).cmp(&(b.at, &b.path)));
        (oldest, total)
    }

    fn forget(&self, paths: &[PathBuf]) {
        if let Err(error) = self.book.forget_clips(paths) {
            warn!(%error, "clips that are gone could not be forgotten");
        }
    }

    /// Whether the warning about `limit` is kept.
    fn warned(&self, limit: Option<u32>) -> bool {
        self.book
            .set_warned_limit(limit)
            .inspect_err(|error| warn!(%error, "a warning about clips could not be kept"))
            .is_ok()
    }

    fn apply(&self, gib: u32, newest: &Path) -> Option<ClipSpaceNews> {
        let limit = u64::from(gib) * GIB;
        let (oldest, mut total) = self.counted(newest);
        // From nine tenths of it on.
        if total < limit / 10 * 9 {
            if self.book.warned_limit().is_some() {
                self.warned(None);
            }
            return None;
        }
        if self.book.warned_limit() != Some(gib) {
            self.warned(Some(gib));
            return Some(ClipSpaceNews::NearLimit);
        }
        if total <= limit {
            return None;
        }
        let mut removed = Vec::new();
        for clip in oldest {
            if total <= limit {
                break;
            }
            // Marked as a favourite since it was counted.
            let kept = self
                .book
                .clips()
                .iter()
                .any(|known| known.favourite && same_file(&known.path, &clip.path));
            if !kept && self.trash.recycle(&clip.path).is_ok() {
                total = total.saturating_sub(clip.bytes);
                removed.push(clip.path);
            }
        }
        if removed.is_empty() {
            return Some(ClipSpaceNews::NotRemoved);
        }
        self.forget(&removed);
        info!(clips = removed.len(), "the oldest clips made room");
        Some(ClipSpaceNews::Removed(removed.len()))
    }
}

#[cfg(test)]
#[path = "clip_space_tests.rs"]
mod tests;
