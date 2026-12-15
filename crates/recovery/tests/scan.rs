//! The startup recovery scanner on real fragmented MP4 recordings written
//! to disk (ADR-0025): finished, cancelled, cut at many offsets, damaged,
//! with broken or newer journals, empty, missing, foreign, in progress.
//! Every scan is checked to leave every file of the directory unchanged.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use openrecord_application::ports::muxing::MuxSummary;
use openrecord_application::ports::recovery::{
    Content, Defect, Fingerprints, JournalFinding, LostBasis, LostTail, RecoveryError,
    RecoveryJournal, RecoveryPort, RecoveryProblem, RecoveryScan, SessionScan, SessionStatus,
    StopReason, TrackKind, UnrecoverableReason,
};
use openrecord_recovery::{crc32, FileRecovery, JournalHeader, JournalWriter};
use support::{fresh_dir, raw_header, record, record_with, scan, scan_unchanged, End, Recording};

/// 45 frames, a keyframe every 15, 15 fragments of 3 frames (100 ms).
fn clip(name: &str, end: End) -> Recording {
    let recording = record(name, 45, 15, end);
    assert_eq!(recording.checkpoints.len(), 16);
    recording
}

fn session<'a>(scan: &'a RecoveryScan, name: &str) -> &'a SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
}

fn names(scan: &RecoveryScan) -> Vec<String> {
    scan.sessions.iter().map(SessionScan::media_name).collect()
}

fn between(later: Duration, earlier: Duration) -> Duration {
    later.checked_sub(earlier).unwrap()
}

/// What a scan must report as recoverable up to `checkpoint`.
fn assert_content(content: &Content, checkpoint: &MuxSummary) {
    assert_eq!(
        (
            content.bytes,
            content.fragments,
            content.samples,
            content.duration
        ),
        (
            checkpoint.bytes_written,
            checkpoint.fragments,
            checkpoint.samples,
            checkpoint.duration
        )
    );
    assert_eq!(content.tracks.len(), 1);
    let track = &content.tracks[0];
    assert_eq!(
        (track.track_id, track.kind, track.codec.as_str()),
        (1, TrackKind::Video, "av01")
    );
    assert_eq!(
        (track.samples, track.duration),
        (checkpoint.samples, checkpoint.duration)
    );
}

/// A journal for `name`: a header naming it, then `records` taken from
/// another recording's journal.
fn journal_named(name: &str, recording: &Recording, records: usize) -> Vec<u8> {
    let header_end = recording.record_ends[0];
    let end = recording.record_ends[records];
    [
        &raw_header(1, name)[..],
        &recording.journal[header_end..end],
    ]
    .concat()
}

#[test]
fn finished_and_cancelled_recordings_are_whole() {
    let dir = fresh_dir("finished_and_cancelled");
    let done = clip("done.mp4", End::Finalized);
    done.write(&dir, "done.mp4");
    let cancelled = clip("cancelled.mp4", End::Cancelled);
    cancelled.write(&dir, "cancelled.mp4");

    let found = scan(&dir);
    assert_eq!(names(&found), ["cancelled.mp4", "done.mp4"]);
    assert_eq!(found.orphan_leftovers, Vec::<PathBuf>::new());

    let last = *done.checkpoints.last().unwrap();
    assert_eq!(
        (last.fragments, last.samples, last.duration),
        (15, 45, Duration::from_millis(1_500))
    );
    let finished = session(&found, "done.mp4");
    assert_eq!(finished.status, SessionStatus::Clean);
    assert_eq!(
        finished.journal_finding,
        JournalFinding::Valid {
            finalized: true,
            damaged_record: false
        }
    );
    assert_content(finished.recoverable.as_ref().unwrap(), &last);
    assert_eq!(finished.confirmed, finished.recoverable);
    assert_eq!(finished.stop, Some(StopReason::EndOfFile));
    assert_eq!((&finished.problems, finished.lost), (&vec![], None));
    assert_eq!(finished.journal, Some(dir.join("done.mp4.orjournal")));
    let media = finished.fingerprints.media.unwrap();
    let journal = finished.fingerprints.journal.unwrap();
    assert_eq!(
        (media.len, journal.len),
        (done.media.len() as u64, done.journal.len() as u64)
    );
    assert!(media.modified.is_some() && journal.modified.is_some());
    assert!(!finished.recently_modified);

    let cancelled = session(&found, "cancelled.mp4");
    assert_eq!(cancelled.status, SessionStatus::Whole);
    assert_eq!(
        cancelled.journal_finding,
        JournalFinding::Valid {
            finalized: false,
            damaged_record: false
        }
    );
    assert_content(cancelled.recoverable.as_ref().unwrap(), &last);
    assert_eq!(cancelled.confirmed, cancelled.recoverable);
    assert_eq!((&cancelled.problems, cancelled.lost), (&vec![], None));

    // A second scan finds the same.
    assert_eq!(scan(&dir), found);
}

/// Offsets inside each part of the file, and a sweep across it.
fn cut_offsets(recording: &Recording) -> BTreeSet<usize> {
    let len = recording.media.len();
    let init = usize::try_from(recording.init_len()).unwrap();
    let mut offsets: BTreeSet<usize> = (0..=len).step_by(37).collect();
    // Inside `ftyp`, inside `moov`, at the end of the init segment.
    offsets.extend([10, 28 + 20, init - 1, init, len - 1, len]);
    // Every fragment boundary.
    offsets.extend(
        recording
            .checkpoints
            .iter()
            .map(|checkpoint| usize::try_from(checkpoint.bytes_written).unwrap()),
    );
    for fragment in [1, 2, 8, 15] {
        let (start, size) = recording.moof(fragment);
        let moof_end = start + size;
        offsets.extend([
            start,            // at a boundary
            start + 4,        // inside the moof box header
            start + 30,       // inside its traf
            start + 90,       // inside its trun samples
            moof_end - 1,     // one byte short of a whole moof
            moof_end,         // a whole moof, no mdat
            moof_end + 4,     // inside the mdat box header
            moof_end + 8 + 2, // inside the mdat payload
        ]);
    }
    offsets
}

#[test]
fn a_recording_cut_anywhere_keeps_every_complete_fragment() {
    let dir = fresh_dir("cut_anywhere");
    let recording = clip("clip.mp4", End::Finalized);
    let offsets = cut_offsets(&recording);
    for &offset in &offsets {
        let name = format!("cut-{offset:05}.mp4");
        fs::write(dir.join(&name), &recording.media[..offset]).unwrap();
        // The journal as the crash left it: every record synced, so it
        // holds the checkpoints the file already holds.
        let kept = recording
            .checkpoints
            .iter()
            .filter(|checkpoint| checkpoint.bytes_written <= offset as u64)
            .count();
        let journal = journal_named(&name, &recording, kept);
        fs::write(dir.join(format!("{name}.orjournal")), journal).unwrap();
    }

    let found = scan(&dir);
    assert_eq!(found.sessions.len(), offsets.len());
    let init = recording.init_len();
    let first = recording.checkpoints[1].bytes_written;
    let mut recoverable = 0;
    for &offset in &offsets {
        let session = session(&found, &format!("cut-{offset:05}.mp4"));
        let at = offset as u64;
        let reason = |reason| SessionStatus::Unrecoverable(reason);
        if at == 0 {
            assert_eq!(session.status, reason(UnrecoverableReason::Empty));
            continue;
        }
        if at < init {
            assert_eq!(
                session.status,
                reason(UnrecoverableReason::HeaderIncomplete),
                "{offset}"
            );
            continue;
        }
        if at < first {
            assert_eq!(
                session.status,
                reason(UnrecoverableReason::NoCompleteFragment),
                "{offset}"
            );
            assert_eq!(session.recoverable, None);
            continue;
        }
        let prefix = recording.checkpoint_at(at).unwrap();
        let content = session.recoverable.as_ref().unwrap();
        assert_content(content, &prefix);
        // Every record was synced: everything recovered is confirmed.
        assert_eq!(session.confirmed.as_ref(), Some(content), "{offset}");
        let after = at - prefix.bytes_written;
        if after == 0 {
            assert_eq!(session.status, SessionStatus::Whole, "{offset}");
            assert_eq!(session.stop, Some(StopReason::EndOfFile));
            assert_eq!((&session.problems, session.lost), (&vec![], None));
            continue;
        }
        recoverable += 1;
        assert_eq!(session.status, SessionStatus::Recoverable, "{offset}");
        assert_eq!(session.stop, Some(StopReason::Cut), "{offset}");
        assert_eq!(
            session.problems,
            vec![RecoveryProblem::Truncated { bytes: after }],
            "{offset}"
        );
        // When the cut fragment's moof is whole, its own header says how
        // long it was; otherwise only the bytes are known.
        let fragment = usize::try_from(prefix.fragments).unwrap() + 1;
        let (start, size) = recording.moof(fragment);
        let header_whole = offset >= start + size;
        let next = recording.checkpoints[fragment];
        let expected = if header_whole {
            LostTail {
                bytes_after_prefix: after,
                at_least: Some(between(next.duration, prefix.duration)),
                basis: LostBasis::CutFragmentHeader,
            }
        } else {
            LostTail {
                bytes_after_prefix: after,
                at_least: None,
                basis: LostBasis::Unknown,
            }
        };
        assert_eq!(session.lost, Some(expected), "{offset}");
    }
    assert!(recoverable > 100, "only {recoverable} recoverable cuts");
}

#[test]
fn blank_space_stops_the_walk_and_a_flipped_sample_size_leaves_out_its_fragment() {
    let dir = fresh_dir("blank_and_flipped");
    let recording = clip("blank.mp4", End::Finalized);
    let mut blank = recording.media.clone();
    blank.extend([0_u8; 4096]);
    fs::write(dir.join("blank.mp4"), &blank).unwrap();
    fs::write(dir.join("blank.mp4.orjournal"), &recording.journal).unwrap();

    let flipped_recording = clip("flipped.mp4", End::Finalized);
    let mut flipped = flipped_recording.media.clone();
    let (start, _) = flipped_recording.moof(3);
    // The low byte of the size of the first sample of fragment 3.
    flipped[start + 95] ^= 0x01;
    fs::write(dir.join("flipped.mp4"), &flipped).unwrap();
    fs::write(
        dir.join("flipped.mp4.orjournal"),
        &flipped_recording.journal,
    )
    .unwrap();

    // Cut, with no journal at all.
    let lone_cut = usize::try_from(recording.checkpoints[6].bytes_written).unwrap() + 100;
    fs::write(dir.join("lone.mp4"), &recording.media[..lone_cut]).unwrap();

    let found = scan(&dir);
    let last = *recording.checkpoints.last().unwrap();
    let blank = session(&found, "blank.mp4");
    assert_eq!(blank.status, SessionStatus::Recoverable);
    assert_eq!(blank.stop, Some(StopReason::Unwritten));
    assert_content(blank.recoverable.as_ref().unwrap(), &last);
    assert_eq!(blank.confirmed, blank.recoverable);
    assert_eq!(
        blank.problems,
        vec![RecoveryProblem::Unwritten { bytes: 4096 }]
    );
    assert_eq!(
        blank.lost,
        Some(LostTail {
            bytes_after_prefix: 4096,
            at_least: None,
            basis: LostBasis::Unknown,
        })
    );

    let lone = session(&found, "lone.mp4");
    assert_eq!(lone.status, SessionStatus::Recoverable);
    assert_eq!(lone.journal_finding, JournalFinding::Missing);
    assert_eq!((&lone.journal, &lone.confirmed), (&None, &None));
    assert_content(
        lone.recoverable.as_ref().unwrap(),
        &recording.checkpoints[6],
    );
    assert_eq!(lone.stop, Some(StopReason::Cut));
    assert_eq!(
        lone.problems,
        vec![RecoveryProblem::Truncated { bytes: 100 }]
    );
    assert_eq!(lone.fingerprints.journal, None);

    // Fragment 3 is left out and fragments 4 to 15 are kept (ADR-0073).
    let flipped = session(&found, "flipped.mp4");
    assert_eq!(flipped.status, SessionStatus::Recoverable);
    let recovered = flipped.recoverable.as_ref().unwrap();
    let fragment_three = flipped_recording.checkpoints[3].bytes_written
        - flipped_recording.checkpoints[2].bytes_written;
    assert_eq!(
        (
            recovered.bytes,
            recovered.fragments,
            recovered.samples,
            recovered.duration,
            recovered.left_out
        ),
        (
            flipped_recording.media.len() as u64 - fragment_three,
            14,
            42,
            last.duration,
            Duration::from_millis(100)
        )
    );
    assert_eq!(flipped.stop, Some(StopReason::EndOfFile));
    // The final record says the whole file was synced: the disk lost or
    // changed data after the recording was finished.
    assert_eq!(
        flipped.problems,
        vec![
            RecoveryProblem::LeftOut {
                fragment: 3,
                fragments: 1,
                found: StopReason::Damaged {
                    fragment: 3,
                    defect: Defect::DataLayout
                },
                bytes: fragment_three,
                duration: Duration::from_millis(100),
                resumes_on_keyframe: Some(false),
            },
            RecoveryProblem::JournalAheadOfFile
        ]
    );
    assert_eq!(flipped.confirmed, None);
    // Nothing is lost at the end.
    assert_eq!(flipped.lost, None);
}

#[test]
fn broken_and_newer_journals_are_reported() {
    let dir = fresh_dir("journals");
    let recording = clip("x.mp4", End::Finalized);
    let write = |name: &str, media: &[u8], journal: Vec<u8>| {
        fs::write(dir.join(name), media).unwrap();
        fs::write(dir.join(format!("{name}.orjournal")), journal).unwrap();
    };
    let all = recording.checkpoints.len();

    let mut corrupt = journal_named("corrupt.mp4", &recording, all);
    corrupt[3] ^= 0x01;
    write("corrupt.mp4", &recording.media, corrupt);

    // Cut in fragment 6; the record of fragment 3 is damaged.
    let cut = usize::try_from(recording.checkpoints[5].bytes_written).unwrap() + 50;
    let mut damaged = journal_named("damaged.mp4", &recording, 6);
    let record_start =
        recording.record_ends[3] - recording.record_ends[0] + raw_header(1, "damaged.mp4").len();
    damaged[record_start + 10] ^= 0x01;
    write("damaged.mp4", &recording.media[..cut], damaged);

    write("newer.mp4", &recording.media, raw_header(3, "newer.mp4"));
    write(
        "version0.mp4",
        &recording.media,
        raw_header(0, "version0.mp4"),
    );
    write(
        "elsewhere.mp4",
        &recording.media,
        journal_named("other.mp4", &recording, all),
    );
    write(
        "sneaky.mp4",
        &recording.media,
        journal_named("../sneaky.mp4", &recording, all),
    );

    let found = scan(&dir);
    let last = *recording.checkpoints.last().unwrap();

    for (name, finding, problem) in [
        (
            "corrupt.mp4",
            JournalFinding::Corrupt,
            RecoveryProblem::JournalCorrupt,
        ),
        (
            "version0.mp4",
            JournalFinding::Corrupt,
            RecoveryProblem::JournalCorrupt,
        ),
        (
            "elsewhere.mp4",
            JournalFinding::NamesOtherFile,
            RecoveryProblem::JournalNamesOtherFile,
        ),
        (
            "sneaky.mp4",
            JournalFinding::NamesOtherFile,
            RecoveryProblem::JournalNamesOtherFile,
        ),
    ] {
        let session = session(&found, name);
        assert_eq!(session.journal_finding, finding, "{name}");
        // The file speaks for itself: whole, but nothing is confirmed.
        assert_eq!(session.status, SessionStatus::Whole, "{name}");
        assert_content(session.recoverable.as_ref().unwrap(), &last);
        assert_eq!(session.confirmed, None, "{name}");
        assert_eq!(session.problems, vec![problem], "{name}");
    }

    let damaged = session(&found, "damaged.mp4");
    assert_eq!(
        damaged.journal_finding,
        JournalFinding::Valid {
            finalized: false,
            damaged_record: true
        }
    );
    assert_eq!(damaged.status, SessionStatus::Recoverable);
    let recovered = recording.checkpoints[5];
    let confirmed = recording.checkpoints[2];
    assert_content(damaged.recoverable.as_ref().unwrap(), &recovered);
    assert_content(damaged.confirmed.as_ref().unwrap(), &confirmed);
    assert_eq!(
        damaged.problems,
        vec![
            RecoveryProblem::JournalDamagedRecord,
            RecoveryProblem::Truncated {
                bytes: cut as u64 - recovered.bytes_written
            },
            RecoveryProblem::NotConfirmed {
                duration: between(recovered.duration, confirmed.duration)
            },
        ]
    );

    // A newer journal is left alone, and its recording is not even
    // opened.
    let newer = session(&found, "newer.mp4");
    assert_eq!(newer.status, SessionStatus::NewerVersion { version: 3 });
    assert_eq!(
        newer.journal_finding,
        JournalFinding::NewerVersion { version: 3 }
    );
    assert_eq!(newer.fingerprints.media, None);
    assert!(newer.fingerprints.journal.is_some());
    assert_eq!((&newer.recoverable, &newer.problems), (&None, &vec![]));
}

#[test]
fn a_newer_journal_with_unknown_fields_and_records_is_left_alone() {
    // As a future version might write it: fields added to its header,
    // fields of today's header dropped or renamed, a header record of
    // another type, and records of types this version does not know. The
    // first line's checksum and its `version` are all that is read
    // (ADR-0025).
    let recording = clip("future.mp4", End::Finalized);
    let line = |json: &str| format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes();
    let segment = "{\"type\":\"segment\",\"index\":1,\"bytes\":4096}";
    let headers = [
        (
            "future_journal_added",
            "{\"type\":\"header\",\"version\":3,\"session\":9,\"media\":\"future.mp4\",\
             \"container\":\"fmp4\",\"tracks\":[\"av01\",\"Opus\"]}",
        ),
        (
            "future_journal_dropped",
            "{\"type\":\"header\",\"version\":3,\"media\":\"future.mp4\"}",
        ),
        (
            "future_journal_renamed",
            "{\"type\":\"header\",\"version\":4,\"session_id\":\"9\",\
             \"file\":\"future.mp4\",\"container\":{\"kind\":\"fmp4\"}}",
        ),
        (
            "future_journal_retyped",
            "{\"type\":\"start\",\"version\":3}",
        ),
    ];
    for (test, header) in headers {
        let dir = fresh_dir(test);
        fs::write(dir.join("future.mp4"), &recording.media).unwrap();
        let journal = [line(header), line(segment)].concat();
        fs::write(dir.join("future.mp4.orjournal"), journal).unwrap();

        let found = scan(&dir);
        let future = session(&found, "future.mp4");
        let version = if test == "future_journal_renamed" {
            4
        } else {
            3
        };
        assert_eq!(
            future.status,
            SessionStatus::NewerVersion { version },
            "{test}"
        );
        assert_eq!(
            future.journal_finding,
            JournalFinding::NewerVersion { version },
            "{test}"
        );
        assert_eq!(future.fingerprints.media, None, "{test}");
        assert_eq!(
            (&future.recoverable, &future.problems),
            (&None, &vec![]),
            "{test}"
        );
    }
}

#[test]
fn empty_missing_and_foreign_files() {
    let dir = fresh_dir("empty_missing_foreign");
    let header = |media: &str| JournalHeader {
        session: 1,
        media: media.into(),
        container: "fmp4".into(),
    };
    // Crashed before the first write: a header only.
    fs::write(dir.join("started.mp4"), b"").unwrap();
    fs::write(
        dir.join("started.mp4.orjournal"),
        raw_header(1, "started.mp4"),
    )
    .unwrap();
    // Stopped before the first frame: the mux loop finalizes nothing.
    let mut stopped = Vec::new();
    {
        let mut journal = JournalWriter::new(&mut stopped, &header("stopped.mp4")).unwrap();
        journal.finalize(&MuxSummary::default(), true).unwrap();
    }
    fs::write(dir.join("stopped.mp4"), b"").unwrap();
    fs::write(dir.join("stopped.mp4.orjournal"), stopped).unwrap();
    fs::write(dir.join("alone.mp4"), b"").unwrap();
    fs::write(dir.join("gone.mp4.orjournal"), raw_header(1, "gone.mp4")).unwrap();
    fs::write(dir.join("garbage.mp4"), b"this is not a recording at all").unwrap();

    // A file that is not fragmented: the init segment without its `mvex`.
    let recording = clip("classic.mp4", End::Finalized);
    let init = usize::try_from(recording.init_len()).unwrap();
    let mut classic = recording.media[..init].to_vec();
    let mvex = classic
        .windows(4)
        .position(|window| window == b"mvex")
        .unwrap();
    classic[mvex..mvex + 4].copy_from_slice(b"free");
    fs::write(dir.join("classic.mp4"), &classic).unwrap();
    fs::write(dir.join("journaled.mp4"), &classic).unwrap();
    fs::write(
        dir.join("journaled.mp4.orjournal"),
        raw_header(1, "journaled.mp4"),
    )
    .unwrap();
    fs::write(dir.join("notes.txt"), b"ignored").unwrap();
    fs::write(dir.join("clip.avi"), b"ignored").unwrap();
    fs::write(dir.join("clip.mkv"), b"not Matroska either").unwrap();
    fs::create_dir(dir.join("folder.mp4")).unwrap();

    let found = scan(&dir);
    assert_eq!(
        names(&found),
        [
            "alone.mp4",
            "classic.mp4",
            "clip.mkv",
            "garbage.mp4",
            "gone.mp4",
            "journaled.mp4",
            "started.mp4",
            "stopped.mp4"
        ]
    );
    let status = |name| session(&found, name).status;
    let reason = SessionStatus::Unrecoverable;
    assert_eq!(status("started.mp4"), reason(UnrecoverableReason::Empty));
    assert_eq!(status("stopped.mp4"), SessionStatus::Clean);
    assert_eq!(status("alone.mp4"), reason(UnrecoverableReason::Empty));
    assert_eq!(
        status("gone.mp4"),
        reason(UnrecoverableReason::MediaMissing)
    );
    assert_eq!(session(&found, "gone.mp4").fingerprints.media, None);
    assert_eq!(status("garbage.mp4"), SessionStatus::NotARecording);
    assert_eq!(status("clip.mkv"), SessionStatus::NotARecording);
    assert_eq!(status("classic.mp4"), SessionStatus::NotARecording);
    assert_eq!(
        status("journaled.mp4"),
        reason(UnrecoverableReason::NotFragmented)
    );
}

#[test]
fn recordings_in_progress_are_not_read_and_recent_ones_are_flagged() {
    let dir = fresh_dir("in_progress");
    clip("live.mp4", End::Cancelled).write(&dir, "live.mp4");
    clip("settled.mp4", End::Finalized).write(&dir, "settled.mp4");
    let in_progress = [dir.join("live.mp4")];

    let found = scan_unchanged(&dir, &in_progress, Duration::from_secs(3_600));
    let live = session(&found, "live.mp4");
    assert_eq!(live.status, SessionStatus::InProgress);
    assert_eq!(live.journal_finding, JournalFinding::NotRead);
    assert_eq!(live.fingerprints, Fingerprints::default());
    assert_eq!((&live.recoverable, &live.problems), (&None, &vec![]));
    assert!(!live.recently_modified);

    let settled = session(&found, "settled.mp4");
    assert_eq!(settled.status, SessionStatus::Clean);
    assert!(settled.recently_modified);
    assert_eq!(settled.problems, vec![RecoveryProblem::RecentlyModified]);

    let found = scan_unchanged(&dir, &in_progress, Duration::ZERO);
    assert!(!session(&found, "settled.mp4").recently_modified);
}

#[test]
fn repaired_copies_and_unfinished_repairs_are_linked() {
    let dir = fresh_dir("copies");
    let recording = clip("clip.mp4", End::Finalized);
    let cut = usize::try_from(recording.checkpoints[4].bytes_written).unwrap() + 20;
    fs::write(dir.join("clip.mp4"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mp4.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();
    fs::write(dir.join("clip.recovered.mp4"), &recording.media[..cut - 20]).unwrap();
    fs::write(dir.join("clip.recovered-2.mp4.orpartial"), b"partial").unwrap();
    fs::write(dir.join("clip.recovered-3.mp4"), b"").unwrap();
    fs::write(dir.join("gone.recovered.mp4.orpartial"), b"partial").unwrap();
    fs::write(dir.join("gone.recovered-2.mp4"), b"").unwrap();
    // A copy whose recording is gone is a recording of its own.
    fs::write(dir.join("solo.recovered.mp4"), &recording.media).unwrap();

    let found = scan(&dir);
    assert_eq!(names(&found), ["clip.mp4", "solo.recovered.mp4"]);
    let clip = session(&found, "clip.mp4");
    assert_eq!(clip.status, SessionStatus::Recoverable);
    assert_eq!(clip.outputs, vec![dir.join("clip.recovered.mp4")]);
    assert_eq!(
        clip.leftovers,
        vec![
            dir.join("clip.recovered-2.mp4.orpartial"),
            dir.join("clip.recovered-3.mp4")
        ]
    );
    assert_eq!(
        clip.problems,
        vec![
            RecoveryProblem::Truncated { bytes: 20 },
            RecoveryProblem::InterruptedRepair { files: 2 }
        ]
    );
    assert_eq!(
        found.orphan_leftovers,
        vec![
            dir.join("gone.recovered-2.mp4"),
            dir.join("gone.recovered.mp4.orpartial")
        ]
    );
    assert_eq!(
        session(&found, "solo.recovered.mp4").status,
        SessionStatus::Clean
    );
}

#[test]
fn records_that_were_never_synced_confirm_nothing() {
    let dir = fresh_dir("never_synced");
    let recording = record_with("clip.mp4", 45, 15, End::Cancelled, false);
    let cut = usize::try_from(recording.checkpoints[7].bytes_written).unwrap() + 100;
    fs::write(dir.join("clip.mp4"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mp4.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();

    let found = scan(&dir);
    let clip = session(&found, "clip.mp4");
    assert_eq!(clip.status, SessionStatus::Recoverable);
    assert_eq!(clip.confirmed, None);
    let recovered = recording.checkpoints[7];
    assert_content(clip.recoverable.as_ref().unwrap(), &recovered);
    assert!(clip.problems.contains(&RecoveryProblem::NotConfirmed {
        duration: recovered.duration
    }));
}

#[test]
fn a_directory_that_cannot_be_read_is_an_error_naming_it_only() {
    let dir = fresh_dir("unreadable").join("does-not-exist");
    let error = FileRecovery::default().scan(&dir, &[]).unwrap_err();
    assert_eq!(
        error,
        RecoveryError::DirectoryUnreadable {
            name: "does-not-exist".into(),
            kind: io::ErrorKind::NotFound
        }
    );
    let message = error.to_string();
    assert!(message.contains("\"does-not-exist\""), "{message}");
    assert!(!message.contains("unreadable"), "{message}");
}

/// A recording another program holds open without sharing is reported as
/// unreadable, and the rest of the directory is still scanned.
#[cfg(windows)]
#[test]
fn a_locked_recording_does_not_fail_the_scan() {
    use std::os::windows::fs::OpenOptionsExt;

    use openrecord_recovery::RecoveryConfig;

    let dir = fresh_dir("locked");
    clip("locked.mp4", End::Finalized).write(&dir, "locked.mp4");
    clip("free.mp4", End::Finalized).write(&dir, "free.mp4");
    let before = support::snapshot(&dir);
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dir.join("locked.mp4"))
        .unwrap();
    let found = FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
    .scan(&dir, &[])
    .unwrap();
    drop(lock);
    support::assert_same(&before, &support::snapshot(&dir));

    let locked = session(&found, "locked.mp4");
    assert_eq!(
        locked.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::Unreadable)
    );
    assert!(matches!(
        locked.problems[..],
        [RecoveryProblem::MediaUnreadable { .. }]
    ));
    assert_eq!(session(&found, "free.mp4").status, SessionStatus::Clean);
}

/// The scanned sessions by path relative to `dir`, `/` separated.
fn relative_names(scan: &RecoveryScan, dir: &std::path::Path) -> Vec<String> {
    scan.sessions
        .iter()
        .map(|session| {
            let relative = session.media.strip_prefix(dir).unwrap();
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

/// Recordings in subfolders are found down to the depth limit, in folder
/// order, depth first; a file being recorded in a subfolder is not read;
/// links back up the tree (a junction, and a directory symbolic link when
/// the system allows one) are never followed, so the loops they make do
/// not repeat a recording or run forever; nothing is changed.
#[test]
fn subfolders_are_scanned_to_the_depth_limit_without_following_links() {
    use openrecord_recovery::RecoveryConfig;
    use support::{folder_link, snapshot_tree, FolderLink};

    let dir = fresh_dir("tree");
    let deep = ["a", "a/b", "a/b/c", "a/b/c/d"];
    for folder in deep {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    fs::create_dir_all(dir.join("z")).unwrap();
    clip("top.mp4", End::Finalized).write(&dir, "top.mp4");
    clip("one.mp4", End::Cancelled).write(&dir.join("a"), "one.mp4");
    clip("live.mp4", End::Cancelled).write(&dir.join("a"), "live.mp4");
    clip("two.mp4", End::Finalized).write(&dir.join("a/b"), "two.mp4");
    clip("three.mp4", End::Finalized).write(&dir.join("a/b/c"), "three.mp4");
    clip("four.mp4", End::Finalized).write(&dir.join("a/b/c/d"), "four.mp4");
    clip("zed.mp4", End::Finalized).write(&dir.join("z"), "zed.mp4");

    // Loops: from deep inside back to the top, and from a/ to a/b.
    let mut made = Vec::new();
    for (target, link, junction) in [
        (dir.clone(), dir.join("a/b/c/up-junction"), true),
        (dir.join("a/b"), dir.join("a/again-junction"), true),
        (dir.clone(), dir.join("a/b/up-symlink"), false),
    ] {
        if let Some(kind) = folder_link(&target, &link, junction) {
            made.push(kind);
        }
    }
    println!("folder links made: {made:?}");
    if cfg!(windows) {
        assert!(
            made.contains(&FolderLink::Junction),
            "a junction needs no privilege on Windows"
        );
    }

    let before = snapshot_tree(&dir);
    let scan_with = |max_depth, max_folders| {
        FileRecovery::new(RecoveryConfig {
            recent_window: Duration::ZERO,
            max_depth,
            max_folders,
            ..RecoveryConfig::default()
        })
        .scan(&dir, &[dir.join("a").join("LIVE.mp4")])
        .unwrap()
    };
    let found = scan_with(3, 1_000);
    assert_eq!(
        relative_names(&found, &dir),
        [
            "top.mp4",
            "a/live.mp4",
            "a/one.mp4",
            "a/b/two.mp4",
            "a/b/c/three.mp4",
            "z/zed.mp4"
        ]
    );
    assert_eq!(found.unreadable_folders, Vec::<PathBuf>::new());
    assert_eq!(
        session(&found, "live.mp4").status,
        SessionStatus::InProgress
    );
    assert_eq!(
        session(&found, "live.mp4").fingerprints,
        Fingerprints::default()
    );
    assert_eq!(session(&found, "one.mp4").status, SessionStatus::Whole);
    assert_eq!(session(&found, "three.mp4").status, SessionStatus::Clean);
    // The same file name in the top folder is not the one being recorded.
    assert_eq!(relative_names(&scan_with(0, 1_000), &dir), ["top.mp4"]);
    assert_eq!(
        relative_names(&scan_with(9, 1_000), &dir),
        [
            "top.mp4",
            "a/live.mp4",
            "a/one.mp4",
            "a/b/two.mp4",
            "a/b/c/three.mp4",
            "a/b/c/d/four.mp4",
            "z/zed.mp4"
        ]
    );
    // At most two folders: the top one and `a`.
    assert_eq!(
        relative_names(&scan_with(9, 2), &dir),
        ["top.mp4", "a/live.mp4", "a/one.mp4"]
    );
    support::assert_same(&before, &snapshot_tree(&dir));
}
