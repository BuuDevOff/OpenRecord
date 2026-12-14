//! Progress of repairs and validations (ADR-0073) on real fragmented MP4
//! recordings written to disk: reports that only go up, come at most once
//! per hundredth of the work, end at the total, and a cancel from inside a
//! report that stops the step and leaves nothing behind.

mod support;

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::recovery::{
    RecoveryError, RecoveryPhase, RecoveryPort, RecoveryProgress, RecoveryScan, RepairExtent,
    SessionScan, SessionStatus, Validation,
};
use openrecord_application::services::recovery::{RecoveryService, RepairResult};
use openrecord_recovery::{FileRecovery, RecoveryConfig};
use support::{assert_same, fresh_dir, record, snapshot, End, Recording};

/// 300 frames, a keyframe every 30: 100 fragments of 3 frames.
fn long_clip(name: &str) -> Recording {
    let recording = record(name, 300, 30, End::Finalized);
    assert_eq!(recording.checkpoints.len(), 101);
    recording
}

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

fn session<'a>(scan: &'a RecoveryScan, name: &str) -> &'a SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

/// A cut recording, and a damaged one whose fragments after the damage
/// are kept.
fn write_recordings(dir: &Path) -> (Recording, Recording) {
    let cut = long_clip("cut.mp4");
    let end = usize::try_from(cut.checkpoints[90].bytes_written).unwrap() + 40;
    std::fs::write(dir.join("cut.mp4"), &cut.media[..end]).unwrap();
    std::fs::write(dir.join("cut.mp4.orjournal"), cut.journal_at(end as u64)).unwrap();
    let damaged = long_clip("damaged.mp4");
    let mut media = damaged.media.clone();
    let (start, _) = damaged.moof(40);
    media[start + 95] ^= 0x01;
    std::fs::write(dir.join("damaged.mp4"), &media).unwrap();
    std::fs::write(dir.join("damaged.mp4.orjournal"), &damaged.journal).unwrap();
    (cut, damaged)
}

/// The reports of one step: all of `phase`, over one total, starting at
/// zero, never going down, at most one per hundredth besides the first
/// and the last, and ending at the total.
fn assert_well_formed(reports: &[RecoveryProgress], phase: RecoveryPhase, total: u64) {
    assert!(reports.len() >= 3, "{reports:?}");
    assert!(reports.len() <= 102, "{} reports", reports.len());
    assert!(reports.iter().all(|report| report.phase == phase));
    assert!(reports.iter().all(|report| report.total == total));
    assert_eq!(reports[0].done, 0);
    assert!(reports.windows(2).all(|pair| pair[0].done < pair[1].done));
    assert_eq!(reports.last().unwrap().done, total);
}

#[test]
fn repairs_and_validations_report_how_far_they_got() {
    let dir = fresh_dir("progress_reports");
    write_recordings(&dir);
    let recovery = recovery();
    let found = recovery.scan(&dir, &[]).unwrap();
    let (_canceller, cancel) = cancellation_pair();
    for name in ["cut.mp4", "damaged.mp4"] {
        let session = session(&found, name);
        assert_eq!(session.status, SessionStatus::Recoverable);
        let media_len = session.fingerprints.media.unwrap().len;
        let reports = RefCell::new(Vec::new());
        let report = |progress: RecoveryProgress| reports.borrow_mut().push(progress);
        let output = recovery
            .repair_reporting(session, RepairExtent::AllComplete, &cancel, &report)
            .unwrap();
        let copy_len = output.content.bytes;
        // The recording walked, the copy written and walked.
        assert_well_formed(
            &reports.borrow(),
            RecoveryPhase::Repair,
            media_len + 2 * copy_len,
        );
        println!(
            "{name}: repair, {} reports over {} bytes of work",
            reports.borrow().len(),
            media_len + 2 * copy_len
        );
        reports.borrow_mut().clear();
        let validation = recovery
            .validate_reporting(session, &output.output, &cancel, &report)
            .unwrap();
        assert!(validation.passed, "{validation}");
        // The copy walked, the recording walked, the copy compared.
        assert_well_formed(
            &reports.borrow(),
            RecoveryPhase::Validation,
            media_len + 2 * copy_len,
        );
        println!(
            "{name}: validation, {} reports over {} bytes of work",
            reports.borrow().len(),
            media_len + 2 * copy_len
        );
    }
}

#[test]
fn a_cancel_from_inside_a_report_stops_the_step_and_leaves_nothing() {
    let dir = fresh_dir("progress_cancel");
    write_recordings(&dir);
    let recovery = recovery();
    let found = recovery.scan(&dir, &[]).unwrap();
    let damaged = session(&found, "damaged.mp4");

    // Half way through the repair.
    let before = snapshot(&dir);
    let (canceller, cancel) = cancellation_pair();
    let canceller = RefCell::new(Some(canceller));
    let last = RefCell::new(0);
    let report = |progress: RecoveryProgress| {
        *last.borrow_mut() = progress.done;
        if progress.per_mille() >= 500 {
            if let Some(canceller) = canceller.borrow_mut().take() {
                canceller.cancel();
            }
        }
    };
    let result = recovery.repair_reporting(damaged, RepairExtent::AllComplete, &cancel, &report);
    assert_eq!(result, Err(RecoveryError::Cancelled));
    assert_same(&before, &snapshot(&dir));
    println!("repair cancelled at {} bytes of work", last.borrow());

    // Half way through a validation: it records nothing to discard on.
    let (_canceller, cancel) = cancellation_pair();
    let output = recovery
        .repair(damaged, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let (canceller, cancel) = cancellation_pair();
    let canceller = RefCell::new(Some(canceller));
    let report = |progress: RecoveryProgress| {
        if progress.per_mille() >= 500 {
            if let Some(canceller) = canceller.borrow_mut().take() {
                canceller.cancel();
            }
        }
    };
    let result = recovery.validate_reporting(damaged, &output.output, &cancel, &report);
    assert_eq!(result, Err(RecoveryError::Cancelled));
    let claimed = Validation {
        media: damaged.media.clone(),
        output: output.output.clone(),
        in_place: false,
        passed: true,
        expected: None,
        found: None,
        complete: true,
        mismatches: Vec::new(),
    };
    let before = snapshot(&dir);
    assert!(matches!(
        recovery.discard(damaged, &claimed),
        Err(RecoveryError::NotValidated { .. })
    ));
    assert_same(&before, &snapshot(&dir));
}

#[test]
fn the_service_reports_each_session_in_turn() {
    let dir = fresh_dir("progress_service");
    write_recordings(&dir);
    let service = RecoveryService::new(Arc::new(recovery()));
    let report = service.scan(&dir, &[]).unwrap();
    let sessions: Vec<&SessionScan> = report
        .sessions
        .iter()
        .map(|session| &session.scan)
        .collect();
    let (_canceller, cancel) = cancellation_pair();
    let seen = Mutex::new(Vec::new());
    let results = service.repair_reporting(
        &sessions,
        RepairExtent::AllComplete,
        &cancel,
        &|index, progress| {
            seen.lock()
                .unwrap()
                .push((index, progress.phase, progress.done == progress.total));
        },
    );
    assert!(results.iter().all(RepairResult::succeeded));
    let seen = seen.into_inner().unwrap();
    // Each session's repair, then its validation, each ending complete.
    let ends: Vec<_> = seen
        .iter()
        .filter(|(_, _, end)| *end)
        .map(|(index, phase, _)| (*index, *phase))
        .collect();
    assert_eq!(
        ends,
        [
            (0, RecoveryPhase::Repair),
            (0, RecoveryPhase::Validation),
            (1, RecoveryPhase::Repair),
            (1, RecoveryPhase::Validation)
        ]
    );
    assert!(seen.windows(2).all(|pair| pair[0].0 <= pair[1].0));
}
