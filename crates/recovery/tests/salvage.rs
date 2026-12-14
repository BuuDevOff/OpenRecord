//! Salvage past damage (ADR-0073) on real fragmented MP4 recordings
//! written to disk: damage at the start, in the middle, at the end and in
//! several places; the repaired copy, its validation, and validations of
//! copies changed afterwards, which must fail and leave nothing to discard.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::recovery::{
    RecoveryError, RecoveryPort, RecoveryProblem, RecoveryScan, RepairExtent, SessionScan,
    SessionStatus, StopReason, ValidationMismatch,
};
use openrecord_recovery::{FileRecovery, RecoveryConfig};
use support::{assert_same, fresh_dir, record, snapshot, End, Recording, Seen};

/// 45 frames, a keyframe every 15, 15 fragments of 3 frames (100 ms):
/// fragments 1, 6 and 11 start on a keyframe.
fn clip(name: &str) -> Recording {
    let recording = record(name, 45, 15, End::Finalized);
    assert_eq!(recording.checkpoints.len(), 16);
    recording
}

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

fn scan(recovery: &FileRecovery, dir: &Path) -> RecoveryScan {
    recovery.scan(dir, &[]).unwrap()
}

fn session<'a>(scan: &'a RecoveryScan, name: &str) -> &'a SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

/// The bytes of fragment `n`, counted from 1.
fn fragment(recording: &Recording, n: usize) -> std::ops::Range<usize> {
    let at = |index: usize| usize::try_from(recording.checkpoints[index].bytes_written).unwrap();
    at(n - 1)..at(n)
}

/// The copy that keeps every fragment but `left_out`: the others in
/// order, their `mfhd` sequence numbers counting 1, 2, 3, …
fn expected_copy(recording: &Recording, left_out: &[usize]) -> Vec<u8> {
    let init = usize::try_from(recording.checkpoints[0].bytes_written).unwrap();
    let mut copy = recording.media[..init].to_vec();
    let mut sequence = 0_u32;
    for n in 1..recording.checkpoints.len() {
        if left_out.contains(&n) {
            continue;
        }
        sequence += 1;
        let start = copy.len();
        copy.extend_from_slice(&recording.media[fragment(recording, n)]);
        // moof header (8), mfhd header (8), version and flags (4).
        copy[start + 20..start + 24].copy_from_slice(&sequence.to_be_bytes());
    }
    copy
}

/// First fragment left out, how many, what was found, and whether the
/// picture resumes on a keyframe.
type LeftOut = (u64, u64, StopReason, Option<bool>);

fn left_out_problems(session: &SessionScan) -> Vec<LeftOut> {
    session
        .problems
        .iter()
        .filter_map(|problem| match problem {
            RecoveryProblem::LeftOut {
                fragment,
                fragments,
                found,
                resumes_on_keyframe,
                ..
            } => Some((*fragment, *fragments, *found, *resumes_on_keyframe)),
            _ => None,
        })
        .collect()
}

/// Damage the size of the first sample of fragment `n`: its data no
/// longer fills its `mdat`.
fn flip_sample_size(recording: &Recording, media: &mut [u8], n: usize) {
    let (start, _) = recording.moof(n);
    media[start + 95] ^= 0x01;
}

#[test]
fn damage_at_the_start_in_the_middle_and_at_the_end() {
    let dir = fresh_dir("salvage_places");
    let recording = clip("x.mp4");
    let len = recording.media.len();
    let fragment_len = |n: usize| fragment(&recording, n).len() as u64;

    // Fragment 1 never written; fragment 6 damaged; fragment 15 damaged;
    // fragments 4 and 9 damaged.
    let mut start = recording.media.clone();
    start[fragment(&recording, 1)][..8].fill(0);
    let mut middle = recording.media.clone();
    flip_sample_size(&recording, &mut middle, 6);
    let mut end = recording.media.clone();
    flip_sample_size(&recording, &mut end, 15);
    let mut twice = recording.media.clone();
    flip_sample_size(&recording, &mut twice, 4);
    flip_sample_size(&recording, &mut twice, 9);
    for (name, media) in [
        ("start.mp4", &start),
        ("middle.mp4", &middle),
        ("end.mp4", &end),
        ("twice.mp4", &twice),
    ] {
        fs::write(dir.join(name), media).unwrap();
        fs::write(dir.join(format!("{name}.orjournal")), &recording.journal).unwrap();
    }
    let recovery = recovery();
    let found = scan(&recovery, &dir);
    let layout = |fragment| StopReason::Damaged {
        fragment,
        defect: openrecord_application::ports::recovery::Defect::DataLayout,
    };
    let cases: [(&str, &[usize], Vec<LeftOut>, StopReason); 4] = [
        (
            "start.mp4",
            &[1],
            vec![(1, 1, StopReason::Unwritten, Some(false))],
            StopReason::EndOfFile,
        ),
        (
            "middle.mp4",
            &[6],
            vec![(6, 1, layout(6), Some(false))],
            StopReason::EndOfFile,
        ),
        ("end.mp4", &[15], vec![], layout(15)),
        (
            "twice.mp4",
            &[4, 9],
            vec![
                (4, 1, layout(4), Some(false)),
                (9, 1, layout(9), Some(false)),
            ],
            StopReason::EndOfFile,
        ),
    ];
    let (_canceller, cancel) = cancellation_pair();
    for (name, left_out, problems, stop) in cases {
        let session = session(&found, name);
        assert_eq!(session.status, SessionStatus::Recoverable, "{name}");
        assert_eq!(left_out_problems(session), problems, "{name}");
        assert_eq!(session.stop, Some(stop), "{name}");
        let recovered = session.recoverable.clone().unwrap();
        let lost: u64 = left_out.iter().map(|&n| fragment_len(n)).sum();
        assert_eq!(recovered.bytes, len as u64 - lost, "{name}");
        assert_eq!(recovered.fragments, 15 - left_out.len() as u64, "{name}");
        // The copy's timeline ends where the recording's does, but for
        // damage at the end; what is left out in the middle is a jump.
        let gaps = u32::try_from(left_out.iter().filter(|&&n| n < 15).count()).unwrap();
        assert_eq!(
            recovered.left_out,
            Duration::from_millis(100) * gaps,
            "{name}"
        );

        let before = snapshot(&dir);
        let output = recovery
            .repair(session, RepairExtent::AllComplete, &cancel)
            .unwrap();
        let copy = fs::read(&output.output).unwrap();
        let expected = if name == "end.mp4" {
            recording.media[..fragment(&recording, 15).start].to_vec()
        } else {
            expected_copy(&recording, left_out)
        };
        assert!(copy == expected, "{name}");
        assert_only_added(&before, &dir, &output.output);

        let validation = recovery.validate(session, &output.output, &cancel).unwrap();
        assert!(
            validation.passed && validation.complete,
            "{name}: {validation}"
        );
        println!(
            "{name}: kept {} of 15 fragments, {} of {len} bytes, {:?} left out",
            recovered.fragments, recovered.bytes, recovered.left_out
        );
    }
    assert_copies_stand_alone(&recovery, &dir);
}

/// The repair only added its copy `output`, and changed nothing else.
fn assert_only_added(before: &BTreeMap<String, Option<Seen>>, dir: &Path, output: &Path) {
    let mut after = snapshot(dir);
    let name = output.file_name().unwrap().to_string_lossy().into_owned();
    assert!(after.remove(&name).is_some(), "{name} was not added");
    assert_same(before, &after);
}

/// A copy is a recording of its own: alone in a folder, it is whole.
fn assert_copies_stand_alone(recovery: &FileRecovery, dir: &Path) {
    let alone = fresh_dir("salvage_copies_alone");
    for name in ["start", "middle", "twice"] {
        fs::copy(
            dir.join(format!("{name}.recovered.mp4")),
            alone.join(format!("{name}.mp4")),
        )
        .unwrap();
    }
    // Its timeline jumps where fragments were left out, and its scan says
    // so; a copy starting late just starts late.
    let copies = scan(recovery, &alone);
    let gap = |fragment| RecoveryProblem::TimelineGap {
        track_id: 1,
        fragment,
        gap: Duration::from_millis(100),
    };
    for (name, problems) in [
        ("start", vec![]),
        ("middle", vec![gap(6)]),
        ("twice", vec![gap(4), gap(8)]),
    ] {
        let copy = session(&copies, &format!("{name}.mp4"));
        assert_eq!(copy.status, SessionStatus::Clean, "{name}");
        assert_eq!(copy.problems, problems, "{name}");
    }
}

#[test]
fn a_copy_changed_after_the_repair_fails_validation_and_cannot_lead_to_a_discard() {
    let dir = fresh_dir("salvage_negative");
    let recording = clip("clip.mp4");
    let mut media = recording.media.clone();
    flip_sample_size(&recording, &mut media, 6);
    fs::write(dir.join("clip.mp4"), &media).unwrap();
    fs::write(dir.join("clip.mp4.orjournal"), &recording.journal).unwrap();
    let recovery = recovery();
    let found = scan(&recovery, &dir);
    let clip = session(&found, "clip.mp4");
    let (_canceller, cancel) = cancellation_pair();
    let output = recovery
        .repair(clip, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let good = fs::read(&output.output).unwrap();
    assert!(good == expected_copy(&recording, &[6]));
    // Fragment 7 of the recording is fragment 6 of the copy.
    let sixth = fragment(&recording, 5).end;
    let seventh_len = fragment(&recording, 7).len();

    // Renumbered wrong: fragment 6 of the copy keeps its old number.
    let mut wrong_number = good.clone();
    wrong_number[sixth + 23] = 7;
    // A fragment after the gap dropped: the copy ends one fragment early.
    let dropped = good[..good.len() - fragment(&recording, 15).len()].to_vec();
    // One sample byte after the gap changed.
    let mut flipped = good.clone();
    let flipped_at = sixth + seventh_len - 1;
    flipped[flipped_at] ^= 0x40;
    // The recording's own order after the gap: fragments 7 and 8 swapped,
    // each with the number the other had.
    let eighth = sixth + seventh_len;
    let eighth_end = eighth + fragment(&recording, 8).len();
    let swapped = [
        &good[..sixth],
        &good[eighth..eighth_end],
        &good[sixth..eighth],
        &good[eighth_end..],
    ]
    .concat();

    let cases: [(&str, Vec<u8>); 4] = [
        ("wrong number", wrong_number),
        ("dropped", dropped),
        ("flipped", flipped),
        ("swapped", swapped),
    ];
    for (what, bytes) in cases {
        assert!(bytes != good, "{what}");
        fs::write(&output.output, &bytes).unwrap();
        let validation = recovery.validate(clip, &output.output, &cancel).unwrap();
        assert!(!validation.passed, "{what}: {validation}");
        println!("{what}: {:?}", validation.mismatches);
        if what == "flipped" {
            assert_eq!(
                validation.mismatches,
                [ValidationMismatch::Bytes {
                    offset: flipped_at as u64
                }]
            );
        }
        assert!(
            matches!(
                recovery.discard(clip, &validation),
                Err(RecoveryError::NotValidated { .. })
            ),
            "{what}"
        );
        assert!(dir.join("clip.mp4").exists());
    }

    // Put back as repaired, it passes, and the recording can go.
    fs::write(&output.output, &good).unwrap();
    let validation = recovery.validate(clip, &output.output, &cancel).unwrap();
    assert!(validation.passed, "{validation}");
    recovery.discard(clip, &validation).unwrap();
    assert!(!dir.join("clip.mp4").exists());
    assert!(fs::read(&output.output).unwrap() == good);
}

#[test]
fn time_left_out_is_not_counted_as_unconfirmed() {
    // The journal confirms fragments 1 to 3; fragment 6 is damaged, and
    // fragments 7 to 15 are kept after it.
    let dir = fresh_dir("salvage_unconfirmed");
    let recording = clip("clip.mp4");
    let mut media = recording.media.clone();
    flip_sample_size(&recording, &mut media, 6);
    fs::write(dir.join("clip.mp4"), &media).unwrap();
    // The header, the init segment's checkpoint, then fragments 1 to 3.
    fs::write(
        dir.join("clip.mp4.orjournal"),
        &recording.journal[..recording.record_ends[4]],
    )
    .unwrap();
    let found = scan(&recovery(), &dir);
    let clip = session(&found, "clip.mp4");
    assert_eq!(clip.confirmed.as_ref().unwrap().fragments, 3);
    let recovered = clip.recoverable.as_ref().unwrap();
    assert_eq!(recovered.held(), Duration::from_millis(1_400));
    // 1.4 s held, 0.3 s of it confirmed.
    assert!(
        clip.problems.contains(&RecoveryProblem::NotConfirmed {
            duration: Duration::from_millis(1_100)
        }),
        "{:?}",
        clip.problems
    );
}

#[test]
fn time_left_out_is_not_counted_as_unconfirmed_without_a_durable_record() {
    // The journal holds its header only: nothing is confirmed. Fragment 6
    // is damaged, and fragments 7 to 15 are kept after it.
    let dir = fresh_dir("salvage_unconfirmed_header_only");
    let recording = clip("clip.mp4");
    let mut media = recording.media.clone();
    flip_sample_size(&recording, &mut media, 6);
    fs::write(dir.join("clip.mp4"), &media).unwrap();
    fs::write(
        dir.join("clip.mp4.orjournal"),
        &recording.journal[..recording.record_ends[0]],
    )
    .unwrap();
    let found = scan(&recovery(), &dir);
    let clip = session(&found, "clip.mp4");
    assert_eq!(clip.confirmed, None);
    let recovered = clip.recoverable.as_ref().unwrap();
    assert_eq!(recovered.held(), Duration::from_millis(1_400));
    // All of the 1.4 s held is unconfirmed; the 0.1 s left out is not
    // held at all.
    assert!(
        clip.problems.contains(&RecoveryProblem::NotConfirmed {
            duration: Duration::from_millis(1_400)
        }),
        "{:?}",
        clip.problems
    );
}
