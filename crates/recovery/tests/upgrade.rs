//! Recovery journals of every format version, as the build of each
//! version wrote them, read and acted on by today's code (TASK.md section
//! 14, ADR-0216).
//!
//! `tests/fixtures/upgrade/journal-v<N>` holds, for each version, what the
//! code of the commit that introduced it wrote (from a `git archive` of
//! that commit, with a test added for the run, never a checkout):
//!
//! - `finished.orjournal`: the journal of that commit's own tests, a
//!   header, three checkpoints (the second not durable) and a final
//!   record; version 1 at `37d0864d`, the last commit writing it, and
//!   version 2 at `bd8d801b`, which introduced it.
//! - `interrupted.mp4` and its journal: a fragmented MP4 of that commit's
//!   `testing::record` (45 synthetic AV1 frames, a fragment every 100 ms),
//!   cut half way through its eleventh fragment, with a journal of ten
//!   checkpoints and no final record, as a process that stopped. Version
//!   2 journals carry a checksum per fragment; version 1 journals carry
//!   none.
//!
//! These files are never edited; a new journal version adds a folder.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::recovery::{RecoveryPort, RepairExtent, SessionStatus};
use openrecord_recovery::{
    crc32, read_journal, FileRecovery, RecoveryConfig, JOURNAL_VERSION, OLDEST_JOURNAL_VERSION,
};

/// One version's files.
struct Journals {
    version: u32,
    finished: &'static [u8],
    interrupted_media: &'static [u8],
    interrupted_journal: &'static [u8],
}

macro_rules! journals {
    ($version:literal) => {
        Journals {
            version: $version,
            finished: include_bytes!(concat!(
                "fixtures/upgrade/journal-v",
                $version,
                "/finished.orjournal"
            )),
            interrupted_media: include_bytes!(concat!(
                "fixtures/upgrade/journal-v",
                $version,
                "/interrupted.mp4"
            )),
            interrupted_journal: include_bytes!(concat!(
                "fixtures/upgrade/journal-v",
                $version,
                "/interrupted.mp4.orjournal"
            )),
        }
    };
}

const VERSIONS: [Journals; 2] = [journals!(1), journals!(2)];

#[test]
fn every_journal_version_has_fixtures() {
    for version in OLDEST_JOURNAL_VERSION..=JOURNAL_VERSION {
        assert!(
            VERSIONS.iter().any(|journals| journals.version == version),
            "journal version {version} is read by today's code but has no fixture; add \
             tests/fixtures/upgrade/journal-v{version} as this file's documentation says"
        );
    }
}

#[test]
fn a_finished_journal_of_every_version_reads_as_it_was_written() {
    for journals in &VERSIONS {
        let what = format!("version {} finished journal", journals.version);
        let state =
            read_journal(journals.finished).unwrap_or_else(|error| panic!("{what}: {error}"));
        assert_eq!(state.version, journals.version, "{what}");
        assert_eq!(state.header.session, 7, "{what}");
        assert_eq!(state.header.media, "clip one.mp4", "{what}");
        assert_eq!(state.header.container, "fmp4", "{what}");
        let last = state.last_checkpoint.expect("a checkpoint");
        assert_eq!(last.committed.fragments, 3, "{what}");
        assert!(!last.keyframe_aligned, "{what}");
        let durable = state.last_durable_checkpoint.expect("a durable checkpoint");
        assert_eq!(durable.committed.bytes_written, 2_500, "{what}");
        assert_eq!(durable.committed.duration, Duration::from_secs(3), "{what}");
        let finalized = state.finalized.expect("a final record");
        assert_eq!(finalized.committed.samples, 90, "{what}");
        assert!(finalized.durable, "{what}");
        assert_eq!(state.valid_len, journals.finished.len() as u64, "{what}");
        assert_eq!(state.trailing_bytes, 0, "{what}");
        assert!(state.checksums.is_empty(), "{what}: no recording was read");
    }
}

#[test]
fn an_interrupted_recording_of_every_version_is_found_and_repaired() {
    for journals in &VERSIONS {
        let what = format!("version {} interrupted recording", journals.version);
        let state = read_journal(journals.interrupted_journal)
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        assert_eq!(state.version, journals.version, "{what}");
        assert_eq!(state.header.media, "interrupted.mp4", "{what}");
        assert!(state.finalized.is_none(), "{what}");
        let last = state.last_durable_checkpoint.expect("a durable checkpoint");
        assert_eq!(last.committed.fragments, 9, "{what}");
        // Version 2 journals vouch for each fragment with its checksum,
        // and today's reader finds the same bytes in the recording.
        if journals.version >= 2 {
            assert_eq!(state.checksums.len(), 9, "{what}");
            for checksum in &state.checksums {
                let start = usize::try_from(checksum.start).unwrap();
                let end = usize::try_from(checksum.end).unwrap();
                assert_eq!(
                    crc32(&journals.interrupted_media[start..end]),
                    checksum.crc32,
                    "{what}: fragment {}",
                    checksum.fragment
                );
            }
        } else {
            assert!(state.checksums.is_empty(), "{what}");
        }

        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("recovery-upgrade")
            .join(format!("v{}", journals.version));
        if dir.exists() {
            fs::remove_dir_all(&dir).unwrap();
        }
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("interrupted.mp4"), journals.interrupted_media).unwrap();
        fs::write(
            dir.join("interrupted.mp4.orjournal"),
            journals.interrupted_journal,
        )
        .unwrap();
        let recovery = FileRecovery::new(RecoveryConfig {
            recent_window: Duration::ZERO,
            ..RecoveryConfig::default()
        });
        let scan = recovery.scan(&dir, &[]).unwrap();
        let session = scan
            .sessions
            .iter()
            .find(|session| session.media_name() == "interrupted.mp4")
            .unwrap_or_else(|| panic!("{what}: not found"));
        assert_eq!(session.status, SessionStatus::Recoverable, "{what}");
        let recoverable = session.recoverable.clone().expect("something to recover");
        assert_eq!(recoverable.fragments, 9, "{what}");
        assert_eq!(recoverable.bytes, last.committed.bytes_written, "{what}");

        let (_canceller, cancel) = cancellation_pair();
        let output = recovery
            .repair(session, RepairExtent::AllComplete, &cancel)
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        let copy = fs::read(&output.output).unwrap();
        let kept = usize::try_from(recoverable.bytes).unwrap();
        assert!(
            copy == journals.interrupted_media[..kept],
            "{what}: the copy is the recording up to its last whole fragment"
        );
        // The original is left as it was.
        assert!(fs::read(dir.join("interrupted.mp4")).unwrap() == journals.interrupted_media);
        fs::remove_dir_all(&dir).unwrap();
    }
}
