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
use std::time::Duration;

use openrecord_application::cancellation::{cancellation_pair, CancellationToken, Canceller};
use openrecord_application::ports::recovery::{
    RecoveryError, RecoveryPort, RecoveryProblem, RecoveryScan, RepairExtent, SessionScan,
    SessionStatus,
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
    let mut flipped = recording.media.clone();
    let (start, _) = recording.moof(6);
    flipped[start + 95] ^= 0x01;
    fs::write(dir.join("flipped.mp4"), &flipped).unwrap();

    let recovery = recovery();
    let found = scan_with(&recovery, &dir);
    let (_canceller, cancel) = token();
    let expected = [
        ("blank.mp4", len, &blank),
        ("flipped.mp4", boundary(5), &flipped),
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
    fs::write(dir.join("newer.mp4.orjournal"), raw_header(2, "newer.mp4")).unwrap();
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
        ("newer.mp4", SessionStatus::NewerVersion { version: 2 }),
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
