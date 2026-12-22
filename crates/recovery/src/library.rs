//! The adapter of the recording library port (`TASK.md` 8.7, ADR-0063,
//! ADR-0228): [`FileRecordingLibrary`] lists a recordings folder through
//! this crate's scanner.
//!
//! The scan walks every recording's boxes or clusters without decoding
//! and never writes (ADR-0025). Its report becomes one [`LibraryEntry`]
//! per file:
//!
//! - every recording Open Record can read, finished or not, with what
//!   the scan found in it;
//! - each repaired copy next to a recording (`<stem>.recovered.<ext>`),
//!   which the scan names without reading: the library reads its headers
//!   the same way, for its size, duration and tracks;
//! - not the files the scan does not take for recordings, nor journals
//!   whose recording is gone, nor the empty file that holds the name of a
//!   conversion while it is written.
//!
//! Interrupted recordings are listed from their headers alone, like the
//! others: the checksums of their journals, which take a read of the
//! whole file, are left to the recovery report. One another program is
//! still writing (a second Open Record) is listed as being recorded.
//!
//! The folders are the truth: nothing is cached. Paths reach the UI,
//! never the logs.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{
    Library, LibraryEntry, LibraryError, LibraryState, RecordingLibrary,
};
use openrecord_application::ports::recovery::{
    display_name, Content, RecoveryPort, SessionScan, SessionStatus, TrackKind, UnrecoverableReason,
};
use tracing::{info, warn};

use crate::adapter::{FileRecovery, RecoveryConfig};
use crate::scanner::probe_file;

/// The extension a conversion adds to its file's name while it writes it
/// (the remux of ADR-0122): the name itself is an empty file until then.
const CONVERTING_EXTENSION: &str = "partial";

/// Lists recordings folders with a [`FileRecovery`] scanner of its own.
#[derive(Debug, Clone)]
pub struct FileRecordingLibrary {
    recovery: FileRecovery,
}

impl Default for FileRecordingLibrary {
    /// The default limits of a scan, reading headers only.
    fn default() -> Self {
        Self::new(FileRecovery::new(RecoveryConfig {
            verify_checksums: false,
            ..RecoveryConfig::default()
        }))
    }
}

impl FileRecordingLibrary {
    /// Lists folders with `recovery`'s scanner and its limits.
    #[must_use]
    pub fn new(recovery: FileRecovery) -> Self {
        Self { recovery }
    }
}

impl RecordingLibrary for FileRecordingLibrary {
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        let scan = self.recovery.scan(folder, in_progress).map_err(|error| {
            warn!("the recordings folder could not be listed");
            LibraryError::Scan(error.to_string())
        })?;
        let limits = self.recovery.config().walk_limits();
        let mut entries = Vec::new();
        for session in &scan.sessions {
            if let Some(entry) = recording_entry(session) {
                entries.push(entry);
            }
            entries.extend(session.outputs.iter().map(|copy| {
                let (fingerprint, content) = probe_file(&limits, copy);
                copy_entry(
                    copy,
                    session,
                    fingerprint.map(|file| (file.len, file.modified)),
                    content.as_ref(),
                )
            }));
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
/// without its file, the name a conversion took.
fn recording_entry(session: &SessionScan) -> Option<LibraryEntry> {
    let state = match session.status {
        SessionStatus::NotARecording
        | SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing) => return None,
        SessionStatus::Unrecoverable(UnrecoverableReason::Empty) if is_being_converted(session) => {
            return None;
        }
        SessionStatus::Clean => LibraryState::Complete,
        SessionStatus::Whole | SessionStatus::Recoverable if is_being_written(session) => {
            LibraryState::Recording
        }
        SessionStatus::Whole | SessionStatus::Recoverable => LibraryState::Interrupted,
        SessionStatus::Unrecoverable(reason) => LibraryState::Unreadable(reason),
        SessionStatus::InProgress => LibraryState::Recording,
        SessionStatus::NewerVersion { .. } => LibraryState::NewerVersion,
    };
    let media = session.fingerprints.media;
    let mut entry = described(
        &session.media,
        session.media_name(),
        state,
        session.recoverable.as_ref(),
    );
    entry.bytes = media.map(|media| media.len);
    entry.modified = media.and_then(|media| media.modified);
    // Complete without fragments to describe: a recording finished in
    // place as classic MP4 (ADR-0264). Its duration and tracks are in a
    // classic moov, which the scan does not read.
    if state == LibraryState::Complete
        && session.recoverable.is_none()
        && entry.container == Some(Container::FMp4)
    {
        entry.container = Some(Container::Mp4);
    }
    Some(entry)
}

/// Whether the empty file of `session` only holds the name of a
/// conversion: its data is, or was when the conversion was killed, in the
/// unfinished file next to it.
fn is_being_converted(session: &SessionScan) -> bool {
    let mut unfinished = session.media.clone().into_os_string();
    unfinished.push(".");
    unfinished.push(CONVERTING_EXTENSION);
    session.journal.is_none() && Path::new(&unfinished).is_file()
}

/// Whether a program still writes the recording of `session`, whose
/// journal is not finished: opening it while refusing writers fails then.
/// A finished journal is never asked about, since the file may be opened
/// again to be finished in place (ADR-0264).
#[cfg(windows)]
fn is_being_written(session: &SessionScan) -> bool {
    use std::os::windows::fs::OpenOptionsExt;

    use openrecord_application::ports::recovery::JournalFinding;

    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let unfinished = matches!(
        session.journal_finding,
        JournalFinding::Valid {
            finalized: false,
            ..
        }
    );
    unfinished
        && std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(&session.media)
            .is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// Other systems do not say who has a file open for writing, and the
/// library does not delete there (ADR-0228).
#[cfg(not(windows))]
fn is_being_written(_session: &SessionScan) -> bool {
    false
}

/// The entry of a repaired copy of `session`'s recording, with its
/// length and modification time when it could be opened and what its
/// headers say it holds.
fn copy_entry(
    copy: &Path,
    session: &SessionScan,
    file: Option<(u64, Option<SystemTime>)>,
    content: Option<&Content>,
) -> LibraryEntry {
    let mut entry = described(
        copy,
        display_name(copy),
        LibraryState::RepairedCopy,
        content,
    );
    entry.bytes = file.map(|(len, _)| len);
    entry.modified = file.and_then(|(_, modified)| modified);
    entry.copy_of = Some(session.media.clone());
    entry
}

/// An entry for `path` with what `content` says it holds; no length,
/// time or source yet.
fn described(
    path: &Path,
    name: String,
    state: LibraryState,
    content: Option<&Content>,
) -> LibraryEntry {
    let count = |kind: TrackKind| {
        content.map_or(0, |content| {
            content
                .tracks
                .iter()
                .filter(|track| track.kind == kind)
                .count()
        })
    };
    LibraryEntry {
        path: path.to_path_buf(),
        name,
        container: container_of(path, content),
        bytes: None,
        modified: None,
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
    }
}

/// The container of `path`: its extension, and for MP4 whether its
/// headers hold fragments (one whose headers were not read counts as
/// fragmented: Open Record records and repairs fragmented MP4).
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
    //! with the real scanner in `tests/library.rs`.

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
        let entry = |bytes| {
            let mut entry = described(
                Path::new("a.mp4"),
                "a.mp4".into(),
                LibraryState::RepairedCopy,
                None,
            );
            entry.bytes = bytes;
            entry
        };
        let library = Library {
            folder: PathBuf::new(),
            entries: vec![entry(Some(5)), entry(None), entry(Some(u64::MAX))],
            unreadable_folders: 0,
        };
        assert_eq!(library.total_bytes(), u64::MAX);
    }
}
