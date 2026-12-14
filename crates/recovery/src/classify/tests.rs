//! One test per row of the ADR-0025 classification table, then the
//! journal cross-check and the lost tail, on real files from the writer.

use std::io::Cursor;
use std::time::Duration;

use openrecord_application::ports::muxing::{Checkpoint, MuxSummary};
use openrecord_application::ports::recovery::{Defect, RecoveryJournal};

use super::*;
use crate::journal::{crc32, JournalHeader, JournalWriter};
use crate::testing::record;
use crate::walk::{walk, Keep, WalkLimits};

/// 12 frames, a keyframe every 4, fragments of at most 100 ms: an init
/// segment and 6 fragments of 3, 1, 3, 1, 3 and 1 samples.
fn recording() -> (Vec<u8>, Vec<MuxSummary>) {
    let recorded = record(12, 4, Duration::from_millis(100));
    assert_eq!(recorded.checkpoints.len(), 7);
    (recorded.data, recorded.checkpoints)
}

fn at(summary: &MuxSummary) -> usize {
    usize::try_from(summary.bytes_written).unwrap()
}

fn media(data: &[u8]) -> MediaRead {
    media_keeping(data, Keep::All)
}

fn media_keeping(data: &[u8], keep: Keep<'_>) -> MediaRead {
    let walk = walk(
        &mut Cursor::new(data),
        data.len() as u64,
        &WalkLimits::default(),
        keep,
    )
    .unwrap();
    MediaRead::Read {
        len: data.len() as u64,
        walk,
    }
}

fn header(container: &str) -> JournalHeader {
    JournalHeader {
        session: 1,
        media: "clip.mp4".into(),
        container: container.into(),
    }
}

/// A journal as the mux loop writes it: `(checkpoint, durable)` records,
/// then a final record when given.
fn journal_bytes(records: &[(MuxSummary, bool)], finalized: Option<(MuxSummary, bool)>) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut journal = JournalWriter::new(&mut out, &header("fmp4")).unwrap();
        for &(committed, durable) in records {
            let checkpoint = Checkpoint {
                committed,
                keyframe_aligned: true,
            };
            journal.checkpoint(&checkpoint, durable).unwrap();
        }
        if let Some((summary, durable)) = finalized {
            journal.finalize(&summary, durable).unwrap();
        }
    }
    out
}

/// `later - earlier`, which must not be negative.
fn between(later: Duration, earlier: Duration) -> Duration {
    later.checked_sub(earlier).unwrap()
}

fn durable(checkpoints: &[MuxSummary]) -> Vec<(MuxSummary, bool)> {
    checkpoints.iter().map(|&c| (c, true)).collect()
}

fn journal(records: &[(MuxSummary, bool)], finalized: Option<(MuxSummary, bool)>) -> JournalRead {
    interpret_journal(&journal_bytes(records, finalized), "clip.mp4")
}

fn inputs(journal: JournalRead, media_read: MediaRead) -> Inputs {
    let journal_path =
        (!matches!(journal, JournalRead::Missing)).then(|| PathBuf::from("clip.mp4.orjournal"));
    Inputs {
        media: PathBuf::from("clip.mp4"),
        journal_path,
        in_progress: false,
        journal,
        media_read,
        fingerprints: Fingerprints::default(),
        recently_modified: false,
        outputs: Vec::new(),
        leftovers: Vec::new(),
    }
}

fn run(journal: JournalRead, media_read: MediaRead) -> SessionScan {
    classify(inputs(journal, media_read))
}

/// What the walk recovers from `data`.
fn content(data: &[u8]) -> Content {
    let MediaRead::Read {
        walk: WalkOutcome::Walked(walk),
        ..
    } = media(data)
    else {
        panic!("not walked")
    };
    walk.content(walk.last())
}

/// A header record written by hand, with its checksum.
fn raw_header(version: u32, media: &str) -> Vec<u8> {
    let json = format!(
        "{{\"type\":\"header\",\"version\":{version},\"session\":1,\"media\":\"{media}\",\
         \"container\":\"fmp4\"}}"
    );
    format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes()
}

// ---------------------------------------------------------------------------
// The classification table
// ---------------------------------------------------------------------------

#[test]
fn row_1_a_recording_in_progress_is_not_read() {
    assert!(!media_needed(true, &JournalRead::Missing));
    let mut inputs = inputs(JournalRead::NotRead, MediaRead::NotRead);
    inputs.in_progress = true;
    let scan = classify(inputs);
    assert_eq!(scan.status, SessionStatus::InProgress);
    assert_eq!(scan.journal_finding, JournalFinding::NotRead);
    assert_eq!(scan.problems, vec![]);
    assert_eq!(scan.recoverable, None);
}

#[test]
fn row_2_a_journal_from_a_newer_version_is_left_alone() {
    let read = interpret_journal(&raw_header(3, "clip.mp4"), "clip.mp4");
    assert_eq!(read, JournalRead::NewerVersion(3));
    assert!(!media_needed(false, &read));
    let scan = run(read, MediaRead::NotRead);
    assert_eq!(scan.status, SessionStatus::NewerVersion { version: 3 });
    assert_eq!(
        scan.journal_finding,
        JournalFinding::NewerVersion { version: 3 }
    );
    assert_eq!(scan.problems, vec![]);
}

#[test]
fn row_3_another_container_is_not_handled() {
    let mut out = Vec::new();
    JournalWriter::new(&mut out, &header("mkv")).unwrap();
    let read = interpret_journal(&out, "clip.mp4");
    assert!(!media_needed(false, &read));
    let scan = run(read, MediaRead::NotRead);
    assert_eq!(
        scan.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::UnsupportedContainer)
    );
    assert_eq!(
        scan.journal_finding,
        JournalFinding::UnsupportedContainer("mkv".into())
    );
}

#[test]
fn row_4_a_missing_or_unreadable_recording_is_unrecoverable() {
    let scan = run(journal(&[], None), MediaRead::Missing);
    assert_eq!(
        scan.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing)
    );
    let scan = run(
        JournalRead::Missing,
        MediaRead::Unreadable(io::ErrorKind::PermissionDenied),
    );
    assert_eq!(
        scan.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::Unreadable)
    );
    assert_eq!(
        scan.problems,
        vec![RecoveryProblem::MediaUnreadable {
            kind: io::ErrorKind::PermissionDenied
        }]
    );
}

#[test]
fn row_5_an_empty_file_is_clean_only_when_its_journal_says_so() {
    // The mux loop journals an empty recording as a header and a final
    // record of nothing.
    let stopped_empty = journal(&[], Some((MuxSummary::default(), true)));
    assert_eq!(run(stopped_empty, media(&[])).status, SessionStatus::Clean);
    let empty = SessionStatus::Unrecoverable(UnrecoverableReason::Empty);
    let (_, checkpoints) = recording();
    let started = journal(&durable(&checkpoints[..1]), None);
    assert_eq!(run(started, media(&[])).status, empty);
    assert_eq!(run(JournalRead::Missing, media(&[])).status, empty);
    assert_eq!(run(JournalRead::Corrupt, media(&[])).status, empty);
}

#[test]
fn row_6_headers_tell_foreign_files_from_damaged_recordings() {
    let foreign = b"plain text, not a recording".to_vec();
    assert_eq!(
        run(JournalRead::Missing, media(&foreign)).status,
        SessionStatus::NotARecording
    );
    assert_eq!(
        run(journal(&[], None), media(&foreign)).status,
        SessionStatus::Unrecoverable(UnrecoverableReason::HeaderDamaged)
    );
    let classic = MediaRead::Read {
        len: 100,
        walk: WalkOutcome::Header(HeaderFailure::NotFragmented),
    };
    assert_eq!(
        run(JournalRead::Missing, classic.clone()).status,
        SessionStatus::NotARecording
    );
    assert_eq!(
        run(JournalRead::Corrupt, classic).status,
        SessionStatus::Unrecoverable(UnrecoverableReason::NotFragmented)
    );
    let (data, checkpoints) = recording();
    let cut_in_moov = &data[..at(&checkpoints[0]) - 1];
    for read in [JournalRead::Missing, journal(&[], None)] {
        assert_eq!(
            run(read, media(cut_in_moov)).status,
            SessionStatus::Unrecoverable(UnrecoverableReason::HeaderIncomplete)
        );
    }
}

#[test]
fn row_7_an_init_segment_without_a_complete_fragment_is_unrecoverable() {
    let (data, checkpoints) = recording();
    let cut = &data[..at(&checkpoints[0]) + 10];
    let scan = run(journal(&durable(&checkpoints[..1]), None), media(cut));
    assert_eq!(
        scan.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::NoCompleteFragment)
    );
    assert_eq!(scan.recoverable, None);
    assert_eq!(scan.stop, Some(StopReason::Cut));
    assert_eq!(
        scan.lost,
        Some(LostTail {
            bytes_after_prefix: 10,
            at_least: None,
            basis: LostBasis::Unknown,
        })
    );
}

#[test]
fn row_8_a_finished_recording_that_matches_its_journal_is_clean() {
    let (data, checkpoints) = recording();
    let last = checkpoints[6];
    let scan = run(
        journal(&durable(&checkpoints), Some((last, true))),
        media(&data),
    );
    assert_eq!(scan.status, SessionStatus::Clean);
    assert_eq!(
        scan.journal_finding,
        JournalFinding::Valid {
            finalized: true,
            damaged_record: false
        }
    );
    assert_eq!(scan.recoverable.as_ref().unwrap().samples, 12);
    assert_eq!(scan.confirmed, scan.recoverable);
    assert_eq!((scan.problems, scan.lost), (vec![], None));

    // A different duration alone is only reported.
    let longer = MuxSummary {
        duration: last.duration + Duration::from_secs(1),
        ..last
    };
    let scan = run(
        journal(&durable(&checkpoints), Some((longer, true))),
        media(&data),
    );
    assert_eq!(scan.status, SessionStatus::Clean);
    assert_eq!(
        scan.problems,
        vec![RecoveryProblem::DurationDiffers {
            journal: longer.duration,
            file: last.duration
        }]
    );
}

#[test]
fn row_8_a_finished_recording_that_no_longer_matches_is_whole() {
    let (data, checkpoints) = recording();
    let last = checkpoints[6];
    let shortened = &data[..at(&checkpoints[4])];
    let scan = run(
        journal(&durable(&checkpoints), Some((last, true))),
        media(shortened),
    );
    assert_eq!(scan.status, SessionStatus::Whole);
    assert_eq!(scan.stop, Some(StopReason::EndOfFile));
    assert_eq!(
        scan.problems,
        vec![
            RecoveryProblem::FinishedButChanged,
            RecoveryProblem::JournalAheadOfFile
        ]
    );
    assert_eq!(scan.confirmed, None);
    assert_eq!(
        scan.lost,
        Some(LostTail {
            bytes_after_prefix: 0,
            at_least: Some(between(last.duration, checkpoints[4].duration)),
            basis: LostBasis::Journal,
        })
    );
}

#[test]
fn row_8_a_cancelled_recording_is_whole_and_confirmed() {
    // The mux loop checkpoints a cancelled recording but never finalizes
    // it.
    let (data, checkpoints) = recording();
    let scan = run(journal(&durable(&checkpoints), None), media(&data));
    assert_eq!(scan.status, SessionStatus::Whole);
    assert_eq!(scan.confirmed, scan.recoverable);
    assert_eq!((scan.problems, scan.lost), (vec![], None));
}

#[test]
fn row_8_a_whole_file_without_a_journal_is_clean() {
    let (data, _) = recording();
    let scan = run(JournalRead::Missing, media(&data));
    assert_eq!(scan.status, SessionStatus::Clean);
    assert_eq!(scan.journal_finding, JournalFinding::Missing);
    assert_eq!((scan.confirmed, scan.problems), (None, vec![]));
}

#[test]
fn row_8_a_journal_that_cannot_be_used_leaves_the_file_to_speak_for_itself() {
    let (data, _) = recording();
    for (read, problem) in [
        (JournalRead::Corrupt, RecoveryProblem::JournalCorrupt),
        (JournalRead::Unreadable, RecoveryProblem::JournalUnreadable),
        (
            JournalRead::NamesOtherFile,
            RecoveryProblem::JournalNamesOtherFile,
        ),
    ] {
        let scan = run(read, media(&data));
        assert_eq!(scan.status, SessionStatus::Whole);
        assert_eq!(scan.confirmed, None);
        assert_eq!(scan.problems, vec![problem]);
    }
}

#[test]
fn row_9_a_cut_recording_is_recoverable_up_to_its_last_whole_fragment() {
    let (data, checkpoints) = recording();
    // Inside the payload of fragment 4 (1 sample): its header is whole.
    let cut = at(&checkpoints[3]) + 88 + 12 + 8 + 2;
    let scan = run(
        journal(&durable(&checkpoints[..4]), None),
        media(&data[..cut]),
    );
    assert_eq!(scan.status, SessionStatus::Recoverable);
    let recovered = scan.recoverable.clone().unwrap();
    assert_eq!(
        (recovered.bytes, recovered.fragments, recovered.samples),
        (checkpoints[3].bytes_written, 3, 7)
    );
    assert_eq!(recovered.duration, checkpoints[3].duration);
    assert_eq!(scan.confirmed, scan.recoverable);
    let after = (cut - at(&checkpoints[3])) as u64;
    assert_eq!(
        scan.problems,
        vec![RecoveryProblem::Truncated { bytes: after }]
    );
    // The cut fragment's own header says it held one 1/30 s sample.
    assert_eq!(
        scan.lost,
        Some(LostTail {
            bytes_after_prefix: after,
            at_least: Some(Duration::from_nanos(33_333_333)),
            basis: LostBasis::CutFragmentHeader,
        })
    );
    // Whatever the journal says, a cut file is recoverable.
    let finalized = journal(&durable(&checkpoints), Some((checkpoints[6], true)));
    assert_eq!(
        run(finalized, media(&data[..cut])).status,
        SessionStatus::Recoverable
    );
    assert_eq!(
        run(JournalRead::Missing, media(&data[..cut])).status,
        SessionStatus::Recoverable
    );
}

// ---------------------------------------------------------------------------
// Cross-check and lost tail
// ---------------------------------------------------------------------------

#[test]
fn fragments_after_the_last_durable_checkpoint_are_not_confirmed() {
    let (data, checkpoints) = recording();
    let mut records = durable(&checkpoints[..3]);
    records.extend(checkpoints[3..6].iter().map(|&c| (c, false)));
    let cut = &data[..at(&checkpoints[5]) + 3];
    let scan = run(journal(&records, None), media(cut));
    assert_eq!(scan.status, SessionStatus::Recoverable);
    let confirmed = scan.confirmed.clone().unwrap();
    assert_eq!(confirmed.bytes, checkpoints[2].bytes_written);
    assert_eq!(
        scan.problems,
        vec![
            RecoveryProblem::Truncated { bytes: 3 },
            RecoveryProblem::NotConfirmed {
                duration: between(checkpoints[5].duration, checkpoints[2].duration)
            },
        ]
    );
    // Cut inside a fragment header: only the bytes are known.
    assert_eq!(
        scan.lost,
        Some(LostTail {
            bytes_after_prefix: 3,
            at_least: None,
            basis: LostBasis::Unknown,
        })
    );
}

#[test]
fn the_boundaries_the_scanner_keeps_classify_as_a_full_walk_does() {
    let (data, checkpoints) = recording();
    let mut records = durable(&checkpoints[..3]);
    records.extend(checkpoints[3..6].iter().map(|&c| (c, false)));
    let cut = &data[..at(&checkpoints[5]) + 3];
    let off_boundary = MuxSummary {
        bytes_written: checkpoints[2].bytes_written + 1,
        ..checkpoints[2]
    };
    let cases = [
        // Confirmed up to a durable checkpoint in the middle.
        (journal(&records, None), cut),
        // A durable final record.
        (
            journal(&durable(&checkpoints), Some((checkpoints[6], true))),
            &data[..],
        ),
        // Ahead of the file, off a boundary, no durable record, no journal.
        (journal(&durable(&checkpoints[..6]), None), &data[..40]),
        (journal(&[(off_boundary, true)], None), &data[..]),
        (journal(&[(checkpoints[4], false)], None), cut),
        (JournalRead::Missing, cut),
    ];
    for (journal, file) in cases {
        let keep = journal_boundaries(&journal);
        assert!(keep.len() <= 1);
        let full = run(journal.clone(), media(file));
        let kept = run(journal, media_keeping(file, Keep::At(&keep)));
        assert_eq!(kept, full);
    }
}

#[test]
fn without_any_durable_record_nothing_is_confirmed() {
    let (data, checkpoints) = recording();
    let records: Vec<_> = checkpoints.iter().map(|&c| (c, false)).collect();
    let cut = &data[..data.len() - 1];
    let scan = run(journal(&records[..6], None), media(cut));
    assert_eq!(scan.status, SessionStatus::Recoverable);
    assert_eq!(scan.confirmed, None);
    assert!(scan.problems.contains(&RecoveryProblem::NotConfirmed {
        duration: checkpoints[5].duration
    }));
}

#[test]
fn a_journal_ahead_of_the_file_is_reported() {
    let (data, checkpoints) = recording();
    let cut = &data[..at(&checkpoints[2]) + 5];
    let scan = run(journal(&durable(&checkpoints[..6]), None), media(cut));
    assert_eq!(scan.status, SessionStatus::Recoverable);
    assert_eq!(scan.confirmed, None);
    assert_eq!(
        scan.problems,
        vec![
            RecoveryProblem::Truncated { bytes: 5 },
            RecoveryProblem::JournalAheadOfFile
        ]
    );
    assert_eq!(
        scan.lost,
        Some(LostTail {
            bytes_after_prefix: 5,
            at_least: Some(between(checkpoints[5].duration, checkpoints[2].duration)),
            basis: LostBasis::Journal,
        })
    );
}

#[test]
fn a_journal_that_disagrees_is_reported_and_the_file_trusted() {
    let (data, checkpoints) = recording();
    let off_boundary = MuxSummary {
        bytes_written: checkpoints[2].bytes_written + 1,
        ..checkpoints[2]
    };
    let wrong_samples = MuxSummary {
        samples: checkpoints[2].samples + 1,
        ..checkpoints[2]
    };
    for record in [off_boundary, wrong_samples] {
        let scan = run(journal(&[(record, true)], None), media(&data));
        assert_eq!(scan.status, SessionStatus::Whole);
        assert_eq!(scan.confirmed, None);
        assert_eq!(scan.problems, vec![RecoveryProblem::JournalDisagrees]);
        assert_eq!(scan.recoverable.unwrap().samples, 12);
    }
}

#[test]
fn damaged_and_torn_journal_tails_are_told_apart() {
    let (data, checkpoints) = recording();
    let sound = journal_bytes(&durable(&checkpoints[..4]), None);
    let torn = [&sound[..], b"{\"type\":\"checkpoint\",\"by"].concat();
    let JournalRead::Usable {
        state,
        damaged_record,
    } = interpret_journal(&torn, "clip.mp4")
    else {
        panic!("torn journal unusable")
    };
    assert!(!damaged_record);
    assert_eq!(
        state.last_durable_checkpoint.unwrap().committed,
        checkpoints[3]
    );

    // A damaged middle record: the records after it are lost too.
    let ends: Vec<usize> = sound
        .iter()
        .enumerate()
        .filter(|(_, &byte)| byte == b'\n')
        .map(|(index, _)| index + 1)
        .collect();
    let mut damaged = sound.clone();
    damaged[ends[2] + 5] ^= 0x01;
    let read = interpret_journal(&damaged, "clip.mp4");
    let JournalRead::Usable {
        state,
        damaged_record,
    } = &read
    else {
        panic!("damaged journal unusable")
    };
    assert!(damaged_record);
    assert_eq!(
        state.last_durable_checkpoint.unwrap().committed,
        checkpoints[1]
    );
    let scan = run(read, media(&data[..=at(&checkpoints[3])]));
    assert_eq!(
        scan.journal_finding,
        JournalFinding::Valid {
            finalized: false,
            damaged_record: true
        }
    );
    assert_eq!(scan.confirmed.unwrap().bytes, checkpoints[1].bytes_written);
    assert_eq!(
        scan.problems,
        vec![
            RecoveryProblem::JournalDamagedRecord,
            RecoveryProblem::Truncated { bytes: 1 },
            RecoveryProblem::NotConfirmed {
                duration: between(checkpoints[3].duration, checkpoints[1].duration)
            },
        ]
    );

    // A broken header checksum, a version 0 header, another file's name.
    let mut broken = sound.clone();
    broken[3] ^= 0x01;
    assert_eq!(interpret_journal(&broken, "clip.mp4"), JournalRead::Corrupt);
    assert_eq!(
        interpret_journal(&raw_header(0, "clip.mp4"), "clip.mp4"),
        JournalRead::Corrupt
    );
    assert_eq!(
        interpret_journal(&raw_header(1, "other.mp4"), "clip.mp4"),
        JournalRead::NamesOtherFile
    );
    assert_eq!(
        interpret_journal(&raw_header(1, "../clip.mp4"), "clip.mp4"),
        JournalRead::NamesOtherFile
    );
    assert!(matches!(
        interpret_journal(&raw_header(1, "clip.mp4"), "clip.mp4"),
        JournalRead::Usable { .. }
    ));
}

#[test]
fn damage_and_blank_space_stop_the_walk_with_their_reason() {
    let (data, checkpoints) = recording();
    // The size of the first sample of fragment 3.
    let mut damaged = data.clone();
    damaged[at(&checkpoints[2]) + 88 + 7] ^= 0x01;
    let scan = run(JournalRead::Missing, media(&damaged));
    assert_eq!(scan.status, SessionStatus::Recoverable);
    let after = data.len() as u64 - checkpoints[2].bytes_written;
    assert_eq!(
        scan.problems,
        vec![RecoveryProblem::Damaged {
            fragment: 3,
            defect: Defect::DataLayout,
            bytes: after
        }]
    );
    assert_eq!(
        scan.stop,
        Some(StopReason::Damaged {
            fragment: 3,
            defect: Defect::DataLayout
        })
    );

    let blank = [&data[..at(&checkpoints[3])], &[0_u8; 100][..]].concat();
    let scan = run(JournalRead::Missing, media(&blank));
    assert_eq!(scan.status, SessionStatus::Recoverable);
    assert_eq!(scan.stop, Some(StopReason::Unwritten));
    assert_eq!(
        scan.problems,
        vec![RecoveryProblem::Unwritten { bytes: 100 }]
    );
    assert_eq!(content(&blank).fragments, 3);
}

#[test]
fn timeline_jumps_become_plain_problems() {
    let (mut data, checkpoints) = recording();
    // tfdt of fragment 3 (it starts at tick 4): 10 ticks later.
    let tfdt = at(&checkpoints[2]) + 60;
    data[tfdt..tfdt + 8].copy_from_slice(&14_u64.to_be_bytes());
    let scan = run(JournalRead::Missing, media(&data));
    assert_eq!(scan.status, SessionStatus::Clean);
    assert_eq!(
        scan.problems,
        vec![
            RecoveryProblem::TimelineGap {
                track_id: 1,
                fragment: 3,
                gap: Duration::from_nanos(333_333_333),
            },
            RecoveryProblem::TimelineOverlap {
                track_id: 1,
                fragment: 4,
                overlap: Duration::from_nanos(333_333_333),
            },
        ]
    );
}

#[test]
fn recent_changes_and_unfinished_repairs_are_reported() {
    let (data, _) = recording();
    let mut inputs = inputs(JournalRead::Missing, media(&data));
    inputs.recently_modified = true;
    inputs.leftovers = vec![
        PathBuf::from("clip.recovered.mp4"),
        PathBuf::from("clip.recovered.mp4.orpartial"),
    ];
    let scan = classify(inputs);
    assert!(scan.recently_modified);
    assert_eq!(
        scan.problems,
        vec![
            RecoveryProblem::RecentlyModified,
            RecoveryProblem::InterruptedRepair { files: 2 }
        ]
    );
}
