//! What the desktop app's recovery report drives (ADR-0025, `TASK.md`
//! 8.6d).
//!
//! The UI sees [`StartupRecovery`]: a status it can show and blocking
//! calls (scan, repair, remove the original, keep a whole recording as it
//! is, repair only the confirmed part, dismiss a recording nothing can be
//! recovered from) that it runs on the background executor. Behind it,
//! [`crate::services::startup_recovery::StartupRecoveryService`] keeps the
//! last scan and each repair's validation, and applies the rules of
//! ADR-0025. The composition root supplies the recordings folder, the
//! recovery adapter and [`ActiveOutputs`], the files being recorded right
//! now, which a scan leaves alone.
//!
//! Everything here is plain data: files are named by their file name
//! only, never by their folder.

use std::path::PathBuf;
use std::time::Duration;

use thiserror::Error;

use crate::ports::recovery::SessionStatus;

/// The files being recorded right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputsInProgress {
    /// Changes each time an output starts or ends, so a scan can tell
    /// whether the list changed while it ran.
    pub generation: u64,
    /// Every file being written, with its folder.
    pub files: Vec<PathBuf>,
}

/// The outputs the application is recording to. A recovery scan passes
/// them as in progress, so it never reads, repairs or removes a file
/// being written.
pub trait ActiveOutputs: Send + Sync {
    /// The files being written now. A file is listed from before it is
    /// created until it is closed.
    fn in_progress(&self) -> OutputsInProgress;
}

/// Names one recording of one scan. A new scan gives new keys, so an
/// action meant for an earlier list never reaches another recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecordingKey {
    /// The scan the recording was found by, counted from 1.
    pub scan: u64,
    /// Its place in that scan's list.
    pub index: u32,
}

/// What the recovery report can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryStatus {
    /// Nothing can be checked in this build or on this computer.
    Unavailable {
        /// Why, in one sentence for the user.
        reason: String,
    },
    /// No scan has run yet.
    NotScanned,
    /// A scan is running.
    Scanning,
    /// The last scan could not read the folder.
    ScanFailed {
        /// Why, as a clause for the user.
        reason: String,
    },
    /// The last scan finished.
    Scanned(RecoveryList),
}

/// The recordings of the last scan that need attention.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryList {
    /// Each recording that needs attention, sorted by file name.
    pub recordings: Vec<RecoveryItem>,
    /// Unfinished repair files that belong to no recording. They are left
    /// alone.
    pub leftovers: usize,
}

impl RecoveryList {
    /// Whether a repair or a removal is running.
    #[must_use]
    pub fn busy(&self) -> bool {
        self.recordings.iter().any(|item| {
            matches!(
                item.step,
                RecoveryStep::Repairing
                    | RecoveryStep::Removing(_)
                    | RecoveryStep::Keeping
                    | RecoveryStep::Dismissing
            )
        })
    }
}

/// One recording that needs attention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryItem {
    /// What actions name it by.
    pub key: RecordingKey,
    /// The recording's file name.
    pub name: String,
    /// What the scan found.
    pub status: SessionStatus,
    /// What a repair keeps, what is lost, earlier copies and problems, one
    /// plain sentence each.
    pub details: Vec<String>,
    /// Whether a repair can copy it to a new file.
    pub repairable: bool,
    /// Where it stands.
    pub step: RecoveryStep,
}

/// Where one recording stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryStep {
    /// As the scan found it.
    Found,
    /// Its complete part is being copied to a new file and checked.
    Repairing,
    /// Copied to a new file that passed its check. Only now may the
    /// original be removed.
    Repaired(RepairedCopy),
    /// No checked copy was made.
    RepairFailed {
        /// Why, as a clause for the user.
        reason: String,
    },
    /// The original is being removed; the copy stays.
    Removing(RepairedCopy),
    /// The original was not removed; the checked copy is still there.
    RemoveFailed {
        /// The copy.
        copy: RepairedCopy,
        /// Why, as a clause for the user.
        reason: String,
    },
    /// The original and its journal were removed; the copy stays.
    Removed {
        /// The copy's file name.
        copy: String,
    },
    /// A whole recording is being checked in place, then its journal
    /// removed.
    Keeping,
    /// Not kept as it is: it is still listed, untouched.
    KeepFailed {
        /// Why, as a clause for the user.
        reason: String,
    },
    /// Checked whole and kept as it is: only its journal was removed, so
    /// it is a finished recording now.
    Kept,
    /// A recording nothing can be recovered from is being dismissed: a
    /// marker is written next to it (ADR-0126).
    Dismissing,
    /// Not dismissed: it is still listed, untouched.
    DismissFailed {
        /// Why, as a clause for the user.
        reason: String,
    },
    /// Dismissed: the recording and its journal stay on disk as they are,
    /// and later scans do not list it while they stay so.
    Dismissed,
}

/// A repaired copy that passed its check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairedCopy {
    /// The copy's file name.
    pub name: String,
    /// How long the copy lasts.
    pub kept: Duration,
    /// What the recording holds that the copy does not; `None` when the
    /// copy holds all of it.
    pub missing: Option<MissingEnd>,
    /// Where the copy was written.
    pub place: CopyPlace,
}

/// Where a repaired copy was written (ADR-0344).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyPlace {
    /// Next to its recording: no folder is chosen for copies.
    #[default]
    BesideRecording,
    /// In the folder chosen in Settings > Recovery.
    ChosenFolder,
    /// Next to its recording, because the folder chosen could not take it.
    BesideInstead(CopiesFolderProblem),
}

/// Why the folder chosen for repaired copies could not take one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopiesFolderProblem {
    /// It is not there: moved, or on a disk that is not connected.
    Missing,
    /// It has no room for the copy and the safety margin.
    Full,
    /// It could not be read or written.
    Unusable,
}

impl RepairedCopy {
    /// The copy is shorter than the recording.
    #[must_use]
    pub fn is_partial(&self) -> bool {
        self.missing.is_some()
    }
}

/// The end of a recording that its copy does not hold: the interrupted
/// last fragment, and with a copy of the confirmed part only, the
/// fragments after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingEnd {
    /// At least this much time, when known. A lower bound: frames still
    /// being encoded when the recording stopped never reached the file.
    pub at_least: Option<Duration>,
    /// Bytes of the recording after what the copy holds.
    pub bytes: u64,
}

/// The user's answer to the question shown before an original is
/// removed. [`StartupRecovery::remove_original`] refuses it unless it
/// still describes the copy the recording has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedRemoval {
    /// The recording.
    pub key: RecordingKey,
    /// The copy the question named.
    pub copy: String,
    /// Whether the question said the copy is partial.
    pub partial: bool,
}

/// The user's answer to the question shown before a recording is
/// dismissed. [`StartupRecovery::dismiss`] refuses it unless it still
/// names the recording listed under `key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedDismissal {
    /// The recording.
    pub key: RecordingKey,
    /// The recording's file name, as the question named it.
    pub name: String,
}

/// What a listed recording offers besides the actions its status already
/// tells (ADR-0126). Read with [`StartupRecovery::choices`]; it does not
/// change until the next scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingChoices {
    /// The recording.
    pub key: RecordingKey,
    /// It can be dismissed: nothing can be recovered from it.
    pub dismiss: bool,
    /// A repair can copy only the part its journal confirms as saved to
    /// disk, which is shorter than every complete fragment; `None` when
    /// that part is all of it, or nothing.
    pub confirmed_part: Option<ConfirmedPart>,
}

/// The part of a recording its journal confirms as saved to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmedPart {
    /// How long it lasts.
    pub duration: Duration,
    /// How many fragments it holds.
    pub fragments: u64,
    /// How many complete fragments come after it, written but never
    /// confirmed.
    pub unconfirmed_fragments: u64,
}

/// Why a recovery action was refused. Messages are clauses for the user.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecoveryActionError {
    /// Nothing can be checked here.
    #[error("{0}")]
    Unavailable(String),
    /// A scan, repair or removal is still running.
    #[error("another recovery step is still running")]
    Busy,
    /// The recording is not in the current list (a scan ran since).
    #[error("this recording is no longer listed; check the list again")]
    UnknownRecording,
    /// The recording cannot be copied to a new file.
    #[error("this recording cannot be repaired")]
    NotRepairable,
    /// The recording already has a checked copy made by this session, or
    /// its original was removed.
    #[error("this recording was already repaired")]
    AlreadyRepaired,
    /// The original can only be removed after a repair whose copy passed
    /// its check, made by this session.
    #[error("the original can only be removed after a checked repair")]
    NotRepaired,
    /// The confirmation does not describe the recording's copy any more.
    #[error("the question no longer matches the copy; confirm again")]
    ConfirmationOutdated,
    /// The recording is being written right now.
    #[error("it is being recorded")]
    InProgress,
    /// Only a recording that is whole can be kept as it is.
    #[error("only a complete recording can be kept as it is")]
    NotWhole,
    /// The recording was already kept as it is.
    #[error("this recording was already kept as it is")]
    AlreadyKept,
    /// Only a recording nothing can be recovered from can be dismissed,
    /// once.
    #[error("only a recording nothing can be recovered from can be dismissed")]
    NotDismissable,
    /// The journal confirms no part of the recording, or all of it: a
    /// repair of the confirmed part would copy nothing, or every complete
    /// fragment.
    #[error("no shorter part of it is confirmed as saved to disk")]
    NoConfirmedPart,
    /// This build cannot do it.
    #[error("this cannot be done here")]
    Unsupported,
}

/// The recovery report's port.
///
/// `scan`, `repair`, `remove_original` and `keep_as_is` block on file
/// I/O, so callers on a UI thread run them on a background executor; `status` never touches
/// the disk. One step runs at a time. A failed repair or removal is part of
/// the status read after it; an `Err` means the step was refused and
/// nothing was done.
pub trait StartupRecovery: Send + Sync {
    /// What the report shows now. Cheap; never reads the disk.
    fn status(&self) -> RecoveryStatus;

    /// Look at the recordings folder again, leaving the files being
    /// recorded alone. Starts a new list: earlier keys are forgotten.
    fn scan(&self) -> Result<(), RecoveryActionError>;

    /// Copy the complete part of the recording `key` to a new file next to
    /// it and check the copy. Never removes anything.
    fn repair(&self, key: RecordingKey) -> Result<(), RecoveryActionError>;

    /// Remove the original recording and its journal, keeping the copy, as
    /// the user confirmed. Refused unless the recording has a checked copy
    /// made by this session that `removal` describes.
    fn remove_original(&self, removal: &ConfirmedRemoval) -> Result<(), RecoveryActionError>;
    /// Keep the whole recording `key` as it is: check it in place, then
    /// remove its journal only, so the next scan finds a finished
    /// recording. Never touches the recording itself. Refused unless the
    /// recording is whole and has no copy made by this session.
    fn keep_as_is(&self, key: RecordingKey) -> Result<(), RecoveryActionError>;

    /// What each recording of the current list offers besides what its
    /// status tells. Cheap; never reads the disk. Keys of an earlier list
    /// are never returned.
    fn choices(&self) -> Vec<RecordingChoices> {
        Vec::new()
    }

    /// Copy only the part of the recording `key` its journal confirms as
    /// saved to disk to a new file next to it, and check the copy, as
    /// [`StartupRecovery::repair`] does for every complete fragment. The
    /// copy is partial: the fragments after that part stay in the
    /// original only. Never removes anything.
    fn repair_confirmed(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        let _ = key;
        Err(RecoveryActionError::Unsupported)
    }

    /// Dismiss the recording `dismissal` names, as the user confirmed:
    /// nothing can be recovered from it, and later scans no longer list it
    /// while it and its journal stay as they are (ADR-0126). Never
    /// removes or changes the recording or its journal. Refused unless the
    /// recording is unrecoverable and `dismissal` still names it.
    fn dismiss(&self, dismissal: &ConfirmedDismissal) -> Result<(), RecoveryActionError> {
        let _ = dismissal;
        Err(RecoveryActionError::Unsupported)
    }
}
