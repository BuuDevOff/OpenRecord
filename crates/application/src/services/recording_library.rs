//! The recording library (`TASK.md` 8.7, ADR-0063): what the recordings
//! folder holds, with each recording's duration, size and container.
//!
//! [`RecordingLibraryService::list`] reads the folder through the
//! recovery scanner ([`RecoveryPort::scan`], ADR-0025), which walks every
//! recording's boxes or clusters without decoding and never writes, and
//! turns its report into one [`LibraryEntry`] per file:
//!
//! - every recording Open Record can read, finished or not, with what
//!   the scan found in it;
//! - each repaired copy next to a recording (`<stem>.recovered.<ext>`),
//!   which the scan names but does not read: no duration;
//! - not the files the scan does not take for recordings, nor journals
//!   whose recording is gone.
//!
//! The folders are the truth: nothing is cached yet. The `library.json`
//! index of ADR-0063, which keeps a large library from being read at
//! every open, is not built. Paths reach the UI, never the logs.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use thiserror::Error;
use tracing::{info, warn};

use crate::ports::muxing::Container;
use crate::ports::recovery::{
    display_name, Content, RecoveryPort, SessionScan, SessionStatus, TrackKind, UnrecoverableReason,
};

/// Where a file of the library stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryState {
    /// Finished and whole.
    Complete,
    /// Not finished cleanly (a crash, a power cut): a repair can copy
    /// what it holds to a new file.
    Interrupted,
    /// Nothing in it can be read.
    Unreadable(UnrecoverableReason),
    /// Being recorded right now; not read.
    Recording,
    /// Its journal was written by a newer version of Open Record; left
    /// alone.
    NewerVersion,
    /// A copy a repair made of another recording; not read.
    RepairedCopy,
}

/// One file of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    /// The file. For the user's screen, never for the logs.
    pub path: PathBuf,
    /// Its name, as shown.
    pub name: String,
    /// The container, from the file's extension and, for MP4, whether
    /// the scan found fragments; `None` for an extension Open Record
    /// does not write.
    pub container: Option<Container>,
    /// Length in bytes, when the scan opened the file.
    pub bytes: Option<u64>,
    /// Last modification time, when the scan opened the file and the
    /// system reports one.
    pub modified: Option<SystemTime>,
    /// Media time it holds: its longest track, less any gap a damaged
    /// fragment left. `None` when the scan did not read its samples.
    pub duration: Option<Duration>,
    /// Video tracks found.
    pub video_tracks: usize,
    /// Audio tracks found.
    pub audio_tracks: usize,
    /// Codec labels of its tracks, in file order (`av01`, `Opus`…).
    pub codecs: Vec<String>,
    /// Where it stands.
    pub state: LibraryState,
    /// For a repaired copy, the recording it was made from.
    pub copy_of: Option<PathBuf>,
}

/// The library of one folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Library {
    /// The folder listed.
    pub folder: PathBuf,
    /// Newest first; files without a modification time last, by name.
    pub entries: Vec<LibraryEntry>,
    /// Subfolders the scan could not read.
    pub unreadable_folders: usize,
}

impl Library {
    /// Bytes of every file whose length is known.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.entries
            .iter()
            .filter_map(|entry| entry.bytes)
            .fold(0, u64::saturating_add)
    }
}

/// Why the library could not be listed. The sentence is for the user's
/// screen; it may hold the folder's name, never for the logs.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LibraryError {
    /// The scan failed.
    #[error("The recordings could not be listed: {0}.")]
    Scan(String),
}

/// Lists the recordings of a folder.
pub struct RecordingLibraryService {
    recovery: Arc<dyn RecoveryPort>,
}

impl std::fmt::Debug for RecordingLibraryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingLibraryService")
            .finish_non_exhaustive()
    }
}

impl RecordingLibraryService {
    /// Lists folders with `recovery`'s scanner.
    #[must_use]
    pub fn new(recovery: Arc<dyn RecoveryPort>) -> Self {
        Self { recovery }
    }

    /// The recordings of `folder` and of its subfolders, down to the
    /// scanner's depth limit. The files of `in_progress` are being
    /// recorded: listed, not read. Reads the disk and never writes:
    /// call it from a background executor.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read.
    pub fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        let scan = self.recovery.scan(folder, in_progress).map_err(|error| {
            warn!("the recordings folder could not be listed");
            LibraryError::Scan(error.to_string())
        })?;
        let mut entries = Vec::new();
        for session in &scan.sessions {
            if let Some(entry) = recording_entry(session) {
                entries.push(entry);
            }
            entries.extend(session.outputs.iter().map(|copy| copy_entry(copy, session)));
        }
        entries.sort_by(|a, b| {
            (Reverse(a.modified), &a.name, &a.path).cmp(&(Reverse(b.modified), &b.name, &b.path))
        });
        info!(
            entries = entries.len(),
            unreadable_folders = scan.unreadable_folders.len(),
            "recordings listed"
        );
        Ok(Library {
            folder: folder.to_path_buf(),
            entries,
            unreadable_folders: scan.unreadable_folders.len(),
        })
    }
}

/// The entry of a scanned recording, or `None` when it is not one to
/// list: a file the scan does not take for a recording, a journal
/// without its file.
fn recording_entry(session: &SessionScan) -> Option<LibraryEntry> {
    let state = match session.status {
        SessionStatus::NotARecording
        | SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing) => return None,
        SessionStatus::Clean => LibraryState::Complete,
        SessionStatus::Whole | SessionStatus::Recoverable => LibraryState::Interrupted,
        SessionStatus::Unrecoverable(reason) => LibraryState::Unreadable(reason),
        SessionStatus::InProgress => LibraryState::Recording,
        SessionStatus::NewerVersion { .. } => LibraryState::NewerVersion,
    };
    let content = session.recoverable.as_ref();
    let media = session.fingerprints.media;
    let count = |kind: TrackKind| {
        content.map_or(0, |content| {
            content
                .tracks
                .iter()
                .filter(|track| track.kind == kind)
                .count()
        })
    };
    Some(LibraryEntry {
        path: session.media.clone(),
        name: session.media_name(),
        container: container_of(&session.media, content),
        bytes: media.map(|media| media.len),
        modified: media.and_then(|media| media.modified),
        duration: content.map(Content::held),
        video_tracks: count(TrackKind::Video),
        audio_tracks: count(TrackKind::Audio),
        codecs: content.map_or_else(Vec::new, |content| {
            content
                .tracks
                .iter()
                .map(|track| track.codec.clone())
                .collect()
        }),
        state,
        copy_of: None,
    })
}

/// The entry of a repaired copy: named by the scan, not read.
fn copy_entry(copy: &Path, session: &SessionScan) -> LibraryEntry {
    LibraryEntry {
        path: copy.to_path_buf(),
        name: display_name(copy),
        container: container_of(copy, None),
        bytes: None,
        modified: None,
        duration: None,
        video_tracks: 0,
        audio_tracks: 0,
        codecs: Vec::new(),
        state: LibraryState::RepairedCopy,
        copy_of: Some(session.media.clone()),
    }
}

/// The container of `path`: its extension, and for MP4 whether the scan
/// found fragments (a copy, not read, counts as fragmented: repairs copy
/// fragmented recordings).
fn container_of(path: &Path, content: Option<&Content>) -> Option<Container> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "mp4" => match content {
            Some(content) if content.fragments == 0 => Container::Mp4,
            _ => Container::FMp4,
        },
        "mkv" => Container::Mkv,
        "webm" => Container::WebM,
        "mov" => Container::Mov,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    //! The scan's report, turned into entries, is tested on real files
    //! with the real scanner in `crates/recovery/tests/library.rs`.

    use super::*;

    #[test]
    fn the_container_follows_the_extension_and_the_fragments() {
        let fragments = |fragments| Content {
            fragments,
            ..Content::default()
        };
        assert_eq!(container_of(Path::new("x.avi"), None), None);
        assert_eq!(container_of(Path::new("noext"), None), None);
        assert_eq!(
            container_of(Path::new("x.Mp4"), None),
            Some(Container::FMp4)
        );
        assert_eq!(
            container_of(Path::new("x.mp4"), Some(&fragments(3))),
            Some(Container::FMp4)
        );
        assert_eq!(
            container_of(Path::new("x.mp4"), Some(&fragments(0))),
            Some(Container::Mp4)
        );
        assert_eq!(container_of(Path::new("x.MKV"), None), Some(Container::Mkv));
        assert_eq!(
            container_of(Path::new("x.webm"), None),
            Some(Container::WebM)
        );
        assert_eq!(container_of(Path::new("x.mov"), None), Some(Container::Mov));
    }

    #[test]
    fn the_total_counts_only_known_lengths() {
        let entry = |bytes| LibraryEntry {
            path: PathBuf::from("a.mp4"),
            name: "a.mp4".into(),
            container: None,
            bytes,
            modified: None,
            duration: None,
            video_tracks: 0,
            audio_tracks: 0,
            codecs: Vec::new(),
            state: LibraryState::RepairedCopy,
            copy_of: None,
        };
        let library = Library {
            folder: PathBuf::new(),
            entries: vec![entry(Some(5)), entry(None), entry(Some(u64::MAX))],
            unreadable_folders: 0,
        };
        assert_eq!(library.total_bytes(), u64::MAX);
    }
}
