//! The recovery report's use case (ADR-0025, `TASK.md` 8.6d).
//!
//! [`StartupRecoveryService`] scans the recordings folder with
//! [`RecoveryService`], keeps the recordings that need attention, repairs
//! the one the user picks and keeps the passing validation of its copy,
//! and removes an original only when the user confirmed it after that
//! repair. A copy an earlier session made (the app restarted before the
//! original was removed) is checked first, and used when it holds all of
//! the complete part, so a second copy is not written. A whole recording
//! the user keeps as it is is checked in place,
//! then only its journal is removed. It never removes anything on its
//! own. A recording nothing can be recovered from can be dismissed after
//! a question: a marker next to it keeps later scans from listing it
//! (ADR-0126). An interrupted recording whose journal confirms less than
//! all of its complete fragments can be copied up to that point only.
//! Copies go next to their recording, or to the folder chosen in Settings
//! (ADR-0344, the `copies` module).
//!
//! The outputs being recorded ([`ActiveOutputs`]) are passed to every scan
//! as in progress, read just before it. If one starts or ends while the
//! scan runs, the folder is scanned again, so a file being written is not
//! reported as interrupted. Repairs and removals refuse a recording that
//! is being written.
//!
//! Every method but `status` blocks on file I/O: call them from a
//! background thread. Logs carry counts, states and error kinds, never a
//! file name or a folder: both hold user content, and the folder holds the
//! account name.

mod copies;
mod more_folders;
#[cfg(test)]
mod tests;

pub use copies::CopiesFolderSource;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::{info, warn};

use crate::cancellation::cancellation_pair;
use crate::ports::preferences::PreferencesStore;
use crate::ports::recovery::{
    display_name, RecoveryError, RecoveryPort, RepairExtent, RepairOutput, SessionScan,
    SessionStatus, Validation,
};
use crate::ports::startup_recovery::{
    ActiveOutputs, ConfirmedDismissal, ConfirmedPart, ConfirmedRemoval, CopyPlace, MissingEnd,
    RecordingChoices, RecordingKey, RecoveryActionError, RecoveryItem, RecoveryList,
    RecoveryStatus, RecoveryStep, RepairedCopy, StartupRecovery,
};
use crate::services::recovery::{RecoveryReport, RecoveryService, RepairResult, SessionReport};

/// How many times one scan runs while recordings keep starting or
/// stopping. After the last, every file being written is left out.
pub const SCAN_ATTEMPTS: u32 = 3;

/// Whether the recordings folder is scanned as Open Record starts, as
/// `preferences` say (ADR-0249): on until the user turns it off, and on
/// when they cannot be read, so a preferences file that fails to load
/// never hides an interrupted recording.
#[must_use]
pub fn scans_at_start(preferences: &dyn PreferencesStore) -> bool {
    preferences
        .recovery_preferences()
        .ok()
        .flatten()
        .unwrap_or_default()
        .scan_at_start
}

/// Why the recordings folder the user chose could not be checked when it is
/// not there: earlier recordings may wait on its drive.
pub const CHOSEN_FOLDER_GONE: &str =
    "the recordings folder you chose was not found; connect its drive, then check again";

/// The recovery report's use case over one recovery adapter. The adapter
/// must stay the same for the whole session: it only removes an original
/// after a validation it made itself (ADR-0025).
pub struct StartupRecoveryService {
    recovery: RecoveryService,
    folder: Result<PathBuf, String>,
    /// The other folders recordings went to (ADR-0465).
    more: Vec<PathBuf>,
    /// The user chose the folder, so it was there once.
    chosen: bool,
    outputs: Arc<dyn ActiveOutputs>,
    /// The folder chosen for repaired copies.
    copies: Option<CopiesFolderSource>,
    state: Mutex<State>,
}

impl std::fmt::Debug for StartupRecoveryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartupRecoveryService")
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
struct State {
    phase: Phase,
    /// A scan, repair or removal runs.
    busy: bool,
    /// Scans finished, which numbers the keys of the next list.
    scans: u64,
}

#[derive(Default)]
enum Phase {
    #[default]
    NotScanned,
    Scanning,
    Failed(String),
    Scanned(Listed),
}

struct Listed {
    entries: Vec<Entry>,
    leftovers: usize,
}

struct Entry {
    key: RecordingKey,
    report: SessionReport,
    step: RecoveryStep,
    /// The passing validation of the copy made by this session's repair:
    /// what a removal needs.
    validation: Option<Validation>,
}

impl Entry {
    fn item(&self) -> RecoveryItem {
        let report = &self.report;
        RecoveryItem {
            key: self.key,
            name: report.scan.media_name(),
            status: report.scan.status,
            details: [
                &report.recovered,
                &report.confirmed,
                &report.lost,
                &report.outputs,
            ]
            .into_iter()
            .flatten()
            .chain(&report.problems)
            .cloned()
            .collect(),
            repairable: report.scan.status.is_repairable(),
            step: self.step.clone(),
        }
    }
}

impl State {
    fn entry_mut(&mut self, key: RecordingKey) -> Result<&mut Entry, RecoveryActionError> {
        match &mut self.phase {
            Phase::Scanned(listed) => listed
                .entries
                .iter_mut()
                .find(|entry| entry.key == key)
                .ok_or(RecoveryActionError::UnknownRecording),
            _ => Err(RecoveryActionError::UnknownRecording),
        }
    }
}

impl StartupRecoveryService {
    /// The use case over `port`, for the recordings in `folder` (`Err`
    /// says why there is none), leaving the files `outputs` lists alone.
    /// Nothing is read until the first scan.
    #[must_use]
    pub fn new(
        port: Arc<dyn RecoveryPort>,
        folder: Result<PathBuf, String>,
        outputs: Arc<dyn ActiveOutputs>,
    ) -> Self {
        Self {
            recovery: RecoveryService::new(port),
            folder,
            more: Vec::new(),
            chosen: false,
            outputs,
            copies: None,
            state: Mutex::new(State::default()),
        }
    }

    /// Say that the folder is one the user chose when `chosen`: missing, it
    /// is on a drive that is not connected, or was moved, and the user is
    /// told. A default folder that is missing was only never made.
    #[must_use]
    pub fn with_chosen_folder(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Every change below leaves a valid state before anything that can
        // panic, so a poisoned lock still holds one.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Scan `folder`, again while the outputs in progress change during a
    /// scan, up to [`SCAN_ATTEMPTS`] times.
    fn scan_folder(&self, folder: &Path) -> Result<RecoveryReport, RecoveryError> {
        let mut attempt = 1;
        loop {
            let before = self.outputs.in_progress();
            let result = self.recovery.scan(folder, &before.files);
            let after = self.outputs.in_progress();
            if after.generation == before.generation {
                return result;
            }
            if attempt == SCAN_ATTEMPTS {
                warn!(
                    attempt,
                    "recordings kept starting or stopping during the scan; the ones being written are left out"
                );
                return result.map(|report| without(report, &after.files));
            }
            info!(
                attempt,
                "a recording started or stopped during the scan; scanning again"
            );
            attempt += 1;
        }
    }

    /// Whether `media` is being written now.
    fn in_progress(&self, media: &Path) -> bool {
        is_listed(media, &self.outputs.in_progress().files)
    }
}

impl StartupRecovery for StartupRecoveryService {
    fn status(&self) -> RecoveryStatus {
        if let Err(reason) = &self.folder {
            return RecoveryStatus::Unavailable {
                reason: reason.clone(),
            };
        }
        let state = self.lock();
        match &state.phase {
            Phase::NotScanned => RecoveryStatus::NotScanned,
            Phase::Scanning => RecoveryStatus::Scanning,
            Phase::Failed(reason) => RecoveryStatus::ScanFailed {
                reason: reason.clone(),
            },
            Phase::Scanned(listed) => RecoveryStatus::Scanned(RecoveryList {
                recordings: listed.entries.iter().map(Entry::item).collect(),
                leftovers: listed.leftovers,
            }),
        }
    }

    fn scan(&self) -> Result<(), RecoveryActionError> {
        let folder = self
            .folder
            .as_ref()
            .map_err(|reason| RecoveryActionError::Unavailable(reason.clone()))?;
        {
            let mut state = self.lock();
            if state.busy {
                return Err(RecoveryActionError::Busy);
            }
            state.busy = true;
            state.phase = Phase::Scanning;
        }
        let outcome = self.with_more(self.scan_folder(folder));
        let mut state = self.lock();
        state.scans += 1;
        let scan = state.scans;
        state.phase = match outcome {
            Ok(report) => Phase::Scanned(listed(scan, report)),
            Err(RecoveryError::DirectoryUnreadable {
                kind: io::ErrorKind::NotFound,
                ..
            }) if self.chosen => {
                warn!("the recordings folder the user chose was not found");
                Phase::Failed(CHOSEN_FOLDER_GONE.to_owned())
            }
            Err(RecoveryError::DirectoryUnreadable {
                kind: io::ErrorKind::NotFound,
                ..
            }) => {
                info!("no recordings folder yet: nothing to recover");
                Phase::Scanned(Listed {
                    entries: Vec::new(),
                    leftovers: 0,
                })
            }
            Err(error) => {
                warn!(
                    error = error_kind(&error),
                    io = ?io_kind(&error),
                    "the recordings folder could not be checked"
                );
                Phase::Failed(error.to_string())
            }
        };
        state.busy = false;
        Ok(())
    }

    fn repair(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        self.repair_with(key, RepairExtent::AllComplete)
    }

    fn repair_confirmed(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        self.repair_with(key, RepairExtent::ConfirmedOnly)
    }

    fn choices(&self) -> Vec<RecordingChoices> {
        let state = self.lock();
        let Phase::Scanned(listed) = &state.phase else {
            return Vec::new();
        };
        listed
            .entries
            .iter()
            .map(|entry| RecordingChoices {
                key: entry.key,
                dismiss: matches!(entry.report.scan.status, SessionStatus::Unrecoverable(_)),
                confirmed_part: confirmed_part(&entry.report.scan),
            })
            .collect()
    }

    fn dismiss(&self, dismissal: &ConfirmedDismissal) -> Result<(), RecoveryActionError> {
        let session = {
            let mut state = self.lock();
            if state.busy {
                return Err(RecoveryActionError::Busy);
            }
            let entry = state.entry_mut(dismissal.key)?;
            if !matches!(entry.report.scan.status, SessionStatus::Unrecoverable(_))
                || !matches!(
                    entry.step,
                    RecoveryStep::Found | RecoveryStep::DismissFailed { .. }
                )
            {
                return Err(RecoveryActionError::NotDismissable);
            }
            if entry.report.scan.media_name() != dismissal.name {
                return Err(RecoveryActionError::ConfirmationOutdated);
            }
            if self.in_progress(&entry.report.scan.media) {
                return Err(RecoveryActionError::InProgress);
            }
            entry.step = RecoveryStep::Dismissing;
            let session = entry.report.scan.clone();
            state.busy = true;
            session
        };
        let step = match self.recovery.dismiss(&session) {
            Ok(_) => {
                info!("a recording nothing can be recovered from was dismissed");
                RecoveryStep::Dismissed
            }
            Err(error) => {
                warn!(
                    error = error_kind(&error),
                    io = ?io_kind(&error),
                    "a recording was not dismissed"
                );
                RecoveryStep::DismissFailed {
                    reason: error.to_string(),
                }
            }
        };
        let mut state = self.lock();
        state.busy = false;
        if let Ok(entry) = state.entry_mut(dismissal.key) {
            entry.step = step;
        }
        Ok(())
    }
    fn remove_original(&self, removal: &ConfirmedRemoval) -> Result<(), RecoveryActionError> {
        let (session, validation, copy) = {
            let mut state = self.lock();
            if state.busy {
                return Err(RecoveryActionError::Busy);
            }
            let entry = state.entry_mut(removal.key)?;
            let copy = match &entry.step {
                RecoveryStep::Repaired(copy) | RecoveryStep::RemoveFailed { copy, .. } => {
                    copy.clone()
                }
                _ => return Err(RecoveryActionError::NotRepaired),
            };
            let validation = entry
                .validation
                .clone()
                .ok_or(RecoveryActionError::NotRepaired)?;
            if copy.name != removal.copy || copy.is_partial() != removal.partial {
                return Err(RecoveryActionError::ConfirmationOutdated);
            }
            if self.in_progress(&entry.report.scan.media) {
                return Err(RecoveryActionError::InProgress);
            }
            entry.step = RecoveryStep::Removing(copy.clone());
            let session = entry.report.scan.clone();
            state.busy = true;
            (session, validation, copy)
        };
        let partial = copy.is_partial();
        let (step, done) = match self.recovery.discard(&session, &validation) {
            Ok(discarded) => {
                info!(
                    removed = discarded.removed.len(),
                    partial, "the original of a repaired recording was removed"
                );
                (RecoveryStep::Removed { copy: copy.name }, true)
            }
            Err(error) => {
                warn!(
                    error = error_kind(&error),
                    io = ?io_kind(&error),
                    "the original was not removed"
                );
                (
                    RecoveryStep::RemoveFailed {
                        copy,
                        reason: error.to_string(),
                    },
                    false,
                )
            }
        };
        let mut state = self.lock();
        state.busy = false;
        if let Ok(entry) = state.entry_mut(removal.key) {
            entry.step = step;
            if done {
                entry.validation = None;
            }
        }
        Ok(())
    }

    fn keep_as_is(&self, key: RecordingKey) -> Result<(), RecoveryActionError> {
        let session = {
            let mut state = self.lock();
            if state.busy {
                return Err(RecoveryActionError::Busy);
            }
            let entry = state.entry_mut(key)?;
            if entry.report.scan.status != SessionStatus::Whole {
                return Err(RecoveryActionError::NotWhole);
            }
            match entry.step {
                RecoveryStep::Found
                | RecoveryStep::RepairFailed { .. }
                | RecoveryStep::KeepFailed { .. } => {}
                RecoveryStep::Kept => return Err(RecoveryActionError::AlreadyKept),
                _ => return Err(RecoveryActionError::AlreadyRepaired),
            }
            if self.in_progress(&entry.report.scan.media) {
                return Err(RecoveryActionError::InProgress);
            }
            entry.step = RecoveryStep::Keeping;
            let session = entry.report.scan.clone();
            state.busy = true;
            session
        };
        let step = self.keep(&session);
        let mut state = self.lock();
        state.busy = false;
        if let Ok(entry) = state.entry_mut(key) {
            entry.step = step;
        }
        Ok(())
    }
}

impl StartupRecoveryService {
    /// Repair `key` to a new copy of `extent`, or reuse a copy an earlier
    /// session made of every complete fragment, then check it.
    fn repair_with(
        &self,
        key: RecordingKey,
        extent: RepairExtent,
    ) -> Result<(), RecoveryActionError> {
        let session = {
            let mut state = self.lock();
            if state.busy {
                return Err(RecoveryActionError::Busy);
            }
            let entry = state.entry_mut(key)?;
            if !entry.report.scan.status.is_repairable() {
                return Err(RecoveryActionError::NotRepairable);
            }
            if extent == RepairExtent::ConfirmedOnly && confirmed_part(&entry.report.scan).is_none()
            {
                return Err(RecoveryActionError::NoConfirmedPart);
            }
            match entry.step {
                RecoveryStep::Found
                | RecoveryStep::RepairFailed { .. }
                | RecoveryStep::KeepFailed { .. } => {}
                RecoveryStep::Kept => return Err(RecoveryActionError::AlreadyKept),
                _ => return Err(RecoveryActionError::AlreadyRepaired),
            }
            if self.in_progress(&entry.report.scan.media) {
                return Err(RecoveryActionError::InProgress);
            }
            entry.step = RecoveryStep::Repairing;
            let session = entry.report.scan.clone();
            state.busy = true;
            session
        };
        let folder = self.folder_for_copy(&session);
        // An earlier copy holds every complete fragment: it is no copy of
        // the confirmed part only, which is always written anew.
        let earlier = match extent {
            RepairExtent::AllComplete => self.earlier_copy(&session, folder.as_deref()),
            RepairExtent::ConfirmedOnly => None,
        };
        let (step, validation) = if let Some((copy, validation)) = earlier {
            (RecoveryStep::Repaired(copy), Some(validation))
        } else {
            let (result, place) = self.copy_to(&session, extent, folder.as_deref());
            repaired(&session, result, place)
        };
        let mut state = self.lock();
        state.busy = false;
        if let Ok(entry) = state.entry_mut(key) {
            entry.step = step;
            entry.validation = validation;
        }
        Ok(())
    }

    /// The first copy an earlier session made of `session`, in the scan's
    /// order then in `folder`, that passes its check and holds all of the
    /// complete part, with that validation. Any such copy holds the same
    /// fragments.
    fn earlier_copy(
        &self,
        session: &SessionScan,
        folder: Option<&Path>,
    ) -> Option<(RepairedCopy, Validation)> {
        let (_canceller, cancel) = cancellation_pair();
        for (output, place) in self.earlier_copies(session, folder) {
            match self.recovery.validate(session, &output, &cancel) {
                Ok(validation) if validation.passed && validation.complete => {
                    let Some(held) = validation.found.clone() else {
                        continue;
                    };
                    let earlier = RepairOutput {
                        media: session.media.clone(),
                        output,
                        content: held,
                        extent: RepairExtent::AllComplete,
                        removed_leftovers: Vec::new(),
                    };
                    let copy = copy_of(session, &earlier, &validation, place);
                    info!(
                        partial = copy.is_partial(),
                        "an earlier copy passed its check; no new copy was written"
                    );
                    return Some((copy, validation));
                }
                Ok(validation) => info!(
                    passed = validation.passed,
                    "an earlier copy does not hold all of the complete part; writing a new one"
                ),
                Err(error) => warn!(
                    error = error_kind(&error),
                    io = ?io_kind(&error),
                    "an earlier copy could not be checked; writing a new one"
                ),
            }
        }
        None
    }

    /// Check the whole recording of `session` in place, then remove its
    /// journal only. The step it ends on.
    fn keep(&self, session: &SessionScan) -> RecoveryStep {
        let failed = |reason: String| RecoveryStep::KeepFailed { reason };
        let (_canceller, cancel) = cancellation_pair();
        let validation = match self.recovery.keep_as_is(session, &cancel) {
            Ok(validation) if validation.passed && validation.in_place => validation,
            Ok(validation) => {
                warn!(
                    mismatches = validation.mismatches.len(),
                    "a whole recording failed its check in place"
                );
                return failed("it does not read as complete any more".to_owned());
            }
            Err(error) => {
                warn!(
                    error = error_kind(&error),
                    io = ?io_kind(&error),
                    "a whole recording could not be checked in place"
                );
                return failed(error.to_string());
            }
        };
        match self.recovery.discard(session, &validation) {
            Ok(discarded) => {
                info!(
                    removed = discarded.removed.len(),
                    "a whole recording was kept as it is; its journal was removed"
                );
                RecoveryStep::Kept
            }
            Err(error) => {
                warn!(
                    error = error_kind(&error),
                    io = ?io_kind(&error),
                    "the journal of a whole recording was not removed"
                );
                failed(error.to_string())
            }
        }
    }
}

/// The recordings of `report` that need attention, keyed for scan `scan`.
fn listed(scan: u64, report: RecoveryReport) -> Listed {
    let total = report.sessions.len();
    let leftovers = report.orphan_leftovers.len();
    let dismissed = report
        .sessions
        .iter()
        .filter(|session| session.scan.dismissal.is_dismissed())
        .count();
    let entries: Vec<Entry> = report
        .sessions
        .into_iter()
        .filter(|session| session.needs_attention)
        .enumerate()
        .map(|(index, report)| Entry {
            key: RecordingKey {
                scan,
                index: u32::try_from(index).unwrap_or(u32::MAX),
            },
            report,
            step: RecoveryStep::Found,
            validation: None,
        })
        .collect();
    let count = |wanted: fn(SessionStatus) -> bool| {
        entries
            .iter()
            .filter(|entry| wanted(entry.report.scan.status))
            .count()
    };
    info!(
        recordings = total,
        attention = entries.len(),
        recoverable = count(|status| status == SessionStatus::Recoverable),
        whole = count(|status| status == SessionStatus::Whole),
        unrecoverable = count(|status| matches!(status, SessionStatus::Unrecoverable(_))),
        newer = count(|status| matches!(status, SessionStatus::NewerVersion { .. })),
        dismissed,
        leftovers,
        "recovery scan finished"
    );
    Listed { entries, leftovers }
}

/// The part of `session` its journal confirms as saved to disk, when a
/// repair of that part only would hold some but not all of its complete
/// fragments.
fn confirmed_part(session: &SessionScan) -> Option<ConfirmedPart> {
    if !session.status.is_repairable() {
        return None;
    }
    let confirmed = session.confirmed.as_ref()?;
    let recoverable = session.recoverable.as_ref()?;
    (confirmed.fragments > 0 && confirmed.fragments < recoverable.fragments).then(|| {
        ConfirmedPart {
            duration: confirmed.held(),
            fragments: confirmed.fragments,
            unconfirmed_fragments: recoverable.fragments - confirmed.fragments,
        }
    })
}

/// `report` without the recordings listed in `files`.
fn without(mut report: RecoveryReport, files: &[PathBuf]) -> RecoveryReport {
    report
        .sessions
        .retain(|session| !is_listed(&session.scan.media, files));
    report
}

/// Whether `media` is one of `files`, by file name ignoring ASCII case, as
/// the scanner matches the recordings in progress. Over-inclusive on
/// purpose: a recording wrongly taken as being written is only left alone.
fn is_listed(media: &Path, files: &[PathBuf]) -> bool {
    let Some(name) = media.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    files.iter().any(|file| {
        file.file_name()
            .and_then(|other| other.to_str())
            .is_some_and(|other| other.eq_ignore_ascii_case(name))
    })
}

/// The step a repair of `session` ended on, with the validation a removal
/// needs when the copy passed its check.
fn repaired(
    session: &SessionScan,
    result: Option<RepairResult>,
    place: CopyPlace,
) -> (RecoveryStep, Option<Validation>) {
    let failed = |reason: String| (RecoveryStep::RepairFailed { reason }, None);
    let Some(result) = result else {
        return failed("nothing was repaired".to_owned());
    };
    let output = match &result.repair {
        Ok(output) => output,
        Err(error) => {
            warn!(
                error = error_kind(error),
                io = ?io_kind(error),
                "a recording could not be repaired"
            );
            return failed(error.to_string());
        }
    };
    let copy = display_name(&output.output);
    match result.validation {
        Some(Ok(validation)) if validation.passed => {
            let repaired = copy_of(session, output, &validation, place);
            info!(
                partial = repaired.is_partial(),
                complete = validation.complete,
                "a recording was repaired and its copy passed its check"
            );
            (RecoveryStep::Repaired(repaired), Some(validation))
        }
        Some(Ok(validation)) => {
            warn!(
                mismatches = validation.mismatches.len(),
                "a repaired copy failed its check"
            );
            failed(format!("the copy \"{copy}\" does not match the recording"))
        }
        Some(Err(error)) => {
            warn!(
                error = error_kind(&error),
                io = ?io_kind(&error),
                "a repaired copy could not be checked"
            );
            failed(format!("the copy \"{copy}\" could not be checked: {error}"))
        }
        None => failed(format!("the copy \"{copy}\" was not checked")),
    }
}

/// What the checked copy `output` of `session` holds, and what it lacks.
/// A copy is partial when it holds less than the recording: always for an
/// interrupted (`Recoverable`) recording, whose cut end or damaged
/// fragments are never copied, and when it holds only part of the
/// complete fragments. Damaged fragments left out in the middle are not
/// counted as kept (ADR-0073).
fn copy_of(
    session: &SessionScan,
    output: &RepairOutput,
    validation: &Validation,
    place: CopyPlace,
) -> RepairedCopy {
    let held = validation.found.as_ref().unwrap_or(&output.content);
    let left_out = validation
        .expected
        .as_ref()
        .map_or(output.content.left_out, |expected| expected.left_out);
    let kept = held.duration.saturating_sub(left_out);
    let partial = !validation.complete || session.status == SessionStatus::Recoverable;
    let missing = partial.then(|| {
        let recoverable = session
            .recoverable
            .as_ref()
            .map_or(held.duration, |content| content.duration);
        let unkept = recoverable
            .saturating_sub(held.duration)
            .saturating_add(left_out);
        let tail = session.lost.as_ref().and_then(|lost| lost.at_least);
        let at_least = if unkept.is_zero() {
            tail
        } else {
            Some(unkept.saturating_add(tail.unwrap_or_default()))
        };
        let recording = session
            .fingerprints
            .media
            .map_or(held.bytes, |media| media.len);
        MissingEnd {
            at_least,
            bytes: recording.saturating_sub(held.bytes),
        }
    });
    RepairedCopy {
        name: display_name(&output.output),
        kept,
        missing,
        place,
    }
}

/// The kind of a recovery error, for logs: its messages name files.
fn error_kind(error: &RecoveryError) -> &'static str {
    match error {
        RecoveryError::DirectoryUnreadable { .. } => "folder unreadable",
        RecoveryError::NotRepairable { .. } => "not repairable",
        RecoveryError::NothingConfirmed { .. } => "nothing confirmed",
        RecoveryError::ChangedSinceScan { .. } => "changed since the scan",
        RecoveryError::InsufficientSpace { .. } => "not enough free space",
        RecoveryError::FreeSpaceUnknown { .. } => "free space unknown",
        RecoveryError::NoOutputName { .. } => "no name for the copy",
        RecoveryError::Cancelled => "cancelled",
        RecoveryError::NotAnOutput { .. } => "not a copy",
        RecoveryError::CopyCheckFailed { .. } => "copy check failed",
        RecoveryError::NotValidated { .. } => "not validated",
        RecoveryError::ChangedSinceValidation { .. } => "changed since the validation",
        RecoveryError::RecentlyModified { .. } => "recently modified",
        RecoveryError::NotDismissable { .. } => "not dismissable",
        RecoveryError::DismissUnsupported => "dismissal unsupported",
        RecoveryError::Io { .. } => "input or output error",
    }
}

/// What the operating system said, when it said anything.
fn io_kind(error: &RecoveryError) -> Option<io::ErrorKind> {
    match error {
        RecoveryError::DirectoryUnreadable { kind, .. }
        | RecoveryError::FreeSpaceUnknown { kind, .. }
        | RecoveryError::Io { kind, .. } => Some(*kind),
        _ => None,
    }
}
