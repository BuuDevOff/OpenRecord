//! Dismissing unrecoverable recordings, and repairing the confirmed part
//! only, on real files in temporary folders (ADR-0126).
//!
//! A dismissal may only add its marker next to the recording; a scan
//! never writes anything, a stale or damaged marker included. Each restart
//! is a new `FileRecovery` and a new use case, as in the app.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::recovery::{
    Dismissal, RecoveryError, RecoveryPort, RecoveryProblem, RecoveryScan, SessionScan,
    SessionStatus, UnrecoverableReason,
};
use openrecord_application::ports::startup_recovery::{
    ActiveOutputs, ConfirmedDismissal, ConfirmedPart, ConfirmedRemoval, OutputsInProgress,
    RecoveryActionError, RecoveryItem, RecoveryStatus, RecoveryStep, StartupRecovery,
};
use openrecord_application::services::recovery::RecoveryService;
use openrecord_application::services::startup_recovery::StartupRecoveryService;
use openrecord_recovery::{FileRecovery, RecoveryConfig};
use support::{assert_same, fresh_dir, raw_header, record, snapshot, End};

/// Recovery with the recent flag disabled: these files were all written a
/// moment ago.
fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

/// Scan `dir` with a new adapter, checking that nothing changed.
fn scan(dir: &Path) -> RecoveryScan {
    let before = snapshot(dir);
    let found = recovery().scan(dir, &[]).unwrap();
    assert_same(&before, &snapshot(dir));
    found
}

fn session<'a>(scan: &'a RecoveryScan, name: &str) -> &'a SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

/// The names of the recordings a report lists.
fn listed(dir: &Path) -> Vec<String> {
    RecoveryService::new(Arc::new(recovery()))
        .scan(dir, &[])
        .unwrap()
        .attention()
        .map(|session| session.scan.media_name())
        .collect()
}

/// An empty recording with its journal: nothing can be recovered.
fn write_empty(dir: &Path, name: &str) {
    fs::write(dir.join(name), b"").unwrap();
    fs::write(dir.join(format!("{name}.orjournal")), raw_header(1, name)).unwrap();
}

/// `after` is `before` plus the files `added`, and nothing else changed.
fn assert_added(
    before: &std::collections::BTreeMap<String, Option<support::Seen>>,
    mut after: std::collections::BTreeMap<String, Option<support::Seen>>,
    added: &[&str],
) {
    for name in added {
        assert!(after.remove(*name).is_some(), "{name} was not added");
    }
    assert_same(before, &after);
}

const EMPTY: SessionStatus = SessionStatus::Unrecoverable(UnrecoverableReason::Empty);

#[test]
fn a_dismissed_recording_is_not_listed_after_a_restart() {
    let dir = fresh_dir("dismiss_restart");
    write_empty(&dir, "empty.mp4");
    write_empty(&dir, "other.mp4");
    let found = scan(&dir);
    let empty = session(&found, "empty.mp4");
    assert_eq!((empty.status, empty.dismissal), (EMPTY, Dismissal::None));
    assert_eq!(listed(&dir), ["empty.mp4", "other.mp4"]);

    let before = snapshot(&dir);
    let marker = recovery().dismiss(empty).unwrap();
    assert_eq!(marker, dir.join("empty.mp4.ordismissed"));
    assert_added(&before, snapshot(&dir), &["empty.mp4.ordismissed"]);

    // A restart: a new adapter finds it dismissed, and the report no
    // longer lists it. The other one is still listed.
    let found = scan(&dir);
    let empty = session(&found, "empty.mp4");
    assert_eq!(
        (empty.status, empty.dismissal),
        (EMPTY, Dismissal::Dismissed)
    );
    assert_eq!(empty.problems, Vec::new());
    assert_eq!(session(&found, "other.mp4").dismissal, Dismissal::None);
    assert_eq!(listed(&dir), ["other.mp4"]);
    // The marker is no recording, copy or leftover of its own.
    assert_eq!(found.sessions.len(), 2);
    assert_eq!(found.orphan_leftovers, Vec::<PathBuf>::new());
}

#[test]
fn a_recording_changed_since_its_dismissal_is_listed_again() {
    let dir = fresh_dir("dismiss_changed");
    write_empty(&dir, "journal.mp4");
    write_empty(&dir, "media.mp4");
    let found = scan(&dir);
    let recovery = recovery();
    for name in ["journal.mp4", "media.mp4"] {
        recovery.dismiss(session(&found, name)).unwrap();
    }
    assert_eq!(listed(&dir), Vec::<String>::new());

    // A journal that grew, and a recording that is no longer empty.
    let journal = dir.join("journal.mp4.orjournal");
    let mut bytes = fs::read(&journal).unwrap();
    bytes.extend_from_slice(&raw_header(1, "journal.mp4"));
    fs::write(&journal, bytes).unwrap();
    fs::write(dir.join("media.mp4"), b"no box at all").unwrap();

    let found = scan(&dir);
    for name in ["journal.mp4", "media.mp4"] {
        let changed = session(&found, name);
        assert_eq!(changed.dismissal, Dismissal::Outdated, "{name}");
        assert!(
            changed
                .problems
                .contains(&RecoveryProblem::DismissalOutdated),
            "{name}"
        );
    }
    assert_eq!(listed(&dir), ["journal.mp4", "media.mp4"]);
    // Dismissed again, as they are now: the stale marker is replaced.
    let before = snapshot(&dir);
    recovery.dismiss(session(&found, "media.mp4")).unwrap();
    let after = snapshot(&dir);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    assert_eq!(listed(&dir), ["journal.mp4"]);
}

#[test]
fn a_damaged_or_newer_marker_is_ignored_and_left_as_it_is() {
    let dir = fresh_dir("dismiss_damaged");
    write_empty(&dir, "damaged.mp4");
    write_empty(&dir, "newer.mp4");
    let found = scan(&dir);
    let recovery = recovery();
    for name in ["damaged.mp4", "newer.mp4"] {
        recovery.dismiss(session(&found, name)).unwrap();
    }
    let damaged = dir.join("damaged.mp4.ordismissed");
    let mut bytes = fs::read(&damaged).unwrap();
    bytes[20] ^= 0x01;
    fs::write(&damaged, bytes).unwrap();
    let mut newer = b"ORDISMIS".to_vec();
    newer.extend_from_slice(&7_u32.to_le_bytes());
    newer.extend_from_slice(b"a later layout");
    fs::write(dir.join("newer.mp4.ordismissed"), newer).unwrap();

    // `scan` checks that none of them is touched.
    let found = scan(&dir);
    assert_eq!(
        session(&found, "damaged.mp4").dismissal,
        Dismissal::Unreadable
    );
    assert_eq!(
        session(&found, "newer.mp4").dismissal,
        Dismissal::NewerVersion { version: 7 }
    );
    for name in ["damaged.mp4", "newer.mp4"] {
        assert!(session(&found, name)
            .problems
            .contains(&RecoveryProblem::DismissalIgnored));
    }
    assert_eq!(listed(&dir), ["damaged.mp4", "newer.mp4"]);
}

#[test]
fn a_marker_names_its_own_recording() {
    let dir = fresh_dir("dismiss_names");
    write_empty(&dir, "a.mp4");
    write_empty(&dir, "b.mp4");
    let found = scan(&dir);
    recovery().dismiss(session(&found, "a.mp4")).unwrap();
    // Copied next to `b.mp4`, whose files are the same bytes: it names
    // `a.mp4`, so it is ignored.
    fs::copy(dir.join("a.mp4.ordismissed"), dir.join("b.mp4.ordismissed")).unwrap();
    let found = scan(&dir);
    assert_eq!(session(&found, "a.mp4").dismissal, Dismissal::Dismissed);
    assert_eq!(session(&found, "b.mp4").dismissal, Dismissal::Unreadable);
    assert_eq!(listed(&dir), ["b.mp4"]);
}

#[test]
fn a_recording_whose_file_is_missing_can_be_dismissed_until_it_comes_back() {
    let dir = fresh_dir("dismiss_missing");
    fs::write(dir.join("gone.mp4.orjournal"), raw_header(1, "gone.mp4")).unwrap();
    let found = scan(&dir);
    let gone = session(&found, "gone.mp4");
    assert_eq!(
        gone.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing)
    );
    recovery().dismiss(gone).unwrap();
    assert_eq!(listed(&dir), Vec::<String>::new());
    fs::write(dir.join("gone.mp4"), b"").unwrap();
    assert_eq!(
        session(&scan(&dir), "gone.mp4").dismissal,
        Dismissal::Outdated
    );
    assert_eq!(listed(&dir), ["gone.mp4"]);
}

#[test]
fn only_an_unrecoverable_recording_unchanged_since_its_scan_is_dismissed() {
    let dir = fresh_dir("dismiss_refused");
    let recording = record("cut.mp4", 45, 15, End::Cancelled);
    let cut = recording.media.len() - 10;
    fs::write(dir.join("cut.mp4"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("cut.mp4.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();
    write_empty(&dir, "empty.mp4");
    let found = scan(&dir);
    let recovery = recovery();
    let before = snapshot(&dir);
    assert_eq!(
        recovery.dismiss(session(&found, "cut.mp4")),
        Err(RecoveryError::NotDismissable {
            name: "cut.mp4".into(),
            status: SessionStatus::Recoverable
        })
    );
    // Changed after the scan: refused, and nothing written.
    fs::write(dir.join("empty.mp4"), b"x").unwrap();
    let changed = snapshot(&dir);
    assert_eq!(
        recovery.dismiss(session(&found, "empty.mp4")),
        Err(RecoveryError::ChangedSinceScan {
            name: "empty.mp4".into()
        })
    );
    assert_same(&changed, &snapshot(&dir));
    assert_eq!(before.len(), changed.len());
}

#[test]
fn a_marker_left_half_written_is_never_listed_and_is_replaced() {
    let dir = fresh_dir("dismiss_temporary");
    write_empty(&dir, "empty.mp4");
    fs::write(dir.join("empty.mp4.ordismissed.tmp"), b"cut short").unwrap();
    let found = scan(&dir);
    assert_eq!(found.sessions.len(), 1);
    assert_eq!(found.orphan_leftovers, Vec::<PathBuf>::new());
    let before = snapshot(&dir);
    recovery().dismiss(session(&found, "empty.mp4")).unwrap();
    let mut after = snapshot(&dir);
    assert!(after.remove("empty.mp4.ordismissed").is_some());
    let mut expected = before;
    assert!(expected.remove("empty.mp4.ordismissed.tmp").is_some());
    assert_same(&expected, &after);
    assert_eq!(listed(&dir), Vec::<String>::new());
}

/// Nothing is being recorded.
struct Idle;

impl ActiveOutputs for Idle {
    fn in_progress(&self) -> OutputsInProgress {
        OutputsInProgress::default()
    }
}

/// The recovery report's use case over a new adapter, as at a start.
fn started(dir: &Path) -> StartupRecoveryService {
    let service =
        StartupRecoveryService::new(Arc::new(recovery()), Ok(dir.to_path_buf()), Arc::new(Idle));
    service.scan().unwrap();
    service
}

fn items(service: &StartupRecoveryService) -> Vec<RecoveryItem> {
    match service.status() {
        RecoveryStatus::Scanned(list) => list.recordings,
        other => panic!("not scanned: {other:?}"),
    }
}

fn item(service: &StartupRecoveryService, name: &str) -> RecoveryItem {
    items(service)
        .into_iter()
        .find(|item| item.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

#[test]
fn the_report_dismisses_through_the_real_adapter_and_forgets_it_at_the_next_start() {
    let dir = fresh_dir("dismiss_report");
    write_empty(&dir, "empty.mp4");
    let service = started(&dir);
    let empty = item(&service, "empty.mp4");
    let choices = service.choices();
    assert_eq!(choices.len(), 1);
    assert!(choices[0].dismiss);
    let before = snapshot(&dir);
    service
        .dismiss(&ConfirmedDismissal {
            key: empty.key,
            name: empty.name.clone(),
        })
        .unwrap();
    assert_eq!(item(&service, "empty.mp4").step, RecoveryStep::Dismissed);
    assert_added(&before, snapshot(&dir), &["empty.mp4.ordismissed"]);
    // The next start lists nothing.
    assert_eq!(items(&started(&dir)), Vec::new());
}

#[test]
fn the_confirmed_part_alone_is_copied_end_to_end_and_lets_the_original_go() {
    let dir = fresh_dir("confirmed_end_to_end");
    // The journal's last durable record is fragment 3; the file holds 9
    // complete fragments and a cut one, as after a power cut.
    let recording = record("clip.mp4", 45, 15, End::Finalized);
    let cut = usize::try_from(recording.checkpoints[9].bytes_written).unwrap() + 30;
    fs::write(dir.join("clip.mp4"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mp4.orjournal"),
        &recording.journal[..recording.record_ends[4]],
    )
    .unwrap();
    let scanned = scan(&dir);
    let confirmed = session(&scanned, "clip.mp4").confirmed.clone().unwrap();
    assert_eq!(confirmed.fragments, 3);

    let service = started(&dir);
    let clip = item(&service, "clip.mp4");
    assert_eq!(clip.status, SessionStatus::Recoverable);
    let choices = service.choices();
    assert_eq!(
        choices[0].confirmed_part,
        Some(ConfirmedPart {
            duration: confirmed.held(),
            fragments: 3,
            unconfirmed_fragments: 6,
        })
    );
    let before = snapshot(&dir);
    service.repair_confirmed(clip.key).unwrap();
    assert_added(&before, snapshot(&dir), &["clip.recovered.mp4"]);
    let RecoveryStep::Repaired(copy) = item(&service, "clip.mp4").step else {
        panic!("not repaired: {:?}", item(&service, "clip.mp4").step);
    };
    assert_eq!(copy.name, "clip.recovered.mp4");
    assert_eq!(copy.kept, confirmed.held());
    let missing = copy
        .missing
        .expect("a copy of the confirmed part is partial");
    assert_eq!(missing.bytes, cut as u64 - confirmed.bytes);
    assert!(missing.at_least.is_some_and(|lost| !lost.is_zero()));
    // The copy is the recording's first bytes, up to the confirmed part.
    assert!(
        fs::read(dir.join("clip.recovered.mp4")).unwrap()
            == recording.media[..usize::try_from(confirmed.bytes).unwrap()]
    );
    // A removal must be confirmed as partial.
    let whole_answer = ConfirmedRemoval {
        key: clip.key,
        copy: copy.name.clone(),
        partial: false,
    };
    assert_eq!(
        service.remove_original(&whole_answer),
        Err(RecoveryActionError::ConfirmationOutdated)
    );
    service
        .remove_original(&ConfirmedRemoval {
            partial: true,
            ..whole_answer
        })
        .unwrap();
    assert_eq!(
        item(&service, "clip.mp4").step,
        RecoveryStep::Removed {
            copy: "clip.recovered.mp4".into()
        }
    );
    let left: Vec<String> = snapshot(&dir).into_keys().collect();
    assert_eq!(left, ["clip.recovered.mp4"]);
}
