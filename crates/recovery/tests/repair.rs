//! Repair, validation and discard on real fragmented MP4 recordings written
//! to disk (ADR-0025).
//!
//! Every call is surrounded by snapshots of the whole directory: the
//! entries, and the length, modification time, CRC-32 and full content of
//! every file. A repair may only add its copy; the recording and its
//! journal must come out exactly as they went in.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use openrecord_application::cancellation::{cancellation_pair, CancellationToken, Canceller};
use openrecord_application::ports::recovery::{
    Discarded, RecoveryError, RecoveryPort, RecoveryProblem, RecoveryScan, RepairExtent,
    SessionScan, SessionStatus, StopReason, Validation, ValidationMismatch,
};
use openrecord_recovery::{FileRecovery, RecoveryConfig, SpaceProbe};
use support::{assert_same, fresh_dir, raw_header, record, record_with, snapshot, End, Seen};

const MIB: u64 = 1024 * 1024;

/// 45 frames, a keyframe every 15, 15 fragments of 3 frames (100 ms).
fn clip(name: &str, end: End) -> support::Recording {
    record(name, 45, 15, end)
}

/// Recovery with the recent flag disabled: these files were all written a
/// moment ago.
fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

fn token() -> (Canceller, CancellationToken) {
    cancellation_pair()
}

fn scan_with(recovery: &FileRecovery, dir: &Path) -> RecoveryScan {
    let before = snapshot(dir);
    let scan = recovery.scan(dir, &[]).unwrap();
    assert_same(&before, &snapshot(dir));
    scan
}

fn session<'a>(scan: &'a RecoveryScan, name: &str) -> &'a SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

/// `after` is `before` plus the files `added`, and nothing else changed.
fn assert_added(
    before: &BTreeMap<String, Option<Seen>>,
    mut after: BTreeMap<String, Option<Seen>>,
    added: &[&str],
) {
    for name in added {
        assert!(after.remove(*name).is_some(), "{name} was not added");
    }
    assert_same(before, &after);
}

/// Write `media` cut at `cut`, with the journal a crash there leaves.
fn write_cut(dir: &Path, name: &str, recording: &support::Recording, cut: usize) {
    fs::write(dir.join(name), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join(format!("{name}.orjournal")),
        recording.journal_at(cut as u64),
    )
    .unwrap();
}

/// Free space as a test says.
#[derive(Debug)]
struct FakeSpace {
    available: Option<u64>,
    /// Cancelled when the space is asked, to cancel a repair mid-way.
    cancel: Mutex<Option<Canceller>>,
}

impl FakeSpace {
    fn new(available: Option<u64>) -> Arc<Self> {
        Arc::new(Self {
            available,
            cancel: Mutex::new(None),
        })
    }
}

impl SpaceProbe for FakeSpace {
    fn available(&self, _directory: &Path) -> io::Result<u64> {
        if let Some(canceller) = self.cancel.lock().unwrap().take() {
            canceller.cancel();
        }
        self.available
            .ok_or_else(|| io::Error::from(io::ErrorKind::PermissionDenied))
    }
}

#[test]
fn a_cut_recording_is_copied_and_the_original_is_untouched() {
    let dir = fresh_dir("repair_cut");
    let recording = clip("clip.mp4", End::Finalized);
    // Inside the moof of fragment 9: everything before it is kept.
    let (start, _) = recording.moof(9);
    write_cut(&dir, "clip.mp4", &recording, start + 40);
    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let clip = session(&found, "clip.mp4");
    assert_eq!(clip.status, SessionStatus::Recoverable);
    let recovered = clip.recoverable.clone().unwrap();
    assert_eq!(recovered.fragments, 8);

    let before = snapshot(&dir);
    let (_canceller, cancel) = token();
    let output = recovery
        .repair(clip, RepairExtent::AllComplete, &cancel)
        .unwrap();
    assert_added(&before, snapshot(&dir), &["clip.recovered.mp4"]);
    assert_eq!(output.media, dir.join("clip.mp4"));
    assert_eq!(output.output, dir.join("clip.recovered.mp4"));
    assert_eq!(output.content, recovered);
    assert_eq!(output.extent, RepairExtent::AllComplete);
    assert_eq!(output.removed_leftovers, Vec::<PathBuf>::new());
    let copy = fs::read(&output.output).unwrap();
    assert!(copy == recording.media[..usize::try_from(recovered.bytes).unwrap()]);

    // The copy is a recording of its own, whole and without a journal.
    let found = scan_with(&recovery, &dir);
    let again = session(&found, "clip.mp4");
    assert_eq!(again.outputs, vec![dir.join("clip.recovered.mp4")]);
    assert_eq!(again.status, SessionStatus::Recoverable);

    // A second repair takes the next name.
    let before = snapshot(&dir);
    let second = recovery
        .repair(again, RepairExtent::AllComplete, &cancel)
        .unwrap();
    assert_eq!(second.output, dir.join("clip.recovered-2.mp4"));
    assert_added(&before, snapshot(&dir), &["clip.recovered-2.mp4"]);
    assert!(fs::read(&second.output).unwrap() == copy);
}

#[test]
fn every_kind_of_damage_is_repaired_to_its_last_complete_fragment() {
    let dir = fresh_dir("repair_damage");
    let recording = clip("x.mp4", End::Finalized);
    let len = recording.media.len();
    let boundary = |n: usize| usize::try_from(recording.checkpoints[n].bytes_written).unwrap();
    // Cut inside an mdat payload, inside an mdat header, and inside the
    // header of a moof; blank space after the end; a flipped sample size.
    let (start, size) = recording.moof(5);
    write_cut(&dir, "payload.mp4", &recording, start + size + 8 + 10);
    let (start, size) = recording.moof(12);
    write_cut(&dir, "mdat-header.mp4", &recording, start + size + 4);
    write_cut(&dir, "moof-header.mp4", &recording, boundary(2) + 5);
    let mut blank = recording.media.clone();
    blank.extend([0_u8; 2048]);
    fs::write(dir.join("blank.mp4"), &blank).unwrap();
    fs::write(dir.join("blank.mp4.orjournal"), &recording.journal).unwrap();
    // The last fragment: nothing whole follows it to be salvaged.
    let mut flipped = recording.media.clone();
    let (start, _) = recording.moof(15);
    flipped[start + 95] ^= 0x01;
    fs::write(dir.join("flipped.mp4"), &flipped).unwrap();

    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let (_canceller, cancel) = token();
    let expected = [
        ("blank.mp4", len, &blank),
        ("flipped.mp4", boundary(14), &flipped),
        ("mdat-header.mp4", boundary(11), &recording.media),
        ("moof-header.mp4", boundary(2), &recording.media),
        ("payload.mp4", boundary(4), &recording.media),
    ];
    for (name, kept, original) in expected {
        let session = session(&found, name);
        assert_eq!(session.status, SessionStatus::Recoverable, "{name}");
        let before = snapshot(&dir);
        let output = recovery
            .repair(session, RepairExtent::AllComplete, &cancel)
            .unwrap();
        let copy_name = format!("{}.recovered.mp4", name.trim_end_matches(".mp4"));
        assert_added(&before, snapshot(&dir), &[&copy_name]);
        assert_eq!(output.content.bytes, kept as u64, "{name}");
        assert!(
            fs::read(&output.output).unwrap() == original[..kept],
            "{name}"
        );
    }
}

#[test]
fn a_whole_recording_that_was_not_stopped_cleanly_is_copied_whole() {
    let dir = fresh_dir("repair_whole");
    let recording = clip("cancelled.mp4", End::Cancelled);
    recording.write(&dir, "cancelled.mp4");
    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let whole = session(&found, "cancelled.mp4");
    assert_eq!(whole.status, SessionStatus::Whole);
    let before = snapshot(&dir);
    let (_canceller, cancel) = token();
    let output = recovery
        .repair(whole, RepairExtent::ConfirmedOnly, &cancel)
        .unwrap();
    assert_added(&before, snapshot(&dir), &["cancelled.recovered.mp4"]);
    assert!(fs::read(&output.output).unwrap() == recording.media);
}

#[test]
fn only_the_confirmed_part_is_copied_when_asked() {
    let dir = fresh_dir("repair_confirmed");
    // The journal's last durable record is fragment 3; the file holds 9.
    let recording = clip("clip.mp4", End::Finalized);
    let cut = usize::try_from(recording.checkpoints[9].bytes_written).unwrap() + 30;
    fs::write(dir.join("clip.mp4"), &recording.media[..cut]).unwrap();
    // The header, the init segment's checkpoint, then fragments 1 to 3.
    let journal_end = recording.record_ends[4];
    fs::write(
        dir.join("clip.mp4.orjournal"),
        &recording.journal[..journal_end],
    )
    .unwrap();
    // Never synced: the journal confirms nothing.
    let unsynced = record_with("unsynced.mp4", 45, 15, End::Cancelled, false);
    let cut_unsynced = usize::try_from(unsynced.checkpoints[7].bytes_written).unwrap() + 30;
    write_cut(&dir, "unsynced.mp4", &unsynced, cut_unsynced);

    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let clip = session(&found, "clip.mp4");
    let confirmed = clip.confirmed.clone().unwrap();
    assert_eq!(confirmed.fragments, 3);
    assert_eq!(clip.recoverable.as_ref().unwrap().fragments, 9);
    let (_canceller, cancel) = token();
    let before = snapshot(&dir);
    let output = recovery
        .repair(clip, RepairExtent::ConfirmedOnly, &cancel)
        .unwrap();
    assert_added(&before, snapshot(&dir), &["clip.recovered.mp4"]);
    assert_eq!(output.content, confirmed);
    assert_eq!(output.extent, RepairExtent::ConfirmedOnly);
    assert!(
        fs::read(&output.output).unwrap()
            == recording.media[..usize::try_from(confirmed.bytes).unwrap()]
    );

    let unsynced = session(&found, "unsynced.mp4");
    assert_eq!(unsynced.status, SessionStatus::Recoverable);
    assert_eq!(unsynced.confirmed, None);
    let before = snapshot(&dir);
    assert_eq!(
        recovery.repair(unsynced, RepairExtent::ConfirmedOnly, &cancel),
        Err(RecoveryError::NothingConfirmed {
            name: "unsynced.mp4".into()
        })
    );
    assert_same(&before, &snapshot(&dir));
}

#[test]
fn recordings_with_nothing_to_repair_are_refused_untouched() {
    let dir = fresh_dir("repair_refused");
    clip("done.mp4", End::Finalized).write(&dir, "done.mp4");
    let recording = clip("newer.mp4", End::Finalized);
    fs::write(dir.join("newer.mp4"), &recording.media[..300]).unwrap();
    fs::write(dir.join("newer.mp4.orjournal"), raw_header(3, "newer.mp4")).unwrap();
    fs::write(dir.join("empty.mp4"), b"").unwrap();
    fs::write(dir.join("empty.mp4.orjournal"), raw_header(1, "empty.mp4")).unwrap();
    fs::write(dir.join("foreign.mp4"), b"not a recording").unwrap();
    let live = clip("live.mp4", End::Cancelled);
    write_cut(&dir, "live.mp4", &live, live.media.len() - 10);

    let recovery = recovery();
    let before = snapshot(&dir);
    let found = recovery.scan(&dir, &[dir.join("live.mp4")]).unwrap();
    let (_canceller, cancel) = token();
    for (name, status) in [
        ("done.mp4", SessionStatus::Clean),
        ("newer.mp4", SessionStatus::NewerVersion { version: 3 }),
        (
            "empty.mp4",
            SessionStatus::Unrecoverable(
                openrecord_application::ports::recovery::UnrecoverableReason::Empty,
            ),
        ),
        ("foreign.mp4", SessionStatus::NotARecording),
        ("live.mp4", SessionStatus::InProgress),
    ] {
        let session = session(&found, name);
        assert_eq!(session.status, status, "{name}");
        for extent in [RepairExtent::AllComplete, RepairExtent::ConfirmedOnly] {
            assert_eq!(
                recovery.repair(session, extent, &cancel),
                Err(RecoveryError::NotRepairable {
                    name: name.into(),
                    status
                }),
                "{name}"
            );
        }
    }
    assert_same(&before, &snapshot(&dir));
}

#[test]
fn a_recording_changed_since_its_scan_is_not_copied() {
    let dir = fresh_dir("repair_changed");
    let recording = clip("clip.mp4", End::Finalized);
    let cut = usize::try_from(recording.checkpoints[10].bytes_written).unwrap() + 50;
    write_cut(&dir, "clip.mp4", &recording, cut);
    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    // Cut again, shorter, after the scan.
    fs::write(dir.join("clip.mp4"), &recording.media[..cut - 400]).unwrap();
    let before = snapshot(&dir);
    let (_canceller, cancel) = token();
    assert_eq!(
        recovery.repair(
            session(&found, "clip.mp4"),
            RepairExtent::AllComplete,
            &cancel
        ),
        Err(RecoveryError::ChangedSinceScan {
            name: "clip.mp4".into()
        })
    );
    assert_same(&before, &snapshot(&dir));
}

#[test]
fn without_enough_free_space_nothing_is_created() {
    let dir = fresh_dir("repair_space");
    let recording = clip("clip.mp4", End::Finalized);
    write_cut(&dir, "clip.mp4", &recording, recording.media.len() - 3);
    let found = scan_with(&recovery(), &dir);
    let clip = session(&found, "clip.mp4");
    let bytes = clip.recoverable.as_ref().unwrap().bytes;
    let (_canceller, cancel) = token();

    let before = snapshot(&dir);
    let short = recovery().with_space_probe(FakeSpace::new(Some(bytes + 256 * MIB - 1)));
    assert_eq!(
        short.repair(clip, RepairExtent::AllComplete, &cancel),
        Err(RecoveryError::InsufficientSpace {
            needed: bytes + 256 * MIB,
            available: bytes + 256 * MIB - 1
        })
    );
    let unknown = recovery().with_space_probe(FakeSpace::new(None));
    assert!(matches!(
        unknown.repair(clip, RepairExtent::AllComplete, &cancel),
        Err(RecoveryError::FreeSpaceUnknown {
            kind: io::ErrorKind::PermissionDenied,
            ..
        })
    ));
    assert_same(&before, &snapshot(&dir));

    // Exactly enough is enough.
    let exact = recovery().with_space_probe(FakeSpace::new(Some(bytes + 256 * MIB)));
    exact
        .repair(clip, RepairExtent::AllComplete, &cancel)
        .unwrap();
    assert_added(&before, snapshot(&dir), &["clip.recovered.mp4"]);
}

#[test]
fn a_cancelled_repair_leaves_nothing_behind() {
    let dir = fresh_dir("repair_cancelled");
    let recording = clip("clip.mp4", End::Finalized);
    write_cut(&dir, "clip.mp4", &recording, recording.media.len() - 3);
    let found = scan_with(&recovery(), &dir);
    let clip = session(&found, "clip.mp4");
    let before = snapshot(&dir);

    // Cancelled before it starts.
    let (canceller, cancel) = token();
    canceller.cancel();
    assert_eq!(
        recovery().repair(clip, RepairExtent::AllComplete, &cancel),
        Err(RecoveryError::Cancelled)
    );
    assert_same(&before, &snapshot(&dir));

    // Cancelled once the copy's names are about to be reserved: the empty
    // copy and the unfinished file are both removed.
    let (canceller, cancel) = token();
    let space = FakeSpace::new(Some(u64::MAX));
    *space.cancel.lock().unwrap() = Some(canceller);
    assert_eq!(
        recovery()
            .with_space_probe(space)
            .repair(clip, RepairExtent::AllComplete, &cancel),
        Err(RecoveryError::Cancelled)
    );
    assert_same(&before, &snapshot(&dir));
}

#[test]
fn an_interrupted_repair_is_cleaned_up_by_the_next_one() {
    let dir = fresh_dir("repair_leftovers");
    let recording = clip("clip.mp4", End::Finalized);
    write_cut(&dir, "clip.mp4", &recording, recording.media.len() - 3);
    // A crash during a repair: the reserved name and the unfinished copy.
    fs::write(dir.join("clip.recovered.mp4"), b"").unwrap();
    fs::write(
        dir.join("clip.recovered.mp4.orpartial"),
        &recording.media[..500],
    )
    .unwrap();
    // Leftovers of another recording are not touched.
    fs::write(dir.join("other.recovered.mp4.orpartial"), b"x").unwrap();
    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let clip = session(&found, "clip.mp4");
    assert!(clip
        .problems
        .contains(&RecoveryProblem::InterruptedRepair { files: 2 }));
    assert_eq!(
        found.orphan_leftovers,
        vec![dir.join("other.recovered.mp4.orpartial")]
    );

    let before = snapshot(&dir);
    let (_canceller, cancel) = token();
    let output = recovery
        .repair(clip, RepairExtent::AllComplete, &cancel)
        .unwrap();
    assert_eq!(
        output.removed_leftovers,
        vec![
            dir.join("clip.recovered.mp4"),
            dir.join("clip.recovered.mp4.orpartial")
        ]
    );
    assert_eq!(output.output, dir.join("clip.recovered.mp4"));
    let mut after = snapshot(&dir);
    let copy = after
        .remove("clip.recovered.mp4")
        .flatten()
        .expect("the copy");
    assert_eq!(copy.len, output.content.bytes);
    let mut before = before;
    before.remove("clip.recovered.mp4");
    before.remove("clip.recovered.mp4.orpartial");
    assert_same(&before, &after);
}

/// A recording cut inside fragment 10, its journal as the crash left it,
/// scanned, repaired and validated by `recovery`.
struct Repaired {
    dir: PathBuf,
    recording: support::Recording,
    session: SessionScan,
    validation: Validation,
}

fn repair_cut(test: &str, recovery: &FileRecovery) -> Repaired {
    let dir = fresh_dir(test);
    let recording = clip("clip.mp4", End::Finalized);
    let (start, _) = recording.moof(10);
    write_cut(&dir, "clip.mp4", &recording, start + 60);
    let found = scan_with(recovery, &dir);
    let session = session(&found, "clip.mp4").clone();
    let (_canceller, cancel) = token();
    let output = recovery
        .repair(&session, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let before = snapshot(&dir);
    let validation = recovery
        .validate(&session, &output.output, &cancel)
        .unwrap();
    assert_same(&before, &snapshot(&dir));
    assert!(validation.passed, "{validation}");
    Repaired {
        dir,
        recording,
        session,
        validation,
    }
}

/// Set the modification time of `path` without changing its content.
fn touch(path: &Path, seconds_ago: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(seconds_ago))
        .unwrap();
}

#[test]
fn a_repaired_copy_matches_its_recording_byte_for_byte() {
    let recovery = recovery();
    let repaired = repair_cut("validate_copy", &recovery);
    let validation = &repaired.validation;
    let recovered = repaired.session.recoverable.clone().unwrap();
    assert_eq!(validation.media, repaired.dir.join("clip.mp4"));
    assert_eq!(validation.output, repaired.dir.join("clip.recovered.mp4"));
    assert!(!validation.in_place && validation.complete);
    assert_eq!(validation.expected.as_ref(), Some(&recovered));
    assert_eq!(validation.found.as_ref(), Some(&recovered));
    assert_eq!(validation.mismatches, vec![]);

    // A copy of the confirmed part only is valid too, but not complete.
    let dir = fresh_dir("validate_confirmed");
    let recording = clip("clip.mp4", End::Finalized);
    let cut = usize::try_from(recording.checkpoints[9].bytes_written).unwrap() + 30;
    fs::write(dir.join("clip.mp4"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mp4.orjournal"),
        &recording.journal[..recording.record_ends[4]],
    )
    .unwrap();
    let found = scan_with(&recovery, &dir);
    let clip = session(&found, "clip.mp4");
    let (_canceller, cancel) = token();
    let output = recovery
        .repair(clip, RepairExtent::ConfirmedOnly, &cancel)
        .unwrap();
    let validation = recovery.validate(clip, &output.output, &cancel).unwrap();
    assert!(validation.passed && !validation.complete, "{validation}");
    assert_eq!(validation.found, clip.confirmed);
}

#[test]
fn a_damaged_or_foreign_copy_fails_and_allows_no_discard() {
    let recovery = recovery();
    let repaired = repair_cut("validate_damaged", &recovery);
    let (dir, session) = (&repaired.dir, &repaired.session);
    let copy = dir.join("clip.recovered.mp4");
    let good = fs::read(&copy).unwrap();
    let (_canceller, cancel) = token();

    // One byte of sample data flipped: the structure is intact, the bytes
    // are not.
    let (start, size) = repaired.recording.moof(4);
    let at = start + size + 8 + 5;
    let mut flipped = good.clone();
    flipped[at] ^= 0x40;
    fs::write(&copy, &flipped).unwrap();
    let before = snapshot(dir);
    let validation = recovery.validate(session, &copy, &cancel).unwrap();
    assert_same(&before, &snapshot(dir));
    assert!(!validation.passed);
    assert_eq!(
        validation.mismatches,
        vec![ValidationMismatch::Bytes { offset: at as u64 }]
    );
    // The failed validation replaced the passing one: no discard, not
    // even with the earlier passing validation in hand.
    for attempt in [&validation, &repaired.validation] {
        assert_eq!(
            recovery.discard(session, attempt),
            Err(RecoveryError::NotValidated {
                name: "clip.mp4".into()
            })
        );
    }
    assert_same(&before, &snapshot(dir));

    // Cut inside its last fragment.
    fs::write(&copy, &good[..good.len() - 7]).unwrap();
    let validation = recovery.validate(session, &copy, &cancel).unwrap();
    assert!(!validation.passed);
    assert_eq!(
        validation.mismatches,
        vec![
            ValidationMismatch::NotWhole {
                stop: StopReason::Cut
            },
            ValidationMismatch::NotABoundary {
                len: good.len() as u64 - 7
            }
        ]
    );

    // Not named like a copy of this recording, or not next to it.
    fs::write(&copy, &good).unwrap();
    let elsewhere = fresh_dir("validate_elsewhere").join("clip.recovered.mp4");
    fs::write(&elsewhere, &good).unwrap();
    fs::write(dir.join("other.recovered.mp4"), &good).unwrap();
    for path in [
        elsewhere,
        dir.join("other.recovered.mp4"),
        dir.join("x.mp4"),
    ] {
        assert_eq!(
            recovery.validate(session, &path, &cancel),
            Err(RecoveryError::NotAnOutput {
                name: path.file_name().unwrap().to_str().unwrap().into()
            })
        );
    }
}

#[test]
fn discard_needs_a_passing_validation_made_by_the_same_instance() {
    let recovery = recovery();
    let repaired = repair_cut("discard_instance", &recovery);
    let (dir, session) = (&repaired.dir, &repaired.session);
    let before = snapshot(dir);
    // Another instance, as after a restart, has validated nothing.
    assert_eq!(
        self::recovery().discard(session, &repaired.validation),
        Err(RecoveryError::NotValidated {
            name: "clip.mp4".into()
        })
    );
    // A validation built by hand, or naming another file, is refused.
    let forged = Validation {
        output: dir.join("clip.recovered-2.mp4"),
        ..repaired.validation.clone()
    };
    let failed = Validation {
        passed: false,
        ..repaired.validation.clone()
    };
    let in_place = Validation {
        output: session.media.clone(),
        in_place: true,
        ..repaired.validation.clone()
    };
    for attempt in [&forged, &failed, &in_place] {
        assert_eq!(
            recovery.discard(session, attempt),
            Err(RecoveryError::NotValidated {
                name: "clip.mp4".into()
            })
        );
    }
    assert_same(&before, &snapshot(dir));
}

#[test]
fn discard_is_refused_when_a_file_changed_or_changed_recently() {
    let recovery = recovery();
    for (test, changed) in [
        ("discard_media_changed", "clip.mp4"),
        ("discard_journal_changed", "clip.mp4.orjournal"),
        ("discard_copy_changed", "clip.recovered.mp4"),
    ] {
        let repaired = repair_cut(test, &recovery);
        let dir = &repaired.dir;
        // Same content, another modification time.
        touch(&dir.join(changed), 3_600);
        let before = snapshot(dir);
        assert_eq!(
            recovery.discard(&repaired.session, &repaired.validation),
            Err(RecoveryError::ChangedSinceValidation {
                name: changed.into()
            }),
            "{changed}"
        );
        assert_same(&before, &snapshot(dir));
    }

    let repaired = repair_cut("discard_grown", &recovery);
    let media = repaired.dir.join("clip.mp4");
    let mut grown = fs::read(&media).unwrap();
    grown.push(0);
    fs::write(&media, &grown).unwrap();
    assert_eq!(
        recovery.discard(&repaired.session, &repaired.validation),
        Err(RecoveryError::ChangedSinceValidation {
            name: "clip.mp4".into()
        })
    );

    // With a one-hour window, files written a moment ago are recent.
    let wary = FileRecovery::new(RecoveryConfig {
        recent_window: Duration::from_secs(3_600),
        ..RecoveryConfig::default()
    });
    let repaired = repair_cut("discard_recent", &wary);
    let before = snapshot(&repaired.dir);
    assert_eq!(
        wary.discard(&repaired.session, &repaired.validation),
        Err(RecoveryError::RecentlyModified {
            name: "clip.mp4".into()
        })
    );
    assert_same(&before, &snapshot(&repaired.dir));
}

#[test]
fn a_recording_or_journal_changed_since_the_scan_is_not_validated() {
    let recovery = recovery();
    let recording = clip("clip.mp4", End::Finalized);
    let at = |checkpoint: usize| {
        usize::try_from(recording.checkpoints[checkpoint].bytes_written).unwrap() + 20
    };
    let (_canceller, cancel) = token();

    // Scanned and repaired cut in fragment 7; then written further, as a
    // recording another process was still writing would be. Without the
    // check, the copy of 6 fragments validated (as "partial") and a
    // discard removed the recording of 12.
    let dir = fresh_dir("validate_grown_since_scan");
    write_cut(&dir, "clip.mp4", &recording, at(6));
    let found = scan_with(&recovery, &dir);
    let stale = session(&found, "clip.mp4").clone();
    let output = recovery
        .repair(&stale, RepairExtent::AllComplete, &cancel)
        .unwrap();
    write_cut(&dir, "clip.mp4", &recording, at(12));
    let before = snapshot(&dir);
    for checked in [&output.output, &stale.media] {
        assert_eq!(
            recovery.validate(&stale, checked, &cancel),
            Err(RecoveryError::ChangedSinceScan {
                name: "clip.mp4".into()
            })
        );
    }
    assert_same(&before, &snapshot(&dir));
    // A fresh scan sees the longer recording: the old copy now checks as
    // part of it only.
    let found = scan_with(&recovery, &dir);
    let fresh = session(&found, "clip.mp4");
    let validation = recovery.validate(fresh, &output.output, &cancel).unwrap();
    assert!(validation.passed && !validation.complete, "{validation}");

    // The journal replaced after the scan by one of a newer version, or a
    // journal that appeared after the scan of a recording without one.
    for (test, journal_at_scan) in [
        ("validate_newer_journal", true),
        ("validate_new_journal", false),
    ] {
        let dir = fresh_dir(test);
        if journal_at_scan {
            write_cut(&dir, "clip.mp4", &recording, at(6));
        } else {
            fs::write(dir.join("clip.mp4"), &recording.media[..at(6)]).unwrap();
        }
        let found = scan_with(&recovery, &dir);
        let session = session(&found, "clip.mp4").clone();
        assert_eq!(session.status, SessionStatus::Recoverable, "{test}");
        let output = recovery
            .repair(&session, RepairExtent::AllComplete, &cancel)
            .unwrap();
        fs::write(dir.join("clip.mp4.orjournal"), raw_header(3, "clip.mp4")).unwrap();
        let before = snapshot(&dir);
        assert_eq!(
            recovery.validate(&session, &output.output, &cancel),
            Err(RecoveryError::ChangedSinceScan {
                name: "clip.mp4.orjournal".into()
            }),
            "{test}"
        );
        assert_same(&before, &snapshot(&dir));
        let found = scan_with(&recovery, &dir);
        assert_eq!(
            session_status(&found, "clip.mp4"),
            SessionStatus::NewerVersion { version: 3 },
            "{test}"
        );
    }
}

#[test]
fn a_refused_validation_withdraws_an_earlier_passing_one() {
    let recovery = recovery();
    let repaired = repair_cut("validate_withdrawn", &recovery);
    let media = repaired.dir.join("clip.mp4");
    // Same content, another modification time: the scan no longer holds.
    touch(&media, 3_600);
    let (_canceller, cancel) = token();
    assert_eq!(
        recovery.validate(&repaired.session, &repaired.validation.output, &cancel),
        Err(RecoveryError::ChangedSinceScan {
            name: "clip.mp4".into()
        })
    );
    let before = snapshot(&repaired.dir);
    assert_eq!(
        recovery.discard(&repaired.session, &repaired.validation),
        Err(RecoveryError::NotValidated {
            name: "clip.mp4".into()
        })
    );
    assert_same(&before, &snapshot(&repaired.dir));
}

fn session_status(scan: &RecoveryScan, name: &str) -> SessionStatus {
    session(scan, name).status
}

#[test]
fn a_discard_removes_the_journal_then_the_recording_and_keeps_the_copy() {
    let recovery = recovery();
    let repaired = repair_cut("discard_done", &recovery);
    let dir = &repaired.dir;
    let mut before = snapshot(dir);
    let discarded = recovery
        .discard(&repaired.session, &repaired.validation)
        .unwrap();
    assert_eq!(
        discarded,
        Discarded {
            removed: vec![dir.join("clip.mp4.orjournal"), dir.join("clip.mp4")],
            kept: vec![dir.join("clip.recovered.mp4")],
        }
    );
    assert!(before.remove("clip.mp4").is_some());
    assert!(before.remove("clip.mp4.orjournal").is_some());
    assert_same(&before, &snapshot(dir));

    // The same validation cannot remove anything twice.
    assert_eq!(
        recovery.discard(&repaired.session, &repaired.validation),
        Err(RecoveryError::NotValidated {
            name: "clip.mp4".into()
        })
    );
    // The copy is now a recording of its own, whole and without a journal.
    let found = scan_with(&recovery, dir);
    let copy = session(&found, "clip.recovered.mp4");
    assert_eq!(copy.status, SessionStatus::Clean);
    assert_eq!(copy.recoverable, repaired.session.recoverable);
}

#[test]
fn a_whole_recording_can_be_kept_as_it_is() {
    let dir = fresh_dir("keep_as_is");
    let recording = clip("cancelled.mp4", End::Cancelled);
    recording.write(&dir, "cancelled.mp4");
    let cut = clip("cut.mp4", End::Finalized);
    write_cut(&dir, "cut.mp4", &cut, cut.media.len() - 5);
    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let whole = session(&found, "cancelled.mp4");
    assert_eq!(whole.status, SessionStatus::Whole);
    let (_canceller, cancel) = token();

    let before = snapshot(&dir);
    let validation = recovery.validate(whole, &whole.media, &cancel).unwrap();
    assert_same(&before, &snapshot(&dir));
    assert!(validation.passed && validation.in_place && validation.complete);
    assert_eq!(validation.found, whole.recoverable);

    // A recording with a cut end cannot be kept as it is.
    let cut = session(&found, "cut.mp4");
    let refused = recovery.validate(cut, &cut.media, &cancel).unwrap();
    assert!(!refused.passed);
    assert_eq!(
        refused.mismatches,
        vec![ValidationMismatch::NotWhole {
            stop: StopReason::Cut
        }]
    );
    assert_eq!(
        recovery.discard(cut, &refused),
        Err(RecoveryError::NotValidated {
            name: "cut.mp4".into()
        })
    );

    let discarded = recovery.discard(whole, &validation).unwrap();
    assert_eq!(
        discarded,
        Discarded {
            removed: vec![dir.join("cancelled.mp4.orjournal")],
            kept: vec![dir.join("cancelled.mp4")],
        }
    );
    let mut before = before;
    assert!(before.remove("cancelled.mp4.orjournal").is_some());
    assert_same(&before, &snapshot(&dir));
    let found = scan_with(&recovery, &dir);
    assert_eq!(
        session(&found, "cancelled.mp4").status,
        SessionStatus::Clean
    );
}

#[test]
fn sessions_without_anything_to_keep_cannot_be_validated_or_discarded() {
    let dir = fresh_dir("validate_refused");
    clip("done.mp4", End::Finalized).write(&dir, "done.mp4");
    fs::write(dir.join("empty.mp4"), b"").unwrap();
    fs::write(dir.join("empty.mp4.orjournal"), raw_header(1, "empty.mp4")).unwrap();
    let newer = clip("newer.mp4", End::Finalized);
    fs::write(dir.join("newer.mp4"), &newer.media).unwrap();
    fs::write(dir.join("newer.mp4.orjournal"), raw_header(3, "newer.mp4")).unwrap();
    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let before = snapshot(&dir);
    let (_canceller, cancel) = token();
    for name in ["done.mp4", "empty.mp4", "newer.mp4"] {
        let session = session(&found, name);
        assert!(!session.status.is_repairable(), "{name}");
        assert_eq!(
            recovery.validate(session, &session.media, &cancel),
            Err(RecoveryError::NotRepairable {
                name: name.into(),
                status: session.status
            })
        );
        let pretend = Validation {
            media: session.media.clone(),
            output: session.media.clone(),
            in_place: true,
            passed: true,
            expected: None,
            found: None,
            complete: true,
            mismatches: Vec::new(),
        };
        assert_eq!(
            recovery.discard(session, &pretend),
            Err(RecoveryError::NotValidated { name: name.into() })
        );
    }
    assert_same(&before, &snapshot(&dir));
}

#[test]
fn a_copy_made_before_a_restart_is_checked_and_lets_the_original_go() {
    // The repair was made by an instance that is gone, as after a restart.
    let dir = repair_cut("restart_copy", &recovery()).dir;
    let later = recovery();
    let found = scan_with(&later, &dir);
    let session = session(&found, "clip.mp4").clone();
    assert_eq!(session.outputs, vec![dir.join("clip.recovered.mp4")]);
    let (_canceller, cancel) = token();
    let before = snapshot(&dir);
    let validation = later
        .validate(&session, &session.outputs[0], &cancel)
        .unwrap();
    assert_same(&before, &snapshot(&dir));
    // The recording has not changed since: the copy holds all of its
    // complete part, so the report needs no second copy.
    assert!(validation.passed && validation.complete, "{validation}");
    let discarded = later.discard(&session, &validation).unwrap();
    assert_eq!(
        discarded,
        Discarded {
            removed: vec![dir.join("clip.mp4.orjournal"), dir.join("clip.mp4")],
            kept: vec![dir.join("clip.recovered.mp4")],
        }
    );
}
