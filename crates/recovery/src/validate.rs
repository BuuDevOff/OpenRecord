//! Validate a repaired copy, and discard a recording after a passing
//! validation (ADR-0025).
//!
//! A copy passes when it is whole (it ends right after its last complete
//! fragment), its length is a fragment boundary of the recording, it holds
//! the same fragments, samples and durations per track as the recording
//! up to that boundary, and it equals the recording's first bytes byte for
//! byte. A recording kept as it is ("in place") passes when it is whole
//! and holds what its scan found. Either is refused when the recording or
//! its journal no longer has the length and modification time its scan
//! saw.
//!
//! A passing validation is recorded in memory with the lengths and
//! modification times of the recording, its journal and the checked file.
//! A discard is allowed only from such a record, made by the same
//! [`FileRecovery`](crate::FileRecovery) in this process, while all three
//! are unchanged and neither the recording nor its journal changed
//! recently. It removes the journal first, then the recording (only the
//! journal in place), and keeps the checked file.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::recovery::{
    display_name, Content, Discarded, FileFingerprint, ProgressReport, RecoveryError,
    RecoveryPhase, SessionScan, Validation, ValidationMismatch,
};

use crate::journal::FragmentChecksum;
use crate::journal::{journal_path_for, sync_parent};
use crate::naming::output_of;
use crate::progress::Meter;
use crate::repair::{cancelled, split_media, stopped, CHUNK};
use crate::scanner::{is_recent, session_checksums, Limits};
use crate::splice::{emit, EmitError, Plan};
use crate::walk::{walk_with, Keep, Stop, Walk, WalkLimits, WalkOptions, WalkOutcome};

/// A passing validation, as recorded for a later discard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Validated {
    output: PathBuf,
    in_place: bool,
    media: FileFingerprint,
    /// `None`: the recording had no journal.
    journal: Option<FileFingerprint>,
    checked: FileFingerprint,
}

/// Passing validations by recording.
#[derive(Debug, Default)]
pub(crate) struct Registry {
    validated: Mutex<HashMap<PathBuf, Validated>>,
}

impl Registry {
    fn with<T>(&self, work: impl FnOnce(&mut HashMap<PathBuf, Validated>) -> T) -> T {
        // A panic while holding the lock leaves a map that is still
        // consistent: every change is a single insert or remove.
        work(
            &mut self
                .validated
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }
}

fn fingerprint(file: &File) -> io::Result<FileFingerprint> {
    let metadata = file.metadata()?;
    Ok(FileFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// The fingerprint of the file at `path`, `None` when it does not exist.
fn fingerprint_at(path: &Path) -> Result<Option<FileFingerprint>, RecoveryError> {
    match File::open(path) {
        Ok(file) => fingerprint(&file)
            .map(Some)
            .map_err(|error| RecoveryError::io(path, &error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(RecoveryError::io(path, &error)),
    }
}

/// Whether `a` and `b` name the same directory.
fn same_directory(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// What differs between what was expected and what was found.
fn compare(expected: &Content, found: &Content) -> Vec<ValidationMismatch> {
    let mut mismatches = Vec::new();
    if expected.bytes != found.bytes {
        mismatches.push(ValidationMismatch::Length {
            expected: expected.bytes,
            found: found.bytes,
        });
    }
    if expected.fragments != found.fragments {
        mismatches.push(ValidationMismatch::Fragments {
            expected: expected.fragments,
            found: found.fragments,
        });
    }
    let same_tracks = expected.tracks.len() == found.tracks.len()
        && expected.tracks.iter().zip(&found.tracks).all(|(a, b)| {
            (a.track_id, a.kind, a.codec.as_str()) == (b.track_id, b.kind, b.codec.as_str())
        });
    if !same_tracks {
        mismatches.push(ValidationMismatch::Tracks);
        return mismatches;
    }
    for (expected, found) in expected.tracks.iter().zip(&found.tracks) {
        if expected.samples != found.samples {
            mismatches.push(ValidationMismatch::TrackSamples {
                track_id: expected.track_id,
                expected: expected.samples,
                found: found.samples,
            });
        }
        if expected.duration != found.duration {
            mismatches.push(ValidationMismatch::TrackDuration {
                track_id: expected.track_id,
                expected: expected.duration,
                found: found.duration,
            });
        }
    }
    mismatches
}

/// The offset of the first byte where the copy `b` differs from the bytes
/// the recording `a` gives for `plan`, or where one of them ends early.
fn first_difference(
    a: (&mut File, &Path),
    b: (&mut File, &Path),
    plan: (&Plan, &WalkLimits),
    meter: &mut Meter<'_>,
) -> Result<Option<u64>, RecoveryError> {
    let (a, a_path) = a;
    let (b, b_path) = b;
    let (plan, limits) = plan;
    b.seek(SeekFrom::Start(0))
        .map_err(|error| RecoveryError::io(b_path, &error))?;
    let mut b_buffer = vec![0_u8; CHUNK];
    let mut at = 0_u64;
    let mut difference = None;
    meter.pass();
    let mut compare = |expected: &[u8]| -> Result<bool, RecoveryError> {
        meter.at(at);
        meter.check()?;
        let mut done = 0;
        while done < expected.len() {
            let chunk = (expected.len() - done).min(CHUNK);
            let read = read_up_to(b, &mut b_buffer[..chunk])
                .map_err(|error| RecoveryError::io(b_path, &error))?;
            let expected = &expected[done..done + chunk];
            if let Some(index) = expected[..read]
                .iter()
                .zip(&b_buffer[..read])
                .position(|(x, y)| x != y)
            {
                difference = Some(at + index as u64);
                return Ok(false);
            }
            at += read as u64;
            if read < chunk {
                difference = Some(at);
                return Ok(false);
            }
            done += chunk;
        }
        Ok(true)
    };
    match emit(a, plan, limits, &mut compare) {
        Ok(()) => {}
        Err(EmitError::Sink(error)) => return Err(error),
        Err(EmitError::Source(error)) => return Err(RecoveryError::io(a_path, &error)),
    }
    if difference.is_none() && at < plan.len() {
        difference = Some(at);
    }
    Ok(difference)
}

/// Fill `buffer` as far as the file goes; the count read.
fn read_up_to(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

/// Open `path` read only and walk it, keeping the boundaries at `keep` and
/// checking `checksums`; the recording (`salvage`) past damage too, noting
/// what a Matroska copy of it needs.
fn open_and_walk(
    path: &Path,
    limits: &WalkLimits,
    (keep, checksums, salvage): (&[u64], &[FragmentChecksum], bool),
    mut meter: Option<&mut Meter<'_>>,
) -> Result<Walked, RecoveryError> {
    let mut file = File::open(path).map_err(|error| RecoveryError::io(path, &error))?;
    let fingerprint = fingerprint(&file).map_err(|error| RecoveryError::io(path, &error))?;
    let outcome = if let Some(meter) = meter.as_deref_mut() {
        meter.pass();
        let mut progress = meter.walk_progress();
        let options = WalkOptions {
            checksums,
            salvage,
            collect: salvage,
            progress: Some(&mut progress),
            ..WalkOptions::keep(Keep::At(keep))
        };
        walk_with(&mut file, fingerprint.len, limits, options)
    } else {
        let options = WalkOptions {
            checksums,
            salvage,
            collect: salvage,
            ..WalkOptions::keep(Keep::At(keep))
        };
        walk_with(&mut file, fingerprint.len, limits, options)
    };
    let outcome = outcome.map_err(|error| match meter {
        Some(meter) => stopped(meter, path, &error),
        None => RecoveryError::io(path, &error),
    })?;
    Ok((file, fingerprint, outcome))
}

/// Whether a walk covers the whole file and ends right after its last
/// fragment, without an index.
fn ends_with_a_fragment(walk: &Walk) -> bool {
    walk.stop == Stop::EndOfFile && !walk.has_index && walk.last().end == walk.len
}

/// Whether the system would let go of the file at `path` now. Opens it for
/// removal, which fails while another program holds it without sharing
/// that, and removes nothing.
#[cfg(windows)]
fn can_be_removed(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    const DELETE: u32 = 0x0001_0000;
    const FILE_SHARE_ALL: u32 = 0x7;
    File::options()
        .access_mode(DELETE)
        .share_mode(FILE_SHARE_ALL)
        .open(path)
        .map(drop)
}

/// Elsewhere an open file can be removed: only its folder can refuse,
/// which it does for the first of the two files.
#[cfg(not(windows))]
fn can_be_removed(path: &Path) -> io::Result<()> {
    fs::symlink_metadata(path).map(drop)
}

/// Refuse `checked` unless it is a regular file named as one of the
/// recording's copies, in the recording's folder or, when `elsewhere`, in
/// the folder chosen for copies this adapter wrote it to or found it in.
fn check_is_copy(
    session: &SessionScan,
    checked: &Path,
    elsewhere: bool,
) -> Result<(), RecoveryError> {
    let (directory, media_name) = split_media(&session.media)?;
    let parent = match checked.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let is_copy = checked
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(output_of)
        .is_some_and(|(source, _)| source == media_name);
    let regular = fs::symlink_metadata(checked).map_or(true, |metadata| metadata.is_file());
    if is_copy && regular && (elsewhere || same_directory(parent, &directory)) {
        Ok(())
    } else {
        Err(RecoveryError::NotAnOutput {
            name: display_name(checked),
        })
    }
}

/// The meter of a validation: the copy walked, the recording walked, the
/// copy compared.
fn validation_meter<'a>(
    session: &SessionScan,
    checked: &Path,
    in_place: bool,
    reading: &Limits,
    (cancel, progress): (&'a CancellationToken, ProgressReport<'a>),
) -> Meter<'a> {
    let media_len = session.fingerprints.media.map_or(0, |media| media.len);
    let copy_len = if in_place {
        0
    } else {
        fs::metadata(checked).map_or(0, |metadata| metadata.len())
    };
    Meter::new(
        RecoveryPhase::Validation,
        media_len.saturating_add(copy_len.saturating_mul(2)),
        reading.progress_steps,
        progress,
        cancel,
    )
}

/// A file opened, its fingerprint, and its walk.
type Walked = (File, FileFingerprint, WalkOutcome);

/// Walk the copy `checked` (unless the recording is checked in place),
/// then the recording, keeping its boundary at the copy's length.
fn walk_both(
    session: &SessionScan,
    checked: &Path,
    in_place: bool,
    (limits, checksums): (&WalkLimits, &[FragmentChecksum]),
    meter: &mut Meter<'_>,
) -> Result<(Option<Walked>, Walked), RecoveryError> {
    let copy = if in_place {
        None
    } else {
        Some(open_and_walk(
            checked,
            limits,
            (&[], &[], false),
            Some(&mut *meter),
        )?)
    };
    // The recording's boundary the copy should end at: its length, or for
    // Matroska the end of its last cluster, which keeps its offset.
    let copy_end = copy.as_ref().map(|(_, fingerprint, walk)| match walk {
        WalkOutcome::Walked(walk) if walk.matroska().is_some() => walk.last().end,
        _ => fingerprint.len,
    });
    let original = open_and_walk(
        &session.media,
        limits,
        (copy_end.as_slice(), checksums, true),
        Some(meter),
    )?;
    Ok((copy, original))
}

/// Check `checked`, a repaired copy of `session` or the recording itself.
/// Refused when the recording or its journal changed since the scan of
/// `session`. A passing validation is recorded in `registry`; any other,
/// and a refusal for such a change, replaces an earlier one of the same
/// recording.
pub(crate) fn validate(
    reading: &Limits,
    registry: &Registry,
    session: &SessionScan,
    (checked, elsewhere): (&Path, bool),
    (cancel, progress): (&CancellationToken, ProgressReport<'_>),
) -> Result<Validation, RecoveryError> {
    let name = session.media_name();
    if !session.status.is_repairable() {
        return Err(RecoveryError::NotRepairable {
            name,
            status: session.status,
        });
    }
    let in_place = checked == session.media;
    if !in_place {
        check_is_copy(session, checked, elsewhere)?;
    }
    cancelled(cancel)?;
    let limits = &reading.walk;
    // The recording is walked as the scan walked it, against its journal's
    // checksums. A recording or a journal changed since the scan is
    // refused, the recording named first; both are checked again below,
    // on the handles the checks read.
    let withdraw = |error: RecoveryError| {
        registry.with(|validated| validated.remove(&session.media));
        Err(error)
    };
    if fingerprint_at(&session.media)? != session.fingerprints.media {
        return withdraw(RecoveryError::ChangedSinceScan {
            name: display_name(&session.media),
        });
    }
    let checksums = match session_checksums(reading, session) {
        Err(error @ RecoveryError::ChangedSinceScan { .. }) => return withdraw(error),
        other => other?,
    };
    let journal_path = journal_path_for(&session.media);
    let journal = fingerprint_at(&journal_path)?;
    let mut meter = validation_meter(session, checked, in_place, reading, (cancel, progress));
    let (copy, (mut original, media, original_walk)) =
        walk_both(session, checked, in_place, (limits, &checksums), &mut meter)?;
    // The recording and its journal must still be as the scan saw them:
    // the session's status, and the journal version it was read with, come
    // from them. A recording that grew since would otherwise validate an
    // older, shorter copy, and a discard would then remove the longer
    // recording; a journal replaced since (by a newer version's, say)
    // would be removed unread.
    let changed = [
        (Some(media) != session.fingerprints.media, &session.media),
        (journal != session.fingerprints.journal, &journal_path),
    ]
    .into_iter()
    .find_map(|(changed, path)| changed.then_some(path));
    if let Some(path) = changed {
        registry.with(|validated| validated.remove(&session.media));
        return Err(RecoveryError::ChangedSinceScan {
            name: display_name(path),
        });
    }
    let mut validation = Validation {
        media: session.media.clone(),
        output: checked.to_path_buf(),
        in_place,
        passed: false,
        expected: None,
        found: None,
        complete: false,
        mismatches: Vec::new(),
    };
    let checked_fingerprint = if let Some((mut copy, copy_fingerprint, copy_walk)) = copy {
        let plan = validate_copy(&original_walk, &copy_walk, &mut validation);
        if let (true, Some(plan)) = (validation.mismatches.is_empty(), plan) {
            validation.mismatches.extend(
                first_difference(
                    (&mut original, &session.media),
                    (&mut copy, checked),
                    (&plan, limits),
                    &mut meter,
                )?
                .map(|offset| ValidationMismatch::Bytes { offset }),
            );
        }
        copy_fingerprint
    } else {
        validate_in_place(session, &original_walk, &mut validation);
        media
    };
    validation.passed = passes(&validation);
    meter.finish();
    registry.with(|validated| {
        if validation.passed {
            validated.insert(
                session.media.clone(),
                Validated {
                    output: checked.to_path_buf(),
                    in_place,
                    media,
                    journal,
                    checked: checked_fingerprint,
                },
            );
        } else {
            validated.remove(&session.media);
        }
    });
    Ok(validation)
}

/// A validation passes when it found nothing wrong and knows both what
/// was expected and what was found.
fn passes(validation: &Validation) -> bool {
    validation.mismatches.is_empty() && validation.expected.is_some() && validation.found.is_some()
}

/// The recording itself, to be kept as it is: whole, and holding what its
/// scan found.
fn validate_in_place(session: &SessionScan, walk: &WalkOutcome, validation: &mut Validation) {
    validation.expected.clone_from(&session.recoverable);
    let WalkOutcome::Walked(walk) = walk else {
        validation
            .mismatches
            .push(ValidationMismatch::HeaderUnusable);
        return;
    };
    let found = walk.content(walk.last());
    if walk.stop != Stop::EndOfFile {
        validation.mismatches.push(ValidationMismatch::NotWhole {
            stop: walk.stop.reason(),
        });
    }
    if let Some(expected) = &session.recoverable {
        validation.mismatches.extend(compare(expected, &found));
    }
    validation.complete = walk.stop == Stop::EndOfFile;
    validation.found = Some(found);
}

/// A repaired copy: whole, ending at a boundary of the recording, and
/// holding what the recording holds up to there; or holding every whole
/// fragment a salvaging walk of the recording kept. The plan its bytes
/// must follow, when it is one of these.
fn validate_copy(
    original: &WalkOutcome,
    copy: &WalkOutcome,
    validation: &mut Validation,
) -> Option<Plan> {
    let WalkOutcome::Walked(copy) = copy else {
        validation
            .mismatches
            .push(ValidationMismatch::HeaderUnusable);
        return None;
    };
    if copy.matroska().is_some() {
        return validate_matroska_copy(original, copy, validation);
    }
    let found = copy.content(copy.last());
    if !ends_with_a_fragment(copy) {
        validation.mismatches.push(ValidationMismatch::NotWhole {
            stop: copy.stop.reason(),
        });
    }
    let WalkOutcome::Walked(original) = original else {
        validation
            .mismatches
            .push(ValidationMismatch::NotABoundary { len: copy.len });
        validation.found = Some(found);
        return None;
    };
    let prefix = original
        .boundary_at(copy.len)
        .filter(|boundary| boundary.fragments > 0);
    let expected = if let Some(boundary) = prefix {
        validation.complete = boundary.end == original.last().end && original.salvage.is_none();
        Some(original.content(boundary))
    } else {
        let recovered = original.recovered();
        (original.salvage.is_some() && recovered.bytes == copy.len).then(|| {
            validation.complete = true;
            recovered
        })
    };
    let plan = expected
        .as_ref()
        .and_then(|expected| Plan::for_target(original, expected));
    match &expected {
        Some(expected) => validation.mismatches.extend(compare(expected, &found)),
        None => validation
            .mismatches
            .push(ValidationMismatch::NotABoundary { len: copy.len }),
    }
    validation.expected = expected;
    validation.found = Some(found);
    plan
}

/// A repaired copy of a Matroska recording: whole, its clusters ending at
/// a boundary of the recording past at least one cluster, and holding
/// what the recording holds up to there. Its bytes past the clusters are
/// the `Cues`, which the plan gives and the byte comparison checks.
fn validate_matroska_copy(
    original: &WalkOutcome,
    copy: &Walk,
    validation: &mut Validation,
) -> Option<Plan> {
    let found = copy.content(copy.last());
    if copy.stop != Stop::EndOfFile {
        validation.mismatches.push(ValidationMismatch::NotWhole {
            stop: copy.stop.reason(),
        });
    }
    let boundary = match original {
        WalkOutcome::Walked(original) => original
            .boundary_at(found.bytes)
            .filter(|boundary| boundary.fragments > 0)
            .map(|boundary| (original, boundary)),
        WalkOutcome::Header(_) => None,
    };
    let Some((original, boundary)) = boundary else {
        validation
            .mismatches
            .push(ValidationMismatch::NotABoundary { len: copy.len });
        validation.found = Some(found);
        return None;
    };
    validation.complete = boundary.end == original.last().end;
    let expected = original.content(boundary);
    validation.mismatches.extend(compare(&expected, &found));
    let plan = Plan::for_target(original, &expected);
    match &plan {
        // No copy of that boundary can be made: nothing to compare with.
        None => validation
            .mismatches
            .push(ValidationMismatch::NotABoundary { len: copy.len }),
        // Nothing may follow the Cues the plan writes.
        Some(plan) if plan.len() != copy.len => {
            validation.mismatches.push(ValidationMismatch::Length {
                expected: plan.len(),
                found: copy.len,
            });
        }
        Some(_) => {}
    }
    validation.expected = Some(expected);
    validation.found = Some(found);
    plan
}

/// Remove the recording (and its journal) of a passing validation.
pub(crate) fn discard(
    limits: &WalkLimits,
    registry: &Registry,
    recent_window: Duration,
    session: &SessionScan,
    validation: &Validation,
) -> Result<Discarded, RecoveryError> {
    let name = session.media_name();
    let record = registry
        .with(|validated| validated.get(&session.media).cloned())
        .filter(|record| {
            validation.passed
                && validation.media == session.media
                && validation.output == record.output
                && validation.in_place == record.in_place
        })
        .ok_or_else(|| RecoveryError::NotValidated { name: name.clone() })?;
    let journal_path = journal_path_for(&session.media);
    let changed = |path: &Path| RecoveryError::ChangedSinceValidation {
        name: display_name(path),
    };
    // Everything as validated, read again now.
    if fingerprint_at(&session.media)? != Some(record.media) {
        return Err(changed(&session.media));
    }
    if fingerprint_at(&journal_path)? != record.journal {
        return Err(changed(&journal_path));
    }
    if fingerprint_at(&record.output)? != Some(record.checked) {
        return Err(changed(&record.output));
    }
    let now = SystemTime::now();
    for (path, fingerprint) in [
        (&session.media, Some(record.media)),
        (&journal_path, record.journal),
    ] {
        if is_recent(fingerprint, recent_window, now) {
            return Err(RecoveryError::RecentlyModified {
                name: display_name(path),
            });
        }
    }
    // The kept file is still whole.
    let (_, _, outcome) = open_and_walk(&record.output, limits, (&[], &[], false), None)?;
    let whole = match &outcome {
        WalkOutcome::Walked(walk) if record.in_place => walk.stop == Stop::EndOfFile,
        // A Matroska copy ends with its Cues.
        WalkOutcome::Walked(walk) if walk.matroska().is_some() => walk.stop == Stop::EndOfFile,
        WalkOutcome::Walked(walk) => ends_with_a_fragment(walk),
        WalkOutcome::Header(_) => false,
    };
    if !whole {
        return Err(changed(&record.output));
    }

    // The journal first: if the process dies in between, what is left is
    // a recording without a journal next to its validated copy, which the
    // next scan shows again. The other order would leave a journal of a
    // missing recording.
    let mut removed = Vec::new();
    let mut targets = Vec::new();
    if record.journal.is_some() {
        targets.push(journal_path);
    }
    if !record.in_place {
        targets.push(session.media.clone());
    }
    // Asked before anything goes: a recording a player holds open stays,
    // and so must its journal.
    for path in &targets {
        can_be_removed(path).map_err(|error| RecoveryError::io(path, &error))?;
    }
    for path in targets {
        if let Err(error) = fs::remove_file(&path) {
            // The validation still stands for what is left, so the user
            // can try again.
            if !removed.is_empty() {
                registry.with(|validated| {
                    if let Some(record) = validated.get_mut(&session.media) {
                        record.journal = None;
                    }
                });
            }
            return Err(RecoveryError::io(&path, &error));
        }
        removed.push(path);
    }
    registry.with(|validated| validated.remove(&session.media));
    sync_parent(&session.media).map_err(|error| RecoveryError::io(&session.media, &error))?;
    Ok(Discarded {
        removed,
        kept: vec![record.output],
    })
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::recovery::{TrackContent, TrackKind};

    use super::*;

    fn content(samples: u64, millis: u64) -> Content {
        Content {
            left_out: Duration::ZERO,
            bytes: 1_000,
            fragments: 2,
            samples,
            duration: Duration::from_millis(millis),
            tracks: vec![TrackContent {
                track_id: 1,
                kind: TrackKind::Video,
                codec: "av01".into(),
                samples,
                duration: Duration::from_millis(millis),
            }],
        }
    }

    #[test]
    fn differences_are_listed_field_by_field() {
        assert_eq!(compare(&content(6, 200), &content(6, 200)), vec![]);
        let mut found = content(5, 166);
        found.bytes = 900;
        found.fragments = 1;
        assert_eq!(
            compare(&content(6, 200), &found),
            vec![
                ValidationMismatch::Length {
                    expected: 1_000,
                    found: 900
                },
                ValidationMismatch::Fragments {
                    expected: 2,
                    found: 1
                },
                ValidationMismatch::TrackSamples {
                    track_id: 1,
                    expected: 6,
                    found: 5
                },
                ValidationMismatch::TrackDuration {
                    track_id: 1,
                    expected: Duration::from_millis(200),
                    found: Duration::from_millis(166)
                },
            ]
        );
        let mut other_codec = content(6, 200);
        other_codec.tracks[0].codec = "avc1".into();
        assert_eq!(
            compare(&content(6, 200), &other_codec),
            vec![ValidationMismatch::Tracks]
        );
    }
}
