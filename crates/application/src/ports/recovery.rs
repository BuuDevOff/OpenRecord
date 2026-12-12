//! Recovery ports (ADR-0013, ADR-0025).
//!
//! [`RecoveryJournal`] records a recording's progress while it is written.
//! [`RecoveryPort`] looks at a directory after a crash: it finds the
//! recordings, checks each one against its journal, and says in plain
//! words what can be recovered.
//!
//! # Threading
//!
//! [`RecoveryPort`] is synchronous and blocking. A scan reads every box
//! header of every recording in the directory, which takes time on large
//! files and slow disks, so it is called from a background thread, never
//! from the UI thread.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use thiserror::Error;

use crate::ports::muxing::{Checkpoint, MuxSummary};

/// Durable record of a recording's progress, kept next to the recording
/// so that a later run can tell how much of it is sound.
///
/// Invariant: a record marked durable never claims more than the
/// recording file already holds on stable storage. The caller syncs the
/// container before passing `durable = true`.
pub trait RecoveryJournal: Send + fmt::Debug {
    /// The container holds `checkpoint` in complete units. With `durable`,
    /// the container was synced first, and the journal syncs this record
    /// before returning.
    fn checkpoint(&mut self, checkpoint: &Checkpoint, durable: bool) -> io::Result<()>;

    /// The container was finished cleanly with `summary`. With `durable`,
    /// the container was synced first, and the journal syncs this record.
    fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> io::Result<()>;
}

/// Length and modification time of a file, as seen when it was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFingerprint {
    /// Length in bytes.
    pub len: u64,
    /// Last modification time, when the platform reports one.
    pub modified: Option<SystemTime>,
}

/// Fingerprints of the files of a session, when they could be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fingerprints {
    /// The recording.
    pub media: Option<FileFingerprint>,
    /// Its journal.
    pub journal: Option<FileFingerprint>,
}

/// What a track carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackKind {
    /// Video.
    Video,
    /// Audio.
    Audio,
    /// Anything else (subtitles, metadata).
    Other,
}

/// What one track holds in a recording, or in part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackContent {
    /// Track identifier in the file.
    pub track_id: u32,
    /// What the track carries.
    pub kind: TrackKind,
    /// Four-character code of the track's sample entry (`av01`, `avc1`,
    /// `Opus`…), as a label only.
    pub codec: String,
    /// Complete samples.
    pub samples: u64,
    /// Media time the samples cover, from the start of the track.
    pub duration: Duration,
}

/// What a recording holds up to a fragment boundary.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Content {
    /// Bytes from the start of the file: the header and the fragments.
    pub bytes: u64,
    /// Complete fragments.
    pub fragments: u64,
    /// Samples of all tracks together.
    pub samples: u64,
    /// Duration of the longest track.
    pub duration: Duration,
    /// Each track, in the order the file declares them.
    pub tracks: Vec<TrackContent>,
}

/// What the journal next to a recording says, if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalFinding {
    /// The recording has no journal.
    Missing,
    /// The journal exists but was not read: the recording is in progress.
    NotRead,
    /// The journal was read and used.
    Valid {
        /// It ends with the record of a clean stop.
        finalized: bool,
        /// A complete record after the valid ones is damaged; the valid
        /// records before it were used.
        damaged_record: bool,
    },
    /// The journal has no valid header and was ignored.
    Corrupt,
    /// The journal could not be read (an I/O error, or far larger than a
    /// journal can be) and was ignored.
    Unreadable,
    /// The journal names a different file and was ignored.
    NamesOtherFile,
    /// The journal describes a container recovery does not handle.
    UnsupportedContainer(String),
    /// The journal was written by a newer version of Open Record.
    NewerVersion {
        /// The journal's format version.
        version: u32,
    },
}

/// Why nothing of a recording can be recovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnrecoverableReason {
    /// The journal exists but the recording file does not.
    MediaMissing,
    /// The recording file could not be opened or read.
    Unreadable,
    /// The recording file is empty.
    Empty,
    /// The file ends, or holds blank space, before its header is complete.
    HeaderIncomplete,
    /// The file header is malformed.
    HeaderDamaged,
    /// The file is an MP4 without fragments, or with samples in its header.
    NotFragmented,
    /// The header is complete but no fragment is.
    NoCompleteFragment,
    /// The journal describes a container recovery does not handle.
    UnsupportedContainer,
}

impl fmt::Display for UnrecoverableReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MediaMissing => "the recording file is missing",
            Self::Unreadable => "the recording file could not be read",
            Self::Empty => "the file is empty",
            Self::HeaderIncomplete => "the file ends before its header was completely written",
            Self::HeaderDamaged => "the file header is damaged",
            Self::NotFragmented => "the file is not a fragmented recording",
            Self::NoCompleteFragment => "no fragment was completely written",
            Self::UnsupportedContainer => "the recording uses a format recovery does not handle",
        })
    }
}

/// Where a recording stands after a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStatus {
    /// Finished cleanly and intact; nothing to do.
    Clean,
    /// Every byte is whole, but the recording was not finished cleanly
    /// (a crash at a fragment boundary, a cancelled recording), or its
    /// journal cannot vouch for it.
    Whole,
    /// Complete fragments can be copied to a new file; the end of the file
    /// is cut, damaged or blank.
    Recoverable,
    /// Nothing can be recovered.
    Unrecoverable(UnrecoverableReason),
    /// The journal was written by a newer version of Open Record and is
    /// left alone.
    NewerVersion {
        /// The journal's format version.
        version: u32,
    },
    /// The caller is recording to this file right now; it was not read.
    InProgress,
    /// An MP4 that Open Record did not write; it is ignored.
    NotARecording,
}

/// Why a fragment was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defect {
    /// A box size is impossible: zero, smaller than its header, or past
    /// the end of the box holding it.
    BoxSize,
    /// A box of a type that does not belong there.
    UnexpectedBox,
    /// A fragment header far larger than any recording writes.
    TooLarge,
    /// The fragment's number does not follow the previous fragment's.
    OutOfSequence,
    /// A track fragment names a track the file does not declare.
    UnknownTrack,
    /// The fields of the fragment header are malformed or inconsistent.
    MalformedHeader,
    /// The sample data the header describes does not match the data box.
    DataLayout,
    /// The fragment index at the end of the file is malformed.
    Index,
}

impl fmt::Display for Defect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BoxSize => "a box has an impossible size",
            Self::UnexpectedBox => "it holds a box that does not belong there",
            Self::TooLarge => "its header is far larger than any recording writes",
            Self::OutOfSequence => "its number does not follow the previous fragment",
            Self::UnknownTrack => "it names a track the file does not declare",
            Self::MalformedHeader => "its header is malformed",
            Self::DataLayout => "its sample data does not match its header",
            Self::Index => "the fragment index is malformed",
        })
    }
}

/// Why the check of a recording stopped where it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The file ends exactly after a complete fragment (or after a valid
    /// fragment index).
    EndOfFile,
    /// The file ends in the middle of a box.
    Cut,
    /// Fragment `fragment` (counted from 1) is damaged; nothing from it on
    /// is used.
    Damaged {
        /// The damaged fragment, counted from 1.
        fragment: u64,
        /// What is wrong with it.
        defect: Defect,
    },
    /// The file holds blank (zero) bytes where the next box should start,
    /// as a file extended but never written leaves after a power cut.
    Unwritten,
}

/// What a lost tail is known from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostBasis {
    /// The header of the cut fragment, which was complete.
    CutFragmentHeader,
    /// The journal's last record.
    Journal,
    /// Nothing tells the duration.
    Unknown,
}

/// What is known to be lost at the end of a recording. Always a lower
/// bound: frames still in the encoder or the muxer at the crash never
/// reached the file at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LostTail {
    /// Bytes after the recoverable prefix.
    pub bytes_after_prefix: u64,
    /// At least this much media time is lost, when something tells.
    pub at_least: Option<Duration>,
    /// Where `at_least` comes from.
    pub basis: LostBasis,
}

/// Something about a recording worth telling the user. `Display` gives a
/// plain English sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryProblem {
    /// The file ends in the middle of a fragment.
    Truncated {
        /// Bytes after the last complete fragment.
        bytes: u64,
    },
    /// A fragment is damaged; it and everything after it are not used.
    Damaged {
        /// The damaged fragment, counted from 1.
        fragment: u64,
        /// What is wrong with it.
        defect: Defect,
        /// Bytes from the damaged fragment to the end of the file.
        bytes: u64,
    },
    /// Blank space where the next fragment should start.
    Unwritten {
        /// Bytes from the blank space to the end of the file.
        bytes: u64,
    },
    /// A track's timeline jumps forward between two fragments.
    TimelineGap {
        /// The track.
        track_id: u32,
        /// The fragment where the jump is, counted from 1.
        fragment: u64,
        /// How far it jumps.
        gap: Duration,
    },
    /// A track's timeline goes back between two fragments.
    TimelineOverlap {
        /// The track.
        track_id: u32,
        /// The fragment where it goes back, counted from 1.
        fragment: u64,
        /// How far it goes back.
        overlap: Duration,
    },
    /// More timeline jumps than are listed.
    MoreTimelineChanges {
        /// How many more.
        count: u64,
    },
    /// The journal has no valid header and was ignored.
    JournalCorrupt,
    /// The journal could not be read and was ignored.
    JournalUnreadable,
    /// A complete journal record is damaged; the records before it were
    /// used.
    JournalDamagedRecord,
    /// The journal names a different file and was ignored.
    JournalNamesOtherFile,
    /// The journal says more was synced to disk than the file holds.
    JournalAheadOfFile,
    /// The journal's last synced point is not where the file's fragments
    /// end, or its counts differ; the file was trusted.
    JournalDisagrees,
    /// The end of what is recoverable was written but never confirmed as
    /// synced to disk.
    NotConfirmed {
        /// Media time after the last confirmed point.
        duration: Duration,
    },
    /// The recording was finished cleanly, but the file no longer matches
    /// its final journal record.
    FinishedButChanged,
    /// The file is intact but lasts a different time than its journal
    /// recorded.
    DurationDiffers {
        /// What the journal recorded.
        journal: Duration,
        /// What the file holds.
        file: Duration,
    },
    /// The recording or its journal changed very recently.
    RecentlyModified,
    /// An earlier repair was interrupted and left unfinished files.
    InterruptedRepair {
        /// How many.
        files: usize,
    },
    /// The recording file could not be read.
    MediaUnreadable {
        /// What the operating system said.
        kind: io::ErrorKind,
    },
}

impl fmt::Display for RecoveryProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated { bytes } => write!(
                f,
                "The file ends in the middle of a fragment: the last {} were not complete.",
                plain_bytes(*bytes)
            ),
            Self::Damaged {
                defect: Defect::Index,
                bytes,
                ..
            } => write!(
                f,
                "The fragment index at the end of the file is damaged; its {} are not used. \
                 Every fragment before it is complete.",
                plain_bytes(*bytes)
            ),
            Self::Damaged {
                fragment,
                defect,
                bytes,
            } => write!(
                f,
                "Fragment {fragment} is damaged ({defect}); it and everything after it, {}, \
                 cannot be used.",
                plain_bytes(*bytes)
            ),
            Self::Unwritten { bytes } => write!(
                f,
                "The file holds blank space where the next fragment should start; the last {} \
                 cannot be used.",
                plain_bytes(*bytes)
            ),
            Self::TimelineGap {
                track_id,
                fragment,
                gap,
            } => write!(
                f,
                "Track {track_id} skips {} at fragment {fragment}.",
                plain_duration(*gap)
            ),
            Self::TimelineOverlap {
                track_id,
                fragment,
                overlap,
            } => write!(
                f,
                "Track {track_id} goes back {} at fragment {fragment}.",
                plain_duration(*overlap)
            ),
            Self::MoreTimelineChanges { count } => {
                write!(f, "The timeline jumps {count} more times.")
            }
            Self::JournalCorrupt
            | Self::JournalUnreadable
            | Self::JournalDamagedRecord
            | Self::JournalNamesOtherFile
            | Self::JournalAheadOfFile
            | Self::JournalDisagrees
            | Self::FinishedButChanged
            | Self::RecentlyModified => f.write_str(self.fixed_sentence()),
            Self::NotConfirmed { duration } => write!(
                f,
                "The last {} were written but not confirmed as saved to disk; they may show \
                 damage if the computer lost power.",
                plain_duration(*duration)
            ),
            Self::DurationDiffers { journal, file } => write!(
                f,
                "The file lasts {}, but its journal recorded {}.",
                plain_duration(*file),
                plain_duration(*journal)
            ),
            Self::InterruptedRepair { files } => write!(
                f,
                "An earlier repair was interrupted and left {files} unfinished {}; the next \
                 repair removes {}.",
                if *files == 1 { "file" } else { "files" },
                if *files == 1 { "it" } else { "them" }
            ),
            Self::MediaUnreadable { kind } => write!(f, "The file could not be read ({kind})."),
        }
    }
}

impl RecoveryProblem {
    /// The sentence of a problem that carries no value.
    fn fixed_sentence(&self) -> &'static str {
        match self {
            Self::JournalCorrupt => {
                "The recovery journal is damaged and was ignored; the file was checked on its own."
            }
            Self::JournalUnreadable => {
                "The recovery journal could not be read and was ignored; the file was checked on \
                 its own."
            }
            Self::JournalDamagedRecord => {
                "Part of the recovery journal is damaged; only the records before the damage were \
                 used."
            }
            Self::JournalNamesOtherFile => {
                "The recovery journal names a different file and was ignored; the file was \
                 checked on its own."
            }
            Self::JournalAheadOfFile => {
                "The recovery journal says more was saved to disk than the file now holds; the \
                 disk may have lost data."
            }
            Self::JournalDisagrees => {
                "The recovery journal does not match the file; the file was checked on its own."
            }
            Self::FinishedButChanged => {
                "The recording was stopped cleanly, but the file no longer matches what was \
                 written; it may have been cut or changed since."
            }
            Self::RecentlyModified => {
                "This file changed a few seconds ago and may still be recording."
            }
            _ => "",
        }
    }
}

/// One recording found by a scan, with its journal, what can be recovered
/// and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionScan {
    /// The recording file (it may be missing).
    pub media: PathBuf,
    /// Its journal, when one exists.
    pub journal: Option<PathBuf>,
    /// Where the recording stands.
    pub status: SessionStatus,
    /// What the journal says.
    pub journal_finding: JournalFinding,
    /// Lengths and modification times when the files were read.
    pub fingerprints: Fingerprints,
    /// What a repair can keep: the header and every complete fragment.
    pub recoverable: Option<Content>,
    /// The part of `recoverable` the journal confirms as synced to disk.
    pub confirmed: Option<Content>,
    /// Why the check stopped where it did.
    pub stop: Option<StopReason>,
    /// What is known to be lost at the end.
    pub lost: Option<LostTail>,
    /// Earlier repaired copies of this recording.
    pub outputs: Vec<PathBuf>,
    /// Unfinished files of an interrupted repair.
    pub leftovers: Vec<PathBuf>,
    /// The recording or its journal changed within the recent window; it
    /// may still be recording.
    pub recently_modified: bool,
    /// Everything worth telling, in plain words.
    pub problems: Vec<RecoveryProblem>,
}

impl SessionScan {
    /// The recording's file name, for display.
    #[must_use]
    pub fn media_name(&self) -> String {
        display_name(&self.media)
    }
}

/// Everything a scan of one directory found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecoveryScan {
    /// The directory scanned.
    pub directory: PathBuf,
    /// Recordings, sorted by file name.
    pub sessions: Vec<SessionScan>,
    /// Unfinished repair files that belong to no recording. They are
    /// reported, never deleted.
    pub orphan_leftovers: Vec<PathBuf>,
}

/// Why a recovery operation failed. Messages name files by their file
/// name only.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecoveryError {
    /// The directory could not be listed.
    #[error("the folder \"{name}\" could not be read ({kind})")]
    DirectoryUnreadable {
        /// The folder's name.
        name: String,
        /// What the operating system said.
        kind: io::ErrorKind,
    },
}

/// Finds and checks recordings left behind by a crash.
///
/// Blocking: call it from a background thread, never from the UI thread.
pub trait RecoveryPort: Send + Sync {
    /// Look at every recording in `directory` (not its subdirectories).
    /// The files in `in_progress` are being recorded right now: they are
    /// reported as such and not read. A scan never creates, renames or
    /// writes any file.
    fn scan(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
    ) -> Result<RecoveryScan, RecoveryError>;
}

/// The last component of `path`, for messages that must not show where
/// the user keeps files.
#[must_use]
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// A byte count in decimal units: `512 bytes`, `1.5 KB`, `412 KB`,
/// `2.3 MB`.
#[must_use]
pub fn plain_bytes(bytes: u64) -> String {
    const UNITS: [(&str, u64); 4] = [
        ("KB", 1_000),
        ("MB", 1_000_000),
        ("GB", 1_000_000_000),
        ("TB", 1_000_000_000_000),
    ];
    if bytes < 1_000 {
        return if bytes == 1 {
            "1 byte".to_owned()
        } else {
            format!("{bytes} bytes")
        };
    }
    let mut index = UNITS
        .iter()
        .rposition(|&(_, unit)| bytes >= unit)
        .unwrap_or(0);
    loop {
        let (name, unit) = UNITS[index];
        let (bytes, unit) = (u128::from(bytes), u128::from(unit));
        let tenths = (bytes * 10 + unit / 2) / unit;
        if tenths < 100 {
            return format!("{}.{} {name}", tenths / 10, tenths % 10);
        }
        let whole = (bytes + unit / 2) / unit;
        if whole < 1_000 || index + 1 == UNITS.len() {
            return format!("{whole} {name}");
        }
        index += 1;
    }
}

/// A media duration in plain words: `1.8 s`, `42 s`, `2 min 05 s`,
/// `1 h 02 min`.
#[must_use]
pub fn plain_duration(duration: Duration) -> String {
    let tenths = (duration.as_millis() + 50) / 100;
    if tenths < 100 {
        return format!("{}.{} s", tenths / 10, tenths % 10);
    }
    let seconds = (duration.as_millis() + 500) / 1_000;
    if seconds < 60 {
        format!("{seconds} s")
    } else if seconds < 3_600 {
        format!("{} min {:02} s", seconds / 60, seconds % 60)
    } else {
        let minutes = (seconds + 30) / 60;
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_counts_read_plainly() {
        assert_eq!(plain_bytes(0), "0 bytes");
        assert_eq!(plain_bytes(1), "1 byte");
        assert_eq!(plain_bytes(999), "999 bytes");
        assert_eq!(plain_bytes(1_000), "1.0 KB");
        assert_eq!(plain_bytes(1_540), "1.5 KB");
        assert_eq!(plain_bytes(412_300), "412 KB");
        assert_eq!(plain_bytes(999_700), "1.0 MB");
        assert_eq!(plain_bytes(2_340_000), "2.3 MB");
        assert_eq!(plain_bytes(45_000_000_000), "45 GB");
        assert_eq!(plain_bytes(u64::MAX), "18446744 TB");
    }

    #[test]
    fn durations_read_plainly() {
        assert_eq!(plain_duration(Duration::ZERO), "0.0 s");
        assert_eq!(plain_duration(Duration::from_millis(1_840)), "1.8 s");
        assert_eq!(plain_duration(Duration::from_millis(9_960)), "10 s");
        assert_eq!(plain_duration(Duration::from_secs(42)), "42 s");
        assert_eq!(plain_duration(Duration::from_secs(125)), "2 min 05 s");
        assert_eq!(plain_duration(Duration::from_secs(3_725)), "1 h 02 min");
    }

    #[test]
    fn problems_read_as_plain_sentences() {
        let cases = [
            (
                RecoveryProblem::Truncated { bytes: 412_000 },
                "The file ends in the middle of a fragment: the last 412 KB were not complete.",
            ),
            (
                RecoveryProblem::Damaged {
                    fragment: 3,
                    defect: Defect::DataLayout,
                    bytes: 2_000_000,
                },
                "Fragment 3 is damaged (its sample data does not match its header); it and \
                 everything after it, 2.0 MB, cannot be used.",
            ),
            (
                RecoveryProblem::Damaged {
                    fragment: 9,
                    defect: Defect::Index,
                    bytes: 120,
                },
                "The fragment index at the end of the file is damaged; its 120 bytes are not \
                 used. Every fragment before it is complete.",
            ),
            (
                RecoveryProblem::JournalCorrupt,
                "The recovery journal is damaged and was ignored; the file was checked on its \
                 own.",
            ),
            (
                RecoveryProblem::NotConfirmed {
                    duration: Duration::from_millis(1_800),
                },
                "The last 1.8 s were written but not confirmed as saved to disk; they may show \
                 damage if the computer lost power.",
            ),
            (
                RecoveryProblem::RecentlyModified,
                "This file changed a few seconds ago and may still be recording.",
            ),
            (
                RecoveryProblem::InterruptedRepair { files: 1 },
                "An earlier repair was interrupted and left 1 unfinished file; the next repair \
                 removes it.",
            ),
            (
                RecoveryProblem::TimelineGap {
                    track_id: 1,
                    fragment: 4,
                    gap: Duration::from_millis(500),
                },
                "Track 1 skips 0.5 s at fragment 4.",
            ),
            (
                RecoveryProblem::MediaUnreadable {
                    kind: io::ErrorKind::PermissionDenied,
                },
                "The file could not be read (permission denied).",
            ),
        ];
        for (problem, sentence) in cases {
            assert_eq!(problem.to_string(), sentence);
        }
        assert_eq!(
            UnrecoverableReason::NoCompleteFragment.to_string(),
            "no fragment was completely written"
        );
    }

    #[test]
    fn errors_name_files_only() {
        let error = RecoveryError::DirectoryUnreadable {
            name: display_name(Path::new("/home/someone/Videos/Recordings")),
            kind: io::ErrorKind::NotFound,
        };
        assert_eq!(
            error.to_string(),
            "the folder \"Recordings\" could not be read (entity not found)"
        );
        let scan = SessionScan {
            media: PathBuf::from("/home/someone/Videos/clip.mp4"),
            journal: None,
            status: SessionStatus::Clean,
            journal_finding: JournalFinding::Missing,
            fingerprints: Fingerprints::default(),
            recoverable: None,
            confirmed: None,
            stop: None,
            lost: None,
            outputs: Vec::new(),
            leftovers: Vec::new(),
            recently_modified: false,
            problems: Vec::new(),
        };
        assert_eq!(scan.media_name(), "clip.mp4");
    }
}
