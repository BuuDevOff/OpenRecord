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
//! - each classic MP4 or MOV file Open Record wrote that has no journal:
//!   a conversion next to its recording, and a recording moved or renamed
//!   without its journal, which the scan has nothing to say about;
//! - not the other files the scan does not take for recordings, nor
//!   journals whose recording is gone, nor the empty file that holds the
//!   name of a conversion while it is written.
//!
//! A classic file's duration and tracks are read from its `moov`
//! ([`crate::classic`]), which the scan does not look into. Each entry
//! says whether Open Record made its file (ADR-0354): it has a journal,
//! or it holds the mark its muxers leave ([`crate::origin`]).
//!
//! Interrupted recordings are listed from their headers alone, like the
//! others: the checksums of their journals, which take a read of the
//! whole file, are left to the recovery report. One another program is
//! still writing (a second Open Record) is listed as being recorded.
//!
//! The folders are the truth. With a [`LibraryIndex`]
//! ([`FileRecordingLibrary::with_index`], ADR-0322), a finished recording
//! or a repaired copy whose length, modification time and journal are
//! those of the last list is taken from the index instead of being read
//! again, and the index is given what this list found. One changed within
//! the scanner's recent window is read each time. Paths reach the UI,
//! never the logs.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use openrecord_application::ports::library_index::{IndexedRecording, LibraryIndex};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{
    Library, LibraryEntry, LibraryError, LibraryState, RecordingLibrary,
};
use openrecord_application::ports::recovery::{
    display_name, Content, FileFingerprint, RecoveryError, SessionScan, SessionStatus, TrackKind,
    UnrecoverableReason,
};
use tracing::{info, warn};

use crate::adapter::{FileRecovery, RecoveryConfig};
use crate::classic::{read_classic, ClassicMovie};
use crate::origin::{brought_to, made_here};
use crate::scanner::{fingerprint_of, is_recent, probe_file};
use crate::walk::WalkLimits;

/// The extension a conversion adds to its file's name while it writes it
/// (the remux of ADR-0122): the name itself is an empty file until then.
const CONVERTING_EXTENSION: &str = "partial";

/// Lists recordings folders with a [`FileRecovery`] scanner of its own.
#[derive(Debug, Clone)]
pub struct FileRecordingLibrary {
    recovery: FileRecovery,
    index: Option<Arc<dyn LibraryIndex>>,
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
        Self {
            recovery,
            index: None,
        }
    }

    /// The same, keeping what it reads of the finished recordings in
    /// `index` and reading again only those that changed.
    #[must_use]
    pub fn with_index(mut self, index: Arc<dyn LibraryIndex>) -> Self {
        self.index = Some(index);
        self
    }
}

/// Why `folder`, which the scan refused with `error`, is not listed.
fn not_listed(folder: &Path, error: &RecoveryError) -> LibraryError {
    let RecoveryError::DirectoryUnreadable { kind, .. } = error else {
        return LibraryError::Scan(error.to_string());
    };
    let gone = matches!(kind, io::ErrorKind::NotFound | io::ErrorKind::NotADirectory);
    match kind {
        io::ErrorKind::PermissionDenied => LibraryError::Denied,
        // A drive or a share that is away has no folder above either.
        _ if folder.ancestors().skip(1).any(is_folder) && gone => LibraryError::Missing,
        _ if gone || !is_folder(folder) => LibraryError::Unreachable,
        _ => LibraryError::Scan(error.to_string()),
    }
}

/// Whether `error` is worth a report. A folder not made yet, as before the
/// first recording, a drive unplugged and a folder closed to this user are
/// not: the screen says what to do.
fn is_fault(error: &LibraryError) -> bool {
    matches!(error, LibraryError::Scan(_))
}

/// Whether `folder` names a folder that is there.
fn is_folder(folder: &Path) -> bool {
    !folder.as_os_str().is_empty() && folder.is_dir()
}

/// What the index keeps, by path.
type Kept = HashMap<PathBuf, IndexedRecording>;

/// Whether `kept` was read from the file and the journal as they are now.
/// One kept without its duration is read again: a list made before the
/// library read classic files left it out.
fn is_unchanged(
    kept: &IndexedRecording,
    file: FileFingerprint,
    journal: Option<FileFingerprint>,
) -> bool {
    file.modified.is_some()
        && kept.entry.bytes == Some(file.len)
        && kept.entry.modified == file.modified
        && kept.entry.duration.is_some()
        && kept.journal == journal
}

/// A list being made: its entries, and those the index can keep.
#[derive(Debug, Default)]
struct Listing {
    entries: Vec<LibraryEntry>,
    indexed: Vec<IndexedRecording>,
}

impl Listing {
    /// List what `kept` says of a recording that did not change.
    fn keep(&mut self, kept: &IndexedRecording) {
        self.entries.push(kept.entry.clone());
        self.indexed.push(kept.clone());
    }

    /// List a recording the scan read. `limits` bound the reading of a
    /// video `brought` from another program.
    fn session(&mut self, session: &SessionScan, brought: bool, limits: &WalkLimits) {
        let classic = classic_of(session);
        let foreign = session.status == SessionStatus::NotARecording
            && !classic.as_ref().is_some_and(|movie| movie.ours);
        let entry = if foreign && brought {
            Some(brought_entry(session, classic.as_ref(), limits))
        } else {
            recording_entry(session, classic.as_ref())
        };
        let Some(entry) = entry else {
            return;
        };
        let journal = session.fingerprints.journal;
        if entry.state == LibraryState::Complete
            && !session.recently_modified
            && journal.is_some() == session.journal.is_some()
        {
            self.indexed.push(IndexedRecording {
                entry: entry.clone(),
                journal,
            });
        }
        self.entries.push(entry);
    }
}

impl RecordingLibrary for FileRecordingLibrary {
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        let now = SystemTime::now();
        let kept: Kept = self.index.as_ref().map_or_else(Kept::new, |index| {
            index
                .recordings(folder)
                .into_iter()
                .map(|recording| (recording.entry.path.clone(), recording))
                .collect()
        });
        let known = |path: &Path, file, journal| {
            kept.get(path).is_some_and(|kept| {
                kept.entry.copy_of.is_none() && is_unchanged(kept, file, journal)
            })
        };
        let (scan, unchanged) = self
            .recovery
            .scan_unknown(folder, in_progress, now, &known)
            .map_err(|error| {
                let error = not_listed(folder, &error);
                if is_fault(&error) {
                    warn!("the recordings folder could not be listed");
                } else {
                    info!("the recordings folder is not there to be listed");
                }
                error
            })?;
        let mut listing = Listing::default();
        for recording in &unchanged {
            if let Some(kept) = kept.get(&recording.media) {
                listing.keep(kept);
            }
            for copy in &recording.outputs {
                self.copy(copy, &recording.media, &kept, now, &mut listing);
            }
        }
        let limits = self.recovery.config().walk_limits();
        for session in &scan.sessions {
            let brought = brought_to(folder, &session.media).is_some();
            listing.session(session, brought, &limits);
            for copy in &session.outputs {
                self.copy(copy, &session.media, &kept, now, &mut listing);
            }
        }
        let Listing {
            mut entries,
            indexed,
        } = listing;
        if let Some(index) = &self.index {
            index.replace(folder, indexed);
        }
        // Said of every entry, those of the index too: it is where the file
        // is that counts, and the index keeps what is in it.
        for entry in entries.iter_mut().filter(|entry| !entry.made_here) {
            entry.brought = brought_to(folder, &entry.path);
        }
        entries.sort_by(|a, b| {
            (Reverse(a.modified), &a.name, &a.path).cmp(&(Reverse(b.modified), &b.name, &b.path))
        });
        info!(
            entries = entries.len(),
            unchanged = unchanged.len(),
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

impl FileRecordingLibrary {
    /// List the repaired copy `copy` of `source`, from `kept` when it did
    /// not change.
    fn copy(
        &self,
        copy: &Path,
        source: &Path,
        kept: &Kept,
        now: SystemTime,
        listing: &mut Listing,
    ) {
        let unchanged = kept.get(copy).filter(|kept| {
            kept.entry.copy_of.as_deref() == Some(source)
                && fingerprint_of(copy).is_some_and(|file| is_unchanged(kept, file, None))
        });
        if let Some(kept) = unchanged {
            listing.keep(kept);
            return;
        }
        let config = self.recovery.config();
        let (file, content) = probe_file(&config.walk_limits(), copy);
        let content = content.or_else(|| Some(read_classic(copy)?.content));
        let entry = copy_entry(copy, source, file, content.as_ref());
        if content.is_some() && !is_recent(file, config.recent_window, now) {
            listing.indexed.push(IndexedRecording {
                entry: entry.clone(),
                journal: None,
            });
        }
        listing.entries.push(entry);
    }
}

/// What the classic MP4 or MOV file of `session` holds, when the scan had
/// nothing to say about its content.
fn classic_of(session: &SessionScan) -> Option<ClassicMovie> {
    let unread = session.recoverable.is_none()
        && matches!(
            session.status,
            SessionStatus::Clean | SessionStatus::NotARecording
        );
    let classic = matches!(
        container_of(&session.media, None),
        Some(Container::FMp4 | Container::Mov)
    );
    (unread && classic)
        .then(|| read_classic(&session.media))
        .flatten()
}

/// The entry of a scanned recording, with what its `classic` movie holds
/// if it is one, or `None` when it is not one to list: a file neither the
/// scan nor its movie takes for a recording, a journal without its file,
/// the name a conversion took.
fn recording_entry(session: &SessionScan, classic: Option<&ClassicMovie>) -> Option<LibraryEntry> {
    let state = match session.status {
        SessionStatus::NotARecording if classic.is_some_and(|movie| movie.ours) => {
            LibraryState::Complete
        }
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
        session
            .recoverable
            .as_ref()
            .or(classic.map(|movie| &movie.content)),
    );
    entry.bytes = media.map(|media| media.len);
    entry.modified = media.and_then(|media| media.modified);
    // Only Open Record writes journals, and only its own outputs are named
    // as being written; for any other file, what is in it says.
    entry.made_here = session.journal.is_some()
        || state == LibraryState::Recording
        || classic.map_or_else(|| made_here(&session.media), |movie| movie.ours);
    // Complete without fragments to describe: a recording finished in
    // place as classic MP4 (ADR-0264), even when its moov is not read.
    if state == LibraryState::Complete
        && session.recoverable.is_none()
        && entry.container == Some(Container::FMp4)
    {
        entry.container = Some(Container::Mp4);
    }
    Some(entry)
}

/// The entry of a video of another program kept among the clips
/// (ADR-0428): whole as soon as its tracks can be read. It has no journal,
/// so nothing says it was cut short.
fn brought_entry(
    session: &SessionScan,
    classic: Option<&ClassicMovie>,
    limits: &WalkLimits,
) -> LibraryEntry {
    let probed = (session.recoverable.is_none() && classic.is_none())
        .then(|| probe_file(limits, &session.media).1)
        .flatten();
    let content = session
        .recoverable
        .as_ref()
        .or(classic.map(|movie| &movie.content))
        .or(probed.as_ref());
    let state = if content.is_some() {
        LibraryState::Complete
    } else {
        LibraryState::Unreadable(UnrecoverableReason::HeaderDamaged)
    };
    let mut entry = described(&session.media, session.media_name(), state, content);
    let media = session.fingerprints.media;
    entry.bytes = media.map(|media| media.len);
    entry.modified = media.and_then(|media| media.modified);
    entry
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

/// The entry of a repaired copy of the recording `source`, with its
/// length and modification time when it could be opened and what its
/// headers say it holds.
fn copy_entry(
    copy: &Path,
    source: &Path,
    file: Option<FileFingerprint>,
    content: Option<&Content>,
) -> LibraryEntry {
    let mut entry = described(
        copy,
        display_name(copy),
        LibraryState::RepairedCopy,
        content,
    );
    entry.bytes = file.map(|file| file.len);
    entry.modified = file.and_then(|file| file.modified);
    entry.copy_of = Some(source.to_path_buf());
    entry.made_here = made_here(copy);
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
        made_here: false,
        brought: None,
        pixels: None,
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
    fn a_folder_not_made_yet_is_not_a_fault() {
        let folder = std::env::temp_dir().join("openrecord-library-not-made-yet");
        let unreadable = |kind| RecoveryError::DirectoryUnreadable {
            name: "recordings".into(),
            kind,
        };
        let missing = not_listed(&folder, &unreadable(io::ErrorKind::NotFound));
        assert_eq!(missing, LibraryError::Missing);
        assert!(!is_fault(&missing));
        assert!(is_fault(&LibraryError::Scan("a bad sector".into())));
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
