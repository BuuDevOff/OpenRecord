//! Fragment checksums of the version 2 journal (ADR-0073): written by the
//! journal of a real recording file, and used by the scanner to tell a
//! whole fragment from one whose sample data changed, which the structure
//! alone cannot show. Version 1 journals, which have none, still read.

mod support;

use std::fs;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::ContainerWriter;
use openrecord_application::ports::recovery::{
    Defect, JournalFinding, RecoveryJournal, RecoveryPort, RecoveryProblem, RepairExtent,
    SessionStatus, StopReason,
};
use openrecord_muxing::Fmp4Writer;
use openrecord_recovery::{
    crc32, create_journal_file, create_recording_file, journal_path_for, read_journal,
    FileRecovery, JournalHeader, RecoveryConfig, JOURNAL_VERSION,
};
use support::{fresh_dir, record, scan, to_version_1, End, Recording};

/// 45 frames, a keyframe every 15, 15 fragments of 3 frames (100 ms).
fn clip(name: &str, end: End) -> Recording {
    record(name, 45, 15, end)
}

/// The offset of the last byte of fragment `n` (from 1): sample data.
fn last_byte_of(recording: &Recording, n: usize) -> usize {
    usize::try_from(recording.checkpoints[n].bytes_written).unwrap() - 1
}

fn recovery(verify_checksums: bool) -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        verify_checksums,
        ..RecoveryConfig::default()
    })
}

/// What the desktop does when it starts a recording (`create_output`):
/// the file through `create_recording_file`, the journal through
/// `create_journal_file`. Every fragment gets its checksum in the journal,
/// computed from the file as it is on disk.
#[test]
fn the_recording_path_journals_a_checksum_for_every_fragment() {
    let dir = fresh_dir("checksums_recording_path");
    let path = dir.join("clip.mp4");
    let file = create_recording_file(&path).unwrap();
    let mut journal = create_journal_file(
        &path,
        &JournalHeader {
            session: 1,
            media: "clip.mp4".into(),
            container: "fmp4".into(),
        },
    )
    .unwrap();
    let mut writer =
        Fmp4Writer::new(file, support::track_for_tests(), Duration::from_millis(100)).unwrap();
    let mut ends = Vec::new();
    let mut checkpointed = 0;
    for index in 0..45 {
        writer
            .write_packet(0, &support::packet_for_tests(index, index % 15 == 0))
            .unwrap();
        let checkpoint = writer.checkpoint();
        if checkpoint.committed.bytes_written > checkpointed {
            checkpointed = checkpoint.committed.bytes_written;
            ends.push(checkpointed);
            // Every other checkpoint, as the durability thread coalesces
            // them when a sync takes long.
            if ends.len() % 2 == 1 {
                writer.sync().unwrap();
                journal.checkpoint(&checkpoint, true).unwrap();
            }
        }
    }
    let summary = writer.finish().unwrap();
    ends.push(summary.bytes_written);
    writer.sync().unwrap();
    journal.finalize(&summary, true).unwrap();
    drop((writer, journal));

    let media = fs::read(&path).unwrap();
    let state = read_journal(&fs::read(journal_path_for(&path)).unwrap()).unwrap();
    assert_eq!(state.version, JOURNAL_VERSION);
    assert_eq!(JOURNAL_VERSION, 2);
    assert_eq!(summary.fragments, 15);
    assert_eq!(state.checksums.len(), 15);
    for (index, checksum) in state.checksums.iter().enumerate() {
        let (start, end) = (ends[index], ends[index + 1]);
        assert_eq!(checksum.fragment, index as u64 + 1);
        assert_eq!((checksum.start, checksum.end), (start, end));
        let bytes = &media[usize::try_from(start).unwrap()..usize::try_from(end).unwrap()];
        assert_eq!(checksum.crc32, crc32(bytes), "fragment {}", index + 1);
    }
    println!(
        "journal of 15 fragments: {} bytes, {} lines",
        fs::metadata(journal_path_for(&path)).unwrap().len(),
        fs::read(journal_path_for(&path))
            .unwrap()
            .split_inclusive(|&byte| byte == b'\n')
            .count()
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// A recording killed before its final record, with one byte of sample
/// data changed in its last fragment. The structure is intact: only the
/// checksum shows it. With a version 1 journal, or with checks off, the
/// change goes unnoticed, as before.
#[test]
fn a_changed_sample_byte_is_found_by_its_checksum() {
    let recording = clip("clip.mp4", End::Cancelled);
    let mut media = recording.media.clone();
    media[last_byte_of(&recording, 15)] ^= 0x01;
    for (test, journal, verify, caught) in [
        ("checksum_v2", recording.journal.clone(), true, true),
        ("checksum_v1", to_version_1(&recording.journal), true, false),
        ("checksum_off", recording.journal.clone(), false, false),
    ] {
        let dir = fresh_dir(test);
        fs::write(dir.join("clip.mp4"), &media).unwrap();
        fs::write(dir.join("clip.mp4.orjournal"), &journal).unwrap();
        let recovery = recovery(verify);
        let found = recovery.scan(&dir, &[]).unwrap();
        let clip = &found.sessions[0];
        assert!(
            matches!(clip.journal_finding, JournalFinding::Valid { .. }),
            "{test}"
        );
        if !caught {
            assert_eq!(clip.status, SessionStatus::Whole, "{test}");
            assert_eq!(clip.recoverable.as_ref().unwrap().fragments, 15, "{test}");
            continue;
        }
        assert_eq!(clip.status, SessionStatus::Recoverable, "{test}");
        assert_eq!(
            clip.stop,
            Some(StopReason::Damaged {
                fragment: 15,
                defect: Defect::Checksum
            })
        );
        let kept = recording.checkpoints[14];
        let recoverable = clip.recoverable.as_ref().unwrap();
        assert_eq!(
            (
                recoverable.bytes,
                recoverable.fragments,
                recoverable.samples
            ),
            (kept.bytes_written, 14, kept.samples)
        );
        assert!(clip.problems.contains(&RecoveryProblem::Damaged {
            fragment: 15,
            defect: Defect::Checksum,
            bytes: media.len() as u64 - kept.bytes_written,
        }));
        // The journal said the whole file was synced: the disk changed it.
        assert!(clip.problems.contains(&RecoveryProblem::JournalAheadOfFile));
        let (_canceller, cancel) = cancellation_pair();
        let output = recovery
            .repair(clip, RepairExtent::AllComplete, &cancel)
            .unwrap();
        assert_eq!(output.content.fragments, 14);
        let validation = recovery.validate(clip, &output.output, &cancel).unwrap();
        assert!(validation.passed && validation.complete, "{validation}");
        assert_eq!(
            fs::read(&output.output).unwrap(),
            &recording.media[..usize::try_from(kept.bytes_written).unwrap()]
        );
    }
}

/// A recording stopped cleanly whose file still matches its final record
/// is clean, and its fragments are not read whole (ADR-0025 checks a clean
/// recording no further). Once the file no longer matches, they are.
#[test]
fn only_a_recording_that_no_longer_matches_its_final_record_is_read_whole() {
    let recording = clip("clip.mp4", End::Finalized);
    let mut changed = recording.media.clone();
    changed[last_byte_of(&recording, 9)] ^= 0x80;
    let dir = fresh_dir("checksum_clean");
    fs::write(dir.join("clip.mp4"), &changed).unwrap();
    fs::write(dir.join("clip.mp4.orjournal"), &recording.journal).unwrap();
    assert_eq!(scan(&dir).sessions[0].status, SessionStatus::Clean);

    // The same with a blank tail: the final record no longer matches.
    changed.extend([0_u8; 64]);
    fs::write(dir.join("clip.mp4"), &changed).unwrap();
    let found = scan(&dir);
    let clip = &found.sessions[0];
    assert_eq!(clip.status, SessionStatus::Recoverable);
    // Fragment 9 is left out; the fragments after it are kept, up to the
    // blank tail (ADR-0073).
    let left_out = clip
        .problems
        .iter()
        .find(|problem| matches!(problem, RecoveryProblem::LeftOut { .. }));
    assert!(
        matches!(
            left_out,
            Some(RecoveryProblem::LeftOut {
                fragment: 9,
                fragments: 1,
                found: StopReason::Damaged {
                    fragment: 9,
                    defect: Defect::Checksum
                },
                ..
            })
        ),
        "{:?}",
        clip.problems
    );
    assert_eq!(clip.stop, Some(StopReason::Unwritten));
    assert_eq!(clip.recoverable.as_ref().unwrap().fragments, 14);
}

/// A changed sample byte in a middle fragment of a recording killed
/// before its final record: only the checksum shows it. That fragment is
/// left out, the fragments after it are kept and renumbered in the copy,
/// and the validation, which walks the recording against the same
/// checksums, passes it.
#[test]
fn a_fragment_whose_checksum_fails_in_the_middle_is_left_out_of_the_copy() {
    let recording = clip("clip.mp4", End::Cancelled);
    let mut media = recording.media.clone();
    media[last_byte_of(&recording, 6)] ^= 0x01;
    let dir = fresh_dir("checksum_middle");
    fs::write(dir.join("clip.mp4"), &media).unwrap();
    fs::write(dir.join("clip.mp4.orjournal"), &recording.journal).unwrap();
    let recovery = recovery(true);
    let found = recovery.scan(&dir, &[]).unwrap();
    let clip = &found.sessions[0];
    assert_eq!(clip.status, SessionStatus::Recoverable);
    assert_eq!(clip.stop, Some(StopReason::EndOfFile));
    let at = |n: usize| usize::try_from(recording.checkpoints[n].bytes_written).unwrap();
    let sixth = (at(6) - at(5)) as u64;
    assert!(
        clip.problems.contains(&RecoveryProblem::LeftOut {
            fragment: 6,
            fragments: 1,
            found: StopReason::Damaged {
                fragment: 6,
                defect: Defect::Checksum
            },
            bytes: sixth,
            duration: Duration::from_millis(100),
            resumes_on_keyframe: Some(false),
        }),
        "{:?}",
        clip.problems
    );
    let recoverable = clip.recoverable.as_ref().unwrap();
    assert_eq!(
        (recoverable.fragments, recoverable.bytes),
        (14, media.len() as u64 - sixth)
    );

    let (_canceller, cancel) = cancellation_pair();
    let output = recovery
        .repair(clip, RepairExtent::AllComplete, &cancel)
        .unwrap();
    // The init segment and fragments 1 to 5 as they are, then fragments
    // 7 to 15 numbered 6 to 14 (moof 8, mfhd header 8, version 4).
    let mut expected = recording.media[..at(5)].to_vec();
    for n in 7..=15_u32 {
        let from = expected.len();
        expected.extend_from_slice(&recording.media[at(n as usize - 1)..at(n as usize)]);
        expected[from + 20..from + 24].copy_from_slice(&(n - 1).to_be_bytes());
    }
    assert!(fs::read(&output.output).unwrap() == expected);
    let validation = recovery.validate(clip, &output.output, &cancel).unwrap();
    assert!(validation.passed && validation.complete, "{validation}");
    fs::remove_dir_all(&dir).unwrap();
}
