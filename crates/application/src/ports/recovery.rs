//! Recovery ports (ADR-0013, ADR-0025).
//!
//! [`RecoveryJournal`] records a recording's progress while it is written.
//! [`RecoveryPort`] looks at a directory after a crash: it finds the
//! recordings, checks each one against its journal, and says in plain
//! words what can be recovered. It then copies what can be kept to a new
//! file ([`RepairOutput`]), checks a copy against its recording
//! ([`Validation`]), and, only when asked after a passing validation,
//! removes the recording and its journal ([`Discarded`]). A recording
//! nothing can be recovered from can be dismissed: a small marker next to
//! it says so, and later scans report it as [`Dismissal::Dismissed`]
//! instead of offering it again (ADR-0126).
//!
//! # Threading
//!
//! [`RecoveryPort`] is synchronous and blocking. A scan reads every box
//! header of every recording in the directory; a repair copies and a
//! validation reads whole recordings. That takes time on large files and
//! slow disks, so it is called from a background thread, never from the
//! UI thread. Long operations take a cancellation token.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use thiserror::Error;

use crate::cancellation::CancellationToken;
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
    /// Track identifier in the file: the MP4 track ID, or the Matroska
    /// track number.
    pub track_id: u32,
    /// What the track carries.
    pub kind: TrackKind,
    /// Four-character code of the track's sample entry (`av01`, `avc1`,
    /// `Opus`…), as a label only. A Matroska codec ID is shown as the
    /// same code (`V_AV1` as `av01`, `A_AAC` as `mp4a`).
    pub codec: String,
    /// Complete samples.
    pub samples: u64,
    /// Media time the samples cover, from the start of the track.
    pub duration: Duration,
}

/// What a recording holds up to a fragment boundary, or what a copy of
/// it holds when damaged fragments in the middle are left out
/// (ADR-0073). In a Matroska or WebM file a fragment is a cluster.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Content {
    /// Bytes from the start of the file: the header and the fragments.
    /// With fragments left out, the bytes of the copy that holds the rest.
    /// For Matroska, the recording's bytes up to the end of its last
    /// cluster: a repaired copy adds its `Cues` after them.
    pub bytes: u64,
    /// Complete fragments (Matroska clusters).
    pub fragments: u64,
    /// Samples of all tracks together.
    pub samples: u64,
    /// Duration of the longest track: where its timeline ends, gaps
    /// included.
    pub duration: Duration,
    /// The part of `duration` left out: the time the timeline jumps over
    /// where damaged fragments were left out. Zero when nothing is.
    pub left_out: Duration,
    /// Each track, in the order the file declares them.
    pub tracks: Vec<TrackContent>,
}

impl Content {
    /// The media time it holds: its duration without what is left out.
    #[must_use]
    pub fn held(&self) -> Duration {
        self.duration.saturating_sub(self.left_out)
    }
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
    /// The file is a classic MP4 or MOV whose `moov`, the index written
    /// when it is finished, is missing: its samples cannot be found
    /// (ADR-0070).
    MovieMissing,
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
            Self::MovieMissing => {
                "the file is a classic MP4 or MOV whose index is written only when it \
                 is finished, and that index was never written"
            }
            Self::NoCompleteFragment => "no fragment was completely written",
            Self::UnsupportedContainer => "the recording uses a format recovery does not handle",
        })
    }
}

/// Where a recording stands after a scan. `Display` gives a plain English
/// clause, such as "part of it can be recovered".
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
    /// An MP4 or Matroska file that Open Record did not write, as far as
    /// it tells without a journal; it is ignored.
    NotARecording,
}

impl SessionStatus {
    /// Whether a repair can copy its complete fragments to a new file, and
    /// a copy of it can be validated: `Whole` and `Recoverable` only.
    #[must_use]
    pub fn is_repairable(self) -> bool {
        matches!(self, Self::Whole | Self::Recoverable)
    }
}

impl fmt::Display for SessionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Clean => f.write_str("it is complete and was stopped cleanly"),
            Self::Whole => f.write_str("it is complete but was not stopped cleanly"),
            Self::Recoverable => f.write_str("part of it can be recovered"),
            Self::Unrecoverable(reason) => write!(f, "nothing can be recovered: {reason}"),
            Self::NewerVersion { version } => write!(
                f,
                "it was recorded by a newer version of Open Record (journal version {version})"
            ),
            Self::InProgress => f.write_str("it is being recorded"),
            Self::NotARecording => f.write_str("it is not an Open Record recording"),
        }
    }
}

/// What a scan found of the marker the user leaves when dismissing a
/// recording nothing can be recovered from (ADR-0126). The marker only
/// ever hides a recording that is still unrecoverable and whose files are
/// as they were when it was dismissed; anything else lists it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dismissal {
    /// No marker, or the recording was not read (it is being recorded).
    #[default]
    None,
    /// Dismissed by the user, and unchanged since: it is not offered
    /// again.
    Dismissed,
    /// Dismissed earlier, but the recording or its journal changed since,
    /// or it can be recovered now: it is listed again.
    Outdated,
    /// A marker that is damaged, cannot be read or names another file: it
    /// is ignored and left as it is.
    Unreadable,
    /// A marker written by a newer version of Open Record: it is ignored
    /// and left as it is.
    NewerVersion {
        /// The marker's format version.
        version: u32,
    },
}

impl Dismissal {
    /// Whether the recording is hidden from the report.
    #[must_use]
    pub fn is_dismissed(self) -> bool {
        self == Self::Dismissed
    }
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
    /// The fragment's bytes do not match the checksum its journal recorded
    /// when it was written (ADR-0073).
    Checksum,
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
            Self::Checksum => "its content does not match the checksum its journal recorded",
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
    /// Bytes after the last fragment that can be kept.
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
    /// Damaged or missing fragments in the middle of the file are left
    /// out; the complete fragments after them are kept (ADR-0073).
    LeftOut {
        /// The first fragment left out, counted from 1 as the recording
        /// numbered them.
        fragment: u64,
        /// How many fragments are left out, by their numbers.
        fragments: u64,
        /// What was found where fragment `fragment` should start.
        found: StopReason,
        /// Bytes left out.
        bytes: u64,
        /// How far the timeline jumps over them.
        duration: Duration,
        /// Whether the picture after them starts on a keyframe, when the
        /// file says.
        resumes_on_keyframe: Option<bool>,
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
    /// It was dismissed earlier, but it changed since or can be recovered
    /// now, so it is listed again (ADR-0126).
    DismissalOutdated,
    /// A dismissal marker next to it could not be used and was ignored
    /// (ADR-0126).
    DismissalIgnored,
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
            Self::LeftOut {
                fragment,
                fragments,
                found,
                bytes,
                duration,
                resumes_on_keyframe,
            } => left_out(
                f,
                (*fragment, *fragments, *found),
                *bytes,
                *duration,
                *resumes_on_keyframe,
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
            | Self::RecentlyModified
            | Self::DismissalOutdated
            | Self::DismissalIgnored => f.write_str(self.fixed_sentence()),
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
            Self::MediaUnreadable { kind } => unreadable(f, *kind),
        }
    }
}

/// The sentence of [`RecoveryProblem::MediaUnreadable`].
fn unreadable(f: &mut fmt::Formatter<'_>, kind: io::ErrorKind) -> fmt::Result {
    match kind {
        io::ErrorKind::ResourceBusy => f.write_str("Another program has this file open."),
        kind => write!(f, "The file could not be read ({kind})."),
    }
}

/// The sentences of [`RecoveryProblem::LeftOut`].
fn left_out(
    f: &mut fmt::Formatter<'_>,
    which: (u64, u64, StopReason),
    bytes: u64,
    duration: Duration,
    resumes_on_keyframe: Option<bool>,
) -> fmt::Result {
    let (_, fragments, _) = which;
    left_out_which(f, which)?;
    // Several fragments are "they"; one fragment, or bytes between two
    // whole fragments that hide none, are "it".
    let several = fragments > 1;
    write!(
        f,
        " {} {} out ({}), and the complete fragments after {} are kept",
        if several { "They are" } else { "It is" },
        if several { "all left" } else { "left" },
        plain_bytes(bytes),
        if several { "them" } else { "it" },
    )?;
    if duration.is_zero() {
        f.write_str(".")?;
    } else {
        write!(
            f,
            "; the recording jumps {} there.",
            plain_duration(duration)
        )?;
    }
    if resumes_on_keyframe == Some(false) {
        f.write_str(
            " The picture after the jump does not start on a keyframe and may show damage \
             until the next one.",
        )?;
    }
    Ok(())
}

/// The first sentence of [`RecoveryProblem::LeftOut`]: which fragments,
/// and what was found instead. No fragment at all when the bytes left out
/// sit between two whole fragments numbered one after the other.
fn left_out_which(
    f: &mut fmt::Formatter<'_>,
    (fragment, fragments, found): (u64, u64, StopReason),
) -> fmt::Result {
    match fragments {
        0 => write!(f, "Data before fragment {fragment}")?,
        1 => write!(f, "Fragment {fragment}")?,
        _ => write!(f, "Fragments {fragment} to {}", fragment + fragments - 1)?,
    }
    let verb = if fragments > 1 { "are" } else { "is" };
    match found {
        StopReason::Damaged { defect, .. } => write!(f, " {verb} damaged ({defect})."),
        StopReason::Unwritten => write!(f, " {verb} blank: never written to the disk."),
        StopReason::Cut | StopReason::EndOfFile => write!(
            f,
            " {verb} damaged: a box size runs past the end of the file."
        ),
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
            Self::DismissalOutdated => {
                "It was dismissed earlier, but it changed since or can be recovered now, so it is \
                 listed again."
            }
            Self::DismissalIgnored => {
                "A note that it was dismissed earlier could not be read, so it is listed again."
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
    /// Why the check stopped where it did: after the last fragment it
    /// kept. Damage it went past to keep fragments after it is in
    /// `problems`, as [`RecoveryProblem::LeftOut`] (ADR-0073).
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
    /// Whether the user dismissed it earlier (ADR-0126).
    pub dismissal: Dismissal,
}

impl SessionScan {
    /// The recording's file name, for display.
    #[must_use]
    pub fn media_name(&self) -> String {
        display_name(&self.media)
    }
}

/// Everything a scan of one directory, and of its subfolders, found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecoveryScan {
    /// The directory scanned.
    pub directory: PathBuf,
    /// Recordings: those of the directory first, sorted by file name, then
    /// those of each subfolder, folders in name order, depth first.
    pub sessions: Vec<SessionScan>,
    /// Unfinished repair files that belong to no recording. They are
    /// reported, never deleted.
    pub orphan_leftovers: Vec<PathBuf>,
    /// Subfolders that could not be listed, and so were not scanned. The
    /// rest of the scan went on without them.
    pub unreadable_folders: Vec<PathBuf>,
}

/// How much of a recording a repair copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepairExtent {
    /// Every complete fragment.
    #[default]
    AllComplete,
    /// Only the fragments the journal confirms as synced to disk: the
    /// unconfirmed end may hold stale data after a power cut.
    ConfirmedOnly,
}

/// A repaired copy, written next to the recording, or in the folder chosen
/// for copies, and published under its final name. The recording itself is
/// left untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairOutput {
    /// The recording it was copied from.
    pub media: PathBuf,
    /// The new file: `<stem>.recovered.<ext>`, or `.recovered-2` and on.
    pub output: PathBuf,
    /// What the copy holds.
    pub content: Content,
    /// How much was copied.
    pub extent: RepairExtent,
    /// Unfinished files of an earlier, interrupted repair of the same
    /// recording, removed before this one started.
    pub removed_leftovers: Vec<PathBuf>,
}

/// Something a checked copy does not match. `Display` gives a plain
/// English sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationMismatch {
    /// The checked file does not start with a usable header.
    HeaderUnusable,
    /// The checked file does not end right after a complete fragment.
    NotWhole {
        /// Why its check stopped.
        stop: StopReason,
    },
    /// The copy's length is not where a fragment of the original ends.
    NotABoundary {
        /// The copy's length.
        len: u64,
    },
    /// The lengths differ.
    Length {
        /// Expected bytes.
        expected: u64,
        /// Bytes found.
        found: u64,
    },
    /// The fragment counts differ.
    Fragments {
        /// Expected fragments.
        expected: u64,
        /// Fragments found.
        found: u64,
    },
    /// The tracks differ in number, identifier, kind or codec.
    Tracks,
    /// A track holds a different number of samples.
    TrackSamples {
        /// The track.
        track_id: u32,
        /// Expected samples.
        expected: u64,
        /// Samples found.
        found: u64,
    },
    /// A track lasts a different time.
    TrackDuration {
        /// The track.
        track_id: u32,
        /// Expected duration.
        expected: Duration,
        /// Duration found.
        found: Duration,
    },
    /// The copy differs from the original's bytes.
    Bytes {
        /// Offset of the first byte that differs.
        offset: u64,
    },
}

impl fmt::Display for ValidationMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HeaderUnusable => f.write_str("The file does not start with a usable header."),
            Self::NotWhole { stop } => {
                f.write_str("The file does not end right after a complete fragment")?;
                match stop {
                    StopReason::EndOfFile => f.write_str("."),
                    StopReason::Cut => f.write_str(": it ends in the middle of one."),
                    StopReason::Damaged { fragment, defect } => {
                        write!(f, ": fragment {fragment} is damaged ({defect}).")
                    }
                    StopReason::Unwritten => f.write_str(": it ends with blank space."),
                }
            }
            Self::NotABoundary { len } => write!(
                f,
                "The copy's length, {}, is not where a fragment of the recording ends.",
                plain_bytes(*len)
            ),
            Self::Length { expected, found } => write!(
                f,
                "The file holds {} instead of {}.",
                plain_bytes(*found),
                plain_bytes(*expected)
            ),
            Self::Fragments { expected, found } => {
                write!(f, "The file holds {found} fragments instead of {expected}.")
            }
            Self::Tracks => f.write_str("The file's tracks are not the recording's tracks."),
            Self::TrackSamples {
                track_id,
                expected,
                found,
            } => write!(
                f,
                "Track {track_id} holds {found} samples instead of {expected}."
            ),
            Self::TrackDuration {
                track_id,
                expected,
                found,
            } => write!(
                f,
                "Track {track_id} lasts {} instead of {}.",
                plain_duration(*found),
                plain_duration(*expected)
            ),
            Self::Bytes { offset } => {
                write!(f, "The copy differs from the recording at byte {offset}.")
            }
        }
    }
}

/// The result of checking a repaired copy against its recording, or a
/// whole recording against its scan. A passing validation is what allows
/// a discard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validation {
    /// The recording.
    pub media: PathBuf,
    /// The file checked: a repaired copy, or the recording itself.
    pub output: PathBuf,
    /// The recording itself was checked, to be kept as it is.
    pub in_place: bool,
    /// Nothing differs.
    pub passed: bool,
    /// What the recording holds up to the copy's length (in place: what
    /// the scan found), when that is known.
    pub expected: Option<Content>,
    /// What the checked file holds, when its header is usable.
    pub found: Option<Content>,
    /// The checked file holds every complete fragment the recording has.
    /// False for a copy of the confirmed part only.
    pub complete: bool,
    /// Everything that differs; empty when `passed`.
    pub mismatches: Vec<ValidationMismatch>,
}

impl fmt::Display for Validation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let media = display_name(&self.media);
        let output = display_name(&self.output);
        if !self.passed {
            let checked = if self.in_place {
                format!("\"{media}\"")
            } else {
                format!("The repaired copy \"{output}\"")
            };
            write!(f, "{checked} failed its check.")?;
            for mismatch in &self.mismatches {
                write!(f, " {mismatch}")?;
            }
            return Ok(());
        }
        let duration = self
            .found
            .as_ref()
            .map_or_else(String::new, |content| plain_duration(content.duration));
        if self.in_place {
            write!(
                f,
                "\"{media}\" is complete ({duration}) and can be kept as it is."
            )
        } else {
            write!(
                f,
                "The repaired copy \"{output}\" ({duration}) matches \"{media}\" byte for byte"
            )?;
            if self.complete {
                f.write_str(".")
            } else {
                f.write_str(", but holds only part of what can be recovered.")
            }
        }
    }
}

/// What a discard removed and kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Discarded {
    /// Removed, in this order.
    pub removed: Vec<PathBuf>,
    /// Kept: the validated file.
    pub kept: Vec<PathBuf>,
}

impl fmt::Display for Discarded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|path| format!("\"{}\"", display_name(path)))
                .collect::<Vec<_>>()
                .join(" and ")
        };
        write!(f, "Removed {}", names(&self.removed))?;
        if !self.kept.is_empty() {
            write!(f, "; kept {}", names(&self.kept))?;
        }
        f.write_str(".")
    }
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
    /// The recording cannot be repaired or validated in its state.
    #[error("\"{name}\" cannot be repaired or validated: {status}")]
    NotRepairable {
        /// The recording's name.
        name: String,
        /// Its state.
        status: SessionStatus,
    },
    /// A repair of the confirmed part only was asked, and the journal
    /// confirms no complete fragment.
    #[error(
        "nothing in \"{name}\" is confirmed as saved to disk; repair every complete fragment \
         instead"
    )]
    NothingConfirmed {
        /// The recording's name.
        name: String,
    },
    /// The recording, or its journal, changed since the scan.
    #[error("\"{name}\" changed since it was checked; scan the folder again")]
    ChangedSinceScan {
        /// The name of the file that changed.
        name: String,
    },
    /// Not enough free space for the copy and the safety margin.
    #[error(
        "not enough free space: the copy needs {} with its safety margin, {} are free",
        plain_bytes(*.needed),
        plain_bytes(*.available)
    )]
    InsufficientSpace {
        /// Bytes needed, the margin included.
        needed: u64,
        /// Bytes free.
        available: u64,
    },
    /// The free space of the folder could not be read; the repair was not
    /// started.
    #[error("the free space of the folder \"{name}\" could not be read ({kind})")]
    FreeSpaceUnknown {
        /// The folder's name.
        name: String,
        /// What the operating system said.
        kind: io::ErrorKind,
    },
    /// Every name for a repaired copy is taken.
    #[error("every name for a repaired copy of \"{name}\" is already taken")]
    NoOutputName {
        /// The recording's name.
        name: String,
    },
    /// The operation was cancelled; nothing was left behind.
    #[error("the operation was cancelled")]
    Cancelled,
    /// The file given as a repaired copy is not one.
    #[error("\"{name}\" is not a repaired copy of this recording")]
    NotAnOutput {
        /// The file's name.
        name: String,
    },
    /// A copy written by a repair did not check out and was removed.
    #[error("the copy \"{name}\" did not check out after it was written and was removed")]
    CopyCheckFailed {
        /// The copy's name.
        name: String,
    },
    /// A discard needs a passing validation made in this session.
    #[error("\"{name}\" has no passing validation in this session; validate it first")]
    NotValidated {
        /// The recording's name.
        name: String,
    },
    /// A file changed after its validation.
    #[error("\"{name}\" changed since it was validated; validate it again")]
    ChangedSinceValidation {
        /// The file's name.
        name: String,
    },
    /// A file changed very recently and may still be recorded to.
    #[error(
        "\"{name}\" changed a few seconds ago and may still be recording; nothing was removed"
    )]
    RecentlyModified {
        /// The file's name.
        name: String,
    },
    /// Only a recording nothing can be recovered from can be dismissed.
    #[error("\"{name}\" cannot be dismissed: {status}")]
    NotDismissable {
        /// The recording's name.
        name: String,
        /// Its state.
        status: SessionStatus,
    },
    /// This recovery cannot dismiss recordings.
    #[error("recordings cannot be dismissed here")]
    DismissUnsupported,
    /// A file could not be read, written or removed.
    #[error("{}", io_sentence(name, *kind))]
    Io {
        /// The file's name.
        name: String,
        /// What the operating system said.
        kind: io::ErrorKind,
    },
}

impl RecoveryError {
    /// [`RecoveryError::Io`] for the file at `path`.
    #[must_use]
    pub fn io(path: &Path, error: &io::Error) -> Self {
        Self::Io {
            name: display_name(path),
            kind: failure_kind(error),
        }
    }
}

/// The kind of `error`, with a file another program holds open told as
/// [`io::ErrorKind::ResourceBusy`]: the standard library has no kind for
/// what Windows says then.
#[must_use]
pub fn failure_kind(error: &io::Error) -> io::ErrorKind {
    /// `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
    const HELD: [i32; 2] = [32, 33];
    match error.raw_os_error() {
        Some(code) if cfg!(windows) && HELD.contains(&code) => io::ErrorKind::ResourceBusy,
        _ => error.kind(),
    }
}

/// Why the file `name` could not be used, and what to do when the user can
/// do something about it.
fn io_sentence(name: &str, kind: io::ErrorKind) -> String {
    match kind {
        io::ErrorKind::ResourceBusy => {
            format!("\"{name}\" is open in another program; close it there, then try again")
        }
        io::ErrorKind::NotFound => {
            format!("\"{name}\" is no longer there; check the folder again")
        }
        io::ErrorKind::StorageFull => {
            format!("the disk has no room left for \"{name}\"; free some space, then try again")
        }
        _ => format!("\"{name}\" could not be read, written or removed ({kind})"),
    }
}

/// Which long step of recovery a [`RecoveryProgress`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoveryPhase {
    /// Writing a repaired copy: reading the recording, copying it, and
    /// reading the copy back.
    Repair,
    /// Checking a copy, or a recording in place, against the recording.
    Validation,
}

/// How far a repair or a validation of one recording got, in bytes of
/// work: every byte read or written counts once per pass over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryProgress {
    /// The step reporting.
    pub phase: RecoveryPhase,
    /// Bytes of work done, never more than `total`.
    pub done: u64,
    /// Bytes of work in all.
    pub total: u64,
}

impl RecoveryProgress {
    /// Done, in thousandths of the total; 1 000 when there is nothing to do.
    #[must_use]
    pub fn per_mille(self) -> u64 {
        if self.total == 0 {
            return 1_000;
        }
        u64::try_from(u128::from(self.done.min(self.total)) * 1_000 / u128::from(self.total))
            .unwrap_or(1_000)
    }
}

/// Told how far a repair or a validation got, on the thread doing it.
/// Within one call of the port, `done` never goes down, reports come at
/// most about once per hundredth of the work, and the last report of a
/// step that completes has `done == total`. To stop, cancel the
/// [`CancellationToken`] given with the call, from inside the callback if
/// need be: the step stops at its next chunk.
pub type ProgressReport<'a> = &'a dyn Fn(RecoveryProgress);

/// A [`ProgressReport`] that ignores the reports.
pub fn no_progress(_: RecoveryProgress) {}

/// Finds and checks recordings left behind by a crash.
///
/// Blocking: call it from a background thread, never from the UI thread.
pub trait RecoveryPort: Send + Sync {
    /// Look at every recording in `directory` and in its subfolders, down
    /// to the adapter's depth limit, never following a symbolic link or a
    /// junction. The files in `in_progress` are being recorded right now:
    /// they are reported as such and not read. A scan never creates,
    /// renames or writes any file.
    fn scan(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
    ) -> Result<RecoveryScan, RecoveryError>;

    /// Copy the complete fragments of a `Whole` or `Recoverable` session
    /// (or only the confirmed ones) to a new file next to it, named
    /// `<stem>.recovered.<ext>`, then `-2` up to `-99`. The recording and
    /// its journal are only read; no existing file is replaced. Unfinished
    /// files of an earlier repair of the same recording are removed first.
    /// On any error or cancellation, nothing new is left behind.
    fn repair(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError>;

    /// [`RecoveryPort::repair`], with the copy written into `folder`, by
    /// the same names and rules, instead of next to the recording
    /// (ADR-0344). `folder` is never made: one that is not there is
    /// refused with [`RecoveryError::DirectoryUnreadable`], which is also
    /// how an adapter that only writes next to a recording answers.
    fn repair_into(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        let _ = (session, extent, cancel);
        Err(RecoveryError::DirectoryUnreadable {
            name: display_name(folder),
            kind: io::ErrorKind::Unsupported,
        })
    }

    /// The files of `folder` named as repaired copies of `session`, which
    /// [`RecoveryPort::validate`] then accepts to check (ADR-0344). A
    /// recording of the same name elsewhere may have made them: only the
    /// check tells. Only looks at names; none when `folder` cannot be read.
    fn copies_in(&self, session: &SessionScan, folder: &Path) -> Vec<PathBuf> {
        let _ = (session, folder);
        Vec::new()
    }

    /// Check `output`, a repaired copy of a `Whole` or `Recoverable`
    /// session next to it, or in a folder [`RecoveryPort::repair_into`] or
    /// [`RecoveryPort::copies_in`] was given, against the recording: it
    /// must be whole, end where a fragment of the recording ends, hold the same fragments,
    /// samples and durations per track, and equal the recording's first
    /// bytes. Pass the recording itself as `output` to check that a whole
    /// recording can be kept as it is. Refused with
    /// [`RecoveryError::ChangedSinceScan`] when the recording or its journal
    /// changed since the scan of `session`. Only reads. A passing
    /// validation is remembered by this instance, for
    /// [`RecoveryPort::discard`].
    fn validate(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
    ) -> Result<Validation, RecoveryError>;

    /// [`RecoveryPort::repair`], telling `progress` how far it got. An
    /// adapter that does not report progress repairs without reports.
    fn repair_reporting(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        cancel: &CancellationToken,
        progress: ProgressReport<'_>,
    ) -> Result<RepairOutput, RecoveryError> {
        let _ = progress;
        self.repair(session, extent, cancel)
    }

    /// [`RecoveryPort::validate`], telling `progress` how far it got. An
    /// adapter that does not report progress validates without reports.
    fn validate_reporting(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
        progress: ProgressReport<'_>,
    ) -> Result<Validation, RecoveryError> {
        let _ = progress;
        self.validate(session, output, cancel)
    }

    /// Remove the recording of `session` and its journal, or only the
    /// journal when `validation` checked the recording in place, and keep
    /// the validated file. Refused unless `validation` passed and was made
    /// by this same instance in this process, none of the files changed
    /// since, and neither the recording nor its journal changed recently.
    /// The only operation that deletes a recording: never run on its own.
    fn discard(
        &self,
        session: &SessionScan,
        validation: &Validation,
    ) -> Result<Discarded, RecoveryError>;

    /// Leave a marker next to the recording of an `Unrecoverable`
    /// `session` saying the user dismissed it, so later scans report it as
    /// [`Dismissal::Dismissed`] while it and its journal stay as they are
    /// now (ADR-0126). Never writes to, renames or removes the recording
    /// or its journal; an earlier marker of the same recording is
    /// replaced. Refused with [`RecoveryError::ChangedSinceScan`] when
    /// either changed since the scan of `session`. Returns the marker.
    /// An adapter without markers refuses with
    /// [`RecoveryError::DismissUnsupported`].
    fn dismiss(&self, session: &SessionScan) -> Result<PathBuf, RecoveryError> {
        let _ = session;
        Err(RecoveryError::DismissUnsupported)
    }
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
    fn fragments_left_out_read_plainly() {
        let one = RecoveryProblem::LeftOut {
            fragment: 6,
            fragments: 1,
            found: StopReason::Damaged {
                fragment: 6,
                defect: Defect::Checksum,
            },
            bytes: 2_000,
            duration: Duration::from_millis(100),
            resumes_on_keyframe: Some(false),
        };
        assert_eq!(
            one.to_string(),
            "Fragment 6 is damaged (its content does not match the checksum its journal \
             recorded). It is left out (2.0 KB), and the complete fragments after it are kept; \
             the recording jumps 0.1 s there. The picture after the jump does not start on a \
             keyframe and may show damage until the next one."
        );
        let several = RecoveryProblem::LeftOut {
            fragment: 1,
            fragments: 3,
            found: StopReason::Unwritten,
            bytes: 999,
            duration: Duration::ZERO,
            resumes_on_keyframe: Some(true),
        };
        assert_eq!(
            several.to_string(),
            "Fragments 1 to 3 are blank: never written to the disk. They are all left out \
             (999 bytes), and the complete fragments after them are kept."
        );
        let between = RecoveryProblem::LeftOut {
            fragment: 6,
            fragments: 0,
            found: StopReason::Damaged {
                fragment: 6,
                defect: Defect::UnexpectedBox,
            },
            bytes: 28,
            duration: Duration::ZERO,
            resumes_on_keyframe: Some(true),
        };
        assert_eq!(
            between.to_string(),
            format!(
                "Data before fragment 6 is damaged ({}). It is left out (28 bytes), and the \
                 complete fragments after it are kept.",
                Defect::UnexpectedBox
            )
        );
        let content = Content {
            duration: Duration::from_millis(1_500),
            left_out: Duration::from_millis(200),
            ..Content::default()
        };
        assert_eq!(content.held(), Duration::from_millis(1_300));
    }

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
            dismissal: Dismissal::None,
        };
        assert_eq!(scan.media_name(), "clip.mp4");

        let errors = [
            RecoveryError::NotRepairable {
                name: "clip.mp4".into(),
                status: SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
            },
            RecoveryError::InsufficientSpace {
                needed: 2_340_000,
                available: 1_000,
            },
            RecoveryError::io(
                Path::new("/home/someone/Videos/clip.recovered.mp4"),
                &io::Error::from(io::ErrorKind::PermissionDenied),
            ),
        ];
        let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(
            messages,
            [
                "\"clip.mp4\" cannot be repaired or validated: nothing can be recovered: the \
                 file is empty",
                "not enough free space: the copy needs 2.3 MB with its safety margin, 1.0 KB \
                 are free",
                "\"clip.recovered.mp4\" could not be read, written or removed (permission \
                 denied)",
            ]
        );
    }

    fn content(fragments: u64, seconds: u64) -> Content {
        Content {
            left_out: Duration::ZERO,
            bytes: 1_000 * fragments,
            fragments,
            samples: 30 * fragments,
            duration: Duration::from_secs(seconds),
            tracks: Vec::new(),
        }
    }

    #[test]
    fn validations_and_discards_read_plainly() {
        let mut validation = Validation {
            media: PathBuf::from("/home/someone/Videos/clip.mp4"),
            output: PathBuf::from("/home/someone/Videos/clip.recovered.mp4"),
            in_place: false,
            passed: true,
            expected: Some(content(3, 65)),
            found: Some(content(3, 65)),
            complete: true,
            mismatches: Vec::new(),
        };
        assert_eq!(
            validation.to_string(),
            "The repaired copy \"clip.recovered.mp4\" (1 min 05 s) matches \"clip.mp4\" byte for \
             byte."
        );
        validation.complete = false;
        assert_eq!(
            validation.to_string(),
            "The repaired copy \"clip.recovered.mp4\" (1 min 05 s) matches \"clip.mp4\" byte for \
             byte, but holds only part of what can be recovered."
        );
        validation.passed = false;
        validation.mismatches = vec![
            ValidationMismatch::NotWhole {
                stop: StopReason::Cut,
            },
            ValidationMismatch::Bytes { offset: 812 },
        ];
        assert_eq!(
            validation.to_string(),
            "The repaired copy \"clip.recovered.mp4\" failed its check. The file does not end \
             right after a complete fragment: it ends in the middle of one. The copy differs \
             from the recording at byte 812."
        );
        let in_place = Validation {
            output: validation.media.clone(),
            in_place: true,
            passed: true,
            mismatches: Vec::new(),
            ..validation
        };
        assert_eq!(
            in_place.to_string(),
            "\"clip.mp4\" is complete (1 min 05 s) and can be kept as it is."
        );
        let discarded = Discarded {
            removed: vec![
                PathBuf::from("/home/someone/Videos/clip.mp4.orjournal"),
                PathBuf::from("/home/someone/Videos/clip.mp4"),
            ],
            kept: vec![PathBuf::from("/home/someone/Videos/clip.recovered.mp4")],
        };
        assert_eq!(
            discarded.to_string(),
            "Removed \"clip.mp4.orjournal\" and \"clip.mp4\"; kept \"clip.recovered.mp4\"."
        );
        assert_eq!(
            ValidationMismatch::TrackDuration {
                track_id: 2,
                expected: Duration::from_millis(1_500),
                found: Duration::from_millis(1_400),
            }
            .to_string(),
            "Track 2 lasts 1.4 s instead of 1.5 s."
        );
        assert!(SessionStatus::Whole.is_repairable());
        assert!(SessionStatus::Recoverable.is_repairable());
        assert!(!SessionStatus::Clean.is_repairable());
        assert!(!SessionStatus::NewerVersion { version: 2 }.is_repairable());
    }
}
