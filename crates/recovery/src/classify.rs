//! Classify a recording from its walk and its journal (ADR-0025).
//!
//! Pure: the scanner reads the files, this module decides. The rules are
//! applied in the order of the ADR-0025 classification table, then the
//! journal is cross-checked against the walk, which never widens what is
//! recovered.

use std::io;
use std::path::PathBuf;

use openrecord_application::ports::recovery::{
    Content, Dismissal, Fingerprints, JournalFinding, LostBasis, LostTail, RecoveryProblem,
    SessionScan, SessionStatus, StopReason, UnrecoverableReason,
};

use crate::journal::{
    finished_in_place, known_container, read_journal, JournalCheckpoint, JournalReadError,
    JournalState, JOURNAL_VERSION,
};
use crate::naming::names_media;
use crate::walk::{HeaderFailure, Stop, Walk, WalkOutcome};

/// What the scanner made of a journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JournalRead {
    /// No journal file.
    Missing,
    /// A journal file exists but was not read.
    NotRead,
    /// The file could not be read, or is far larger than a journal.
    Unreadable,
    /// No valid header (or version 0).
    Corrupt,
    /// Written by a newer version.
    NewerVersion(u32),
    /// The header names another file.
    NamesOtherFile,
    /// Read and usable.
    Usable {
        state: Box<JournalState>,
        /// A complete record after the valid ones is damaged.
        damaged_record: bool,
    },
}

/// Interpret the bytes of the journal of the recording named `media`.
/// Trailing bytes with a newline are a damaged record; without one, a
/// record torn by the crash, which is normal.
pub(crate) fn interpret_journal(data: &[u8], media: &str) -> JournalRead {
    match read_journal(data) {
        Err(JournalReadError::UnsupportedVersion(version)) if version > JOURNAL_VERSION => {
            JournalRead::NewerVersion(version)
        }
        Err(_) => JournalRead::Corrupt,
        Ok(state) if !names_media(&state.header.media, media) => JournalRead::NamesOtherFile,
        Ok(state) => {
            let valid = usize::try_from(state.valid_len).unwrap_or(data.len());
            let damaged_record = data.get(valid..).unwrap_or_default().contains(&b'\n');
            JournalRead::Usable {
                state: Box::new(state),
                damaged_record,
            }
        }
    }
}

/// What the scanner made of the recording file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaRead {
    /// Not opened: in progress, or refused because of its journal.
    NotRead,
    Missing,
    Unreadable(io::ErrorKind),
    Read {
        len: u64,
        walk: WalkOutcome,
    },
}

/// Whether the scanner must read the recording at all. The file says
/// what it is (an MP4 or a Matroska file); a journal naming a container
/// recovery does not know is not followed.
pub(crate) fn media_needed(in_progress: bool, journal: &JournalRead) -> bool {
    match journal {
        _ if in_progress => false,
        JournalRead::NewerVersion(_) => false,
        JournalRead::Usable { state, .. } => known_container(&state.header.container),
        _ => true,
    }
}

/// Everything known about one recording.
#[derive(Debug, Clone)]
pub(crate) struct Inputs {
    pub media: PathBuf,
    pub journal_path: Option<PathBuf>,
    pub in_progress: bool,
    pub journal: JournalRead,
    pub media_read: MediaRead,
    pub fingerprints: Fingerprints,
    pub recently_modified: bool,
    pub outputs: Vec<PathBuf>,
    pub leftovers: Vec<PathBuf>,
}

fn finding(journal: &JournalRead) -> JournalFinding {
    match journal {
        JournalRead::Missing => JournalFinding::Missing,
        JournalRead::NotRead => JournalFinding::NotRead,
        JournalRead::Unreadable => JournalFinding::Unreadable,
        JournalRead::Corrupt => JournalFinding::Corrupt,
        JournalRead::NewerVersion(version) => JournalFinding::NewerVersion { version: *version },
        JournalRead::NamesOtherFile => JournalFinding::NamesOtherFile,
        JournalRead::Usable { state, .. } if !known_container(&state.header.container) => {
            JournalFinding::UnsupportedContainer(state.header.container.clone())
        }
        JournalRead::Usable {
            state,
            damaged_record,
        } => JournalFinding::Valid {
            finalized: state.finalized.is_some(),
            damaged_record: *damaged_record,
        },
    }
}

/// Classify one recording.
pub(crate) fn classify(inputs: Inputs) -> SessionScan {
    let mut scan = SessionScan {
        media: inputs.media,
        journal: inputs.journal_path,
        status: SessionStatus::InProgress,
        journal_finding: finding(&inputs.journal),
        fingerprints: inputs.fingerprints,
        recoverable: None,
        confirmed: None,
        stop: None,
        lost: None,
        outputs: inputs.outputs,
        leftovers: inputs.leftovers,
        recently_modified: inputs.recently_modified,
        problems: Vec::new(),
        dismissal: Dismissal::None,
    };
    scan.status = status(
        inputs.in_progress,
        &inputs.journal,
        &inputs.media_read,
        &mut scan,
    );
    if scan.recently_modified {
        scan.problems.push(RecoveryProblem::RecentlyModified);
    }
    if !scan.leftovers.is_empty() {
        scan.problems.push(RecoveryProblem::InterruptedRepair {
            files: scan.leftovers.len(),
        });
    }
    scan
}

fn status(
    in_progress: bool,
    journal: &JournalRead,
    media: &MediaRead,
    scan: &mut SessionScan,
) -> SessionStatus {
    use SessionStatus::{Clean, InProgress, Unrecoverable};
    use UnrecoverableReason as Reason;

    if in_progress {
        return InProgress;
    }
    let state = match journal {
        JournalRead::NewerVersion(version) => {
            return SessionStatus::NewerVersion { version: *version };
        }
        JournalRead::Usable { state, .. } if !known_container(&state.header.container) => {
            return Unrecoverable(Reason::UnsupportedContainer);
        }
        JournalRead::Usable { state, .. } => Some(&**state),
        _ => None,
    };
    if let Some(problem) = journal_problem(journal) {
        scan.problems.push(problem);
    }
    let has_journal = !matches!(journal, JournalRead::Missing);
    let (len, walk) = match media {
        MediaRead::NotRead => return Unrecoverable(Reason::Unreadable),
        MediaRead::Missing => return Unrecoverable(Reason::MediaMissing),
        MediaRead::Unreadable(kind) => {
            scan.problems
                .push(RecoveryProblem::MediaUnreadable { kind: *kind });
            return Unrecoverable(Reason::Unreadable);
        }
        MediaRead::Read { len: 0, .. } => {
            let stopped_empty = state
                .and_then(|state| state.finalized)
                .is_some_and(|finalized| {
                    let committed = finalized.committed;
                    (
                        committed.bytes_written,
                        committed.fragments,
                        committed.samples,
                    ) == (0, 0, 0)
                });
            return if stopped_empty {
                Clean
            } else {
                Unrecoverable(Reason::Empty)
            };
        }
        MediaRead::Read { len, walk } => (*len, walk),
    };
    // A recording finished in place as classic MP4 or MOV (ADR-0264)
    // grew by its moov after its final record.
    let finished_as_recorded = state.is_some_and(|state| {
        state.finalized.is_some_and(|finalized| {
            let written = finalized.committed.bytes_written;
            written == len || (finished_in_place(&state.header.container) && written < len)
        })
    });
    let walk = match walked(walk, has_journal, finished_as_recorded) {
        Ok(walk) => walk,
        Err(status) => return status,
    };
    describe_walk(walk, len, scan);
    let recovered = walk.recovered();
    let status = if recovered.fragments == 0 {
        Unrecoverable(Reason::NoCompleteFragment)
    } else if walk.stop != Stop::EndOfFile {
        SessionStatus::Recoverable
    } else {
        match (journal, state.and_then(|state| state.finalized)) {
            (JournalRead::Missing, _) => Clean,
            (_, Some(finalized)) if matches_file(&finalized, len, &recovered) => {
                if finalized.committed.duration.abs_diff(recovered.duration)
                    > walk.duration_tolerance()
                {
                    scan.problems.push(RecoveryProblem::DurationDiffers {
                        journal: finalized.committed.duration,
                        file: recovered.duration,
                    });
                }
                if finalized.durable {
                    scan.confirmed = Some(recovered.clone());
                }
                Clean
            }
            (_, Some(_)) => {
                scan.problems.push(RecoveryProblem::FinishedButChanged);
                SessionStatus::Whole
            }
            _ => SessionStatus::Whole,
        }
    };
    if matches!(status, SessionStatus::Whole | SessionStatus::Recoverable) {
        if let Some(state) = state {
            cross_check(walk, &recovered, state, scan);
        }
    }
    if status != Clean {
        scan.lost = lost_tail(walk, len, &recovered, state);
    }
    if status != Unrecoverable(Reason::NoCompleteFragment) {
        scan.recoverable = Some(recovered);
    }
    status
}

fn journal_problem(journal: &JournalRead) -> Option<RecoveryProblem> {
    match journal {
        JournalRead::Corrupt => Some(RecoveryProblem::JournalCorrupt),
        JournalRead::Unreadable => Some(RecoveryProblem::JournalUnreadable),
        JournalRead::NamesOtherFile => Some(RecoveryProblem::JournalNamesOtherFile),
        JournalRead::Usable {
            damaged_record: true,
            ..
        } => Some(RecoveryProblem::JournalDamagedRecord),
        _ => None,
    }
}

/// The walk of a recording, or the status of a file whose walk says it
/// is not one or cannot be read: `has_journal` when a journal says it is
/// a recording, `finished_as_recorded` when its final record has the
/// file's length.
fn walked(
    walk: &WalkOutcome,
    has_journal: bool,
    finished_as_recorded: bool,
) -> Result<&Walk, SessionStatus> {
    use SessionStatus::{Clean, NotARecording, Unrecoverable};
    use UnrecoverableReason as Reason;

    match walk {
        WalkOutcome::Header(HeaderFailure::Incomplete) => {
            Err(Unrecoverable(Reason::HeaderIncomplete))
        }
        // A classic MP4 or MOV cut before its moov, journaled or not.
        WalkOutcome::Header(HeaderFailure::MovieMissing) => {
            Err(Unrecoverable(Reason::MovieMissing))
        }
        WalkOutcome::Header(_) if !has_journal => Err(NotARecording),
        // A classic file finished as its journal recorded it is whole and
        // needs nothing: a recording finished in place as classic MP4 or
        // MOV at its stop (ADR-0264).
        WalkOutcome::Header(HeaderFailure::NotFragmented) if finished_as_recorded => Err(Clean),
        WalkOutcome::Header(HeaderFailure::NotFragmented) => {
            Err(Unrecoverable(Reason::NotFragmented))
        }
        WalkOutcome::Header(_) => Err(Unrecoverable(Reason::HeaderDamaged)),
        // A Matroska file another application wrote, with no journal.
        WalkOutcome::Walked(walk)
            if !has_journal && walk.matroska().is_some_and(|layout| !layout.ours) =>
        {
            Err(NotARecording)
        }
        WalkOutcome::Walked(walk) => Ok(walk),
    }
}

/// A final record matches a whole file when it counts the same bytes,
/// fragments and samples.
pub(crate) fn matches_file(finalized: &JournalCheckpoint, len: u64, recovered: &Content) -> bool {
    let committed = finalized.committed;
    committed.bytes_written == len
        && committed.fragments == recovered.fragments
        && committed.samples == recovered.samples
}

/// The stop reason and its problem, what was left out on the way, and the
/// timeline notes.
fn describe_walk(walk: &Walk, len: u64, scan: &mut SessionScan) {
    let after = len.saturating_sub(walk.kept_end());
    if let Some(salvage) = &walk.salvage {
        for gap in &salvage.gaps {
            scan.problems.push(RecoveryProblem::LeftOut {
                fragment: gap.first_fragment,
                fragments: gap.fragments,
                found: gap.found.reason(),
                bytes: gap.end - gap.start,
                duration: gap.duration,
                resumes_on_keyframe: gap.resumes_on_sync,
            });
        }
    }
    let (stop, problem) = match walk.final_stop() {
        Stop::EndOfFile => (StopReason::EndOfFile, None),
        Stop::Cut { .. } => (
            StopReason::Cut,
            Some(RecoveryProblem::Truncated { bytes: after }),
        ),
        Stop::Damaged { fragment, defect } => (
            StopReason::Damaged {
                fragment: *fragment,
                defect: *defect,
            },
            Some(RecoveryProblem::Damaged {
                fragment: *fragment,
                defect: *defect,
                bytes: after,
            }),
        ),
        Stop::Unwritten => (
            StopReason::Unwritten,
            Some(RecoveryProblem::Unwritten { bytes: after }),
        ),
    };
    scan.stop = Some(stop);
    scan.problems.extend(problem);
    for note in &walk.notes {
        let track_id = walk.init.tracks.get(note.track).map_or(0, |track| track.id);
        scan.problems.push(if note.found > note.expected {
            RecoveryProblem::TimelineGap {
                track_id,
                fragment: note.fragment,
                gap: walk.track_duration(note.track, note.found - note.expected),
            }
        } else {
            RecoveryProblem::TimelineOverlap {
                track_id,
                fragment: note.fragment,
                overlap: walk.track_duration(note.track, note.expected - note.found),
            }
        });
    }
    if walk.more_notes > 0 {
        scan.problems.push(RecoveryProblem::MoreTimelineChanges {
            count: walk.more_notes,
        });
    }
}

/// The journal's last record made after a sync of the recording: a durable
/// final record, else the last durable checkpoint.
fn durable_record(state: &JournalState) -> Option<JournalCheckpoint> {
    state
        .finalized
        .filter(|finalized| finalized.durable)
        .or(state.last_durable_checkpoint)
}

/// The offsets whose boundaries the walk of the recording must keep for
/// [`classify`]: where the journal's durable record ends.
pub(crate) fn journal_boundaries(journal: &JournalRead) -> Vec<u64> {
    match journal {
        JournalRead::Usable { state, .. } => durable_record(state)
            .map(|record| record.committed.bytes_written)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// Confirm what the journal says was synced, without ever widening what
/// the walk recovered.
fn cross_check(walk: &Walk, recovered: &Content, state: &JournalState, scan: &mut SessionScan) {
    let Some(durable) = durable_record(state) else {
        // Time left out after damage is not held, so not unconfirmed.
        scan.problems.push(RecoveryProblem::NotConfirmed {
            duration: recovered.held(),
        });
        return;
    };
    let committed = durable.committed;
    // Past the first damage the file is not what the journal saw synced.
    if committed.bytes_written > walk.last().end {
        scan.problems.push(RecoveryProblem::JournalAheadOfFile);
        return;
    }
    let confirmed = walk
        .boundary_at(committed.bytes_written)
        .map(|boundary| walk.content(boundary))
        .filter(|content| {
            content.fragments == committed.fragments && content.samples == committed.samples
        });
    let Some(confirmed) = confirmed else {
        scan.problems.push(RecoveryProblem::JournalDisagrees);
        return;
    };
    if confirmed.bytes < recovered.bytes {
        // Time left out after damage is not held, so not unconfirmed.
        scan.problems.push(RecoveryProblem::NotConfirmed {
            duration: recovered.held().saturating_sub(confirmed.duration),
        });
    }
    scan.confirmed = Some(confirmed);
}

/// What is known to be lost after the recoverable prefix: always a lower
/// bound, never a guess.
fn lost_tail(
    walk: &Walk,
    len: u64,
    recovered: &Content,
    state: Option<&JournalState>,
) -> Option<LostTail> {
    let bytes_after_prefix = if *walk.final_stop() == Stop::EndOfFile {
        0
    } else {
        len.saturating_sub(walk.kept_end())
    };
    let from_header = match walk.final_stop() {
        Stop::Cut {
            cut_fragment: Some(ticks),
        } => ticks
            .iter()
            .enumerate()
            .map(|(track, &ticks)| walk.track_duration(track, ticks))
            .max()
            .filter(|duration| !duration.is_zero()),
        _ => None,
    };
    let from_journal = state
        .and_then(|state| {
            [state.last_checkpoint, state.finalized]
                .into_iter()
                .flatten()
                .map(|record| record.committed.duration)
                .max()
        })
        .map(|written| written.saturating_sub(recovered.duration))
        .filter(|duration| !duration.is_zero());
    let (at_least, basis) = match (from_header, from_journal) {
        (Some(header), Some(journal)) if journal > header => (Some(journal), LostBasis::Journal),
        (Some(header), _) => (Some(header), LostBasis::CutFragmentHeader),
        (None, Some(journal)) => (Some(journal), LostBasis::Journal),
        (None, None) => (None, LostBasis::Unknown),
    };
    (bytes_after_prefix > 0 || at_least.is_some()).then_some(LostTail {
        bytes_after_prefix,
        at_least,
        basis,
    })
}

#[cfg(test)]
mod tests;
