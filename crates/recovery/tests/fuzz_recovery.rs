//! Malformed and randomized input for crash recovery
//! (`docs/security/fuzzing.md`): the journal reader, and the scan,
//! repair and validation of recordings whose bytes or journal were
//! damaged at random.
//!
//! The seeds are real recordings made by the real writers with the real
//! journal writer (`support`): a fragmented MP4 recording, one with two
//! audio tracks, a Matroska recording, and the journals of earlier
//! versions kept as fixtures. Journal records carry a CRC-32, so random
//! bytes rarely get past it: the journal cases also change the JSON of a
//! record and write its checksum again, to reach what reads the record.
//!
//! Each input must give a value or an error, without a panic, a hang or
//! holding more memory than a cap, and a scan must not change the folder.

mod support;

#[path = "../../../tests/fuzz/alloc.rs"]
mod alloc;
#[path = "../../../tests/fuzz/harness.rs"]
mod harness;
#[path = "../../../tests/fuzz/json.rs"]
mod json;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::{Container, MuxingPort};
use openrecord_application::ports::recovery::{RecoveryPort, RepairExtent};
use openrecord_muxing::Muxer;
use openrecord_recovery::{crc32, read_journal, FileRecovery, RecoveryConfig};
use support::{assert_same, fresh_dir, packet_for_tests, record, record_multitrack, snapshot, End};

use harness::Rng;

#[global_allocator]
static ALLOCATOR: alloc::Counting = alloc::Counting;

/// Random journals checked unless `OPENRECORD_FUZZ_ITERATIONS` says
/// otherwise.
const JOURNAL_ITERATIONS: usize = 3000;

/// Random recordings scanned, repaired and validated: each case writes
/// files, so fewer.
const FILE_ITERATIONS: usize = 150;

/// Most bytes the journal reader may hold for a journal of `len` bytes.
fn journal_cap(len: usize) -> usize {
    8 * len + (1 << 20)
}

/// Most bytes a scan, repair and validation may hold at once: the
/// adapter reads at most its caps of an index and a copy buffer, never a
/// whole recording.
const FILE_CAP: usize = 64 << 20;

fn fixture(name: &str) -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/upgrade")
            .join(name),
    )
    .unwrap()
}

fn journals() -> Vec<Vec<u8>> {
    vec![
        record("a.mp4", 30, 10, End::Finalized).journal,
        record("b.mp4", 30, 10, End::Cancelled).journal,
        record_multitrack("c.mp4", 30, 10, 2, End::Finalized)
            .recording
            .journal,
        fixture("journal-v1/interrupted.mp4.orjournal"),
        fixture("journal-v2/interrupted.mp4.orjournal"),
    ]
}

/// `journal` with the JSON of one record changed and its checksum
/// written again, so the reader gets past the checksum.
fn mutate_record(rng: &mut Rng, journal: &[u8]) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = journal
        .split_inclusive(|&byte| byte == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    let at = rng.below(lines.len());
    let line = &lines[at];
    // `<json> <crc as 8 hex digits>\n`
    let Some(json_end) = line.len().checked_sub(10) else {
        return harness::mutate(rng, journal);
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&line[..json_end]) else {
        return harness::mutate(rng, journal);
    };
    let changed = json::mutate(rng, &value);
    let mut new_line = changed.clone();
    new_line.extend_from_slice(format!(" {:08x}\n", crc32(&changed)).as_bytes());
    lines[at] = new_line;
    lines.concat()
}

#[test]
fn fuzz_the_journal_reader() {
    let seeds = journals();
    assert!(read_journal(&seeds[0]).is_ok());
    harness::check_with(
        "journal",
        seeds,
        harness::MAX_TRUNCATIONS,
        JOURNAL_ITERATIONS,
        |rng, journal| {
            if rng.chance(50) {
                mutate_record(rng, journal)
            } else {
                harness::mutate(rng, journal)
            }
        },
        |input| {
            alloc::bounded("read_journal", journal_cap(input.len()), || {
                let _ = read_journal(input);
            });
        },
    );
}

/// A Matroska recording of 60 frames written by the muxer, and a journal
/// with only its header: the scanner reads it from its elements.
fn matroska() -> (Vec<u8>, Vec<u8>) {
    let dir = fresh_dir("fuzz-matroska-seed");
    let path = dir.join("seed.mkv");
    let mut writer = Muxer::default()
        .open(
            Container::Mkv,
            vec![openrecord_application::ports::muxing::TrackConfig::Video(
                support::track_for_tests(),
            )],
            Box::new(fs::File::create(&path).unwrap()),
        )
        .unwrap();
    for index in 0..60 {
        writer
            .write_packet(0, &packet_for_tests(index, index % 20 == 0))
            .unwrap();
    }
    writer.finish().unwrap();
    let media = fs::read(&path).unwrap();
    let json = "{\"type\":\"header\",\"version\":2,\"session\":9,\"media\":\"r.mkv\",\
                \"container\":\"mkv\"}";
    let journal = format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes();
    (media, journal)
}

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

/// Scan `dir` (which must not change), then repair every session that
/// can be repaired, validate the copy and remove it.
fn scan_repair_validate(dir: &Path) {
    let recovery = recovery();
    let before = snapshot(dir);
    let Ok(scan) = recovery.scan(dir, &[]) else {
        return;
    };
    assert_same(&before, &snapshot(dir));
    let (_canceller, token) = cancellation_pair();
    for session in &scan.sessions {
        if !session.status.is_repairable() {
            continue;
        }
        for extent in [RepairExtent::AllComplete, RepairExtent::ConfirmedOnly] {
            if let Ok(output) = recovery.repair(session, extent, &token) {
                let _ = recovery.validate(session, &output.output, &token);
                fs::remove_file(&output.output).unwrap();
            }
        }
    }
}

/// One folder of the scan check: the recording named `media` and its
/// journal, the case's bytes in place of one of them.
fn check_files(name: &'static str, media: &'static str, seeds: (Vec<u8>, Vec<u8>)) {
    let dir: PathBuf = fresh_dir(name);
    let (seed_media, seed_journal) = seeds;
    let journal_name = format!("{media}.orjournal");
    // Each input is the recording's bytes and its journal's, joined; the
    // first four bytes say where the journal starts.
    let joined = |media: &[u8], journal: &[u8]| {
        let mut out = u32::try_from(media.len()).unwrap().to_le_bytes().to_vec();
        out.extend_from_slice(media);
        out.extend_from_slice(journal);
        out
    };
    let seed = joined(&seed_media, &seed_journal);
    let mut rng = Rng::new(harness::seed_for(name));
    let total = 1 + harness::iterations(FILE_ITERATIONS);
    harness::run(
        name,
        total,
        move |case| {
            if case == 0 {
                return seed.clone();
            }
            match rng.below(4) {
                0 => joined(&seed_media, &mutate_record(&mut rng, &seed_journal)),
                1 => {
                    let cut = rng.below(seed_media.len());
                    joined(&seed_media[..cut], &seed_journal)
                }
                _ => joined(&harness::mutate(&mut rng, &seed_media), &seed_journal),
            }
        },
        move |input| {
            let split = u32::from_le_bytes(input[..4].try_into().unwrap()) as usize;
            let (media_bytes, journal_bytes) = input[4..].split_at(split);
            fs::write(dir.join(media), media_bytes).unwrap();
            fs::write(dir.join(&journal_name), journal_bytes).unwrap();
            alloc::bounded("scan, repair and validate", FILE_CAP, || {
                scan_repair_validate(&dir);
            });
        },
    );
}

#[test]
fn fuzz_the_scan_repair_and_validation_of_fragmented_mp4() {
    let recording = record("r.mp4", 45, 15, End::Cancelled);
    check_files("fmp4 files", "r.mp4", (recording.media, recording.journal));
}

#[test]
fn fuzz_the_scan_repair_and_validation_of_multitrack_mp4() {
    let recording = record_multitrack("r.mp4", 30, 10, 2, End::Finalized).recording;
    check_files(
        "multitrack files",
        "r.mp4",
        (recording.media, recording.journal),
    );
}

#[test]
fn fuzz_the_scan_repair_and_validation_of_matroska() {
    check_files("matroska files", "r.mkv", matroska());
}

/// The first track run of a recording set to announce 2^32 - 1 samples
/// without per-sample fields (the input that made the muxing crate's
/// remux planner allocate gigabytes): the scan, repair and validation
/// must refuse or read it without holding more than 16 MiB.
#[test]
fn a_track_run_announcing_2_32_samples_is_bounded_in_recovery() {
    let recording = record("r.mp4", 45, 15, End::Cancelled);
    let mut media = recording.media;
    let trun = media
        .windows(4)
        .position(|window| window == b"trun")
        .unwrap();
    media[trun + 4..trun + 8].fill(0);
    media[trun + 8..trun + 12].copy_from_slice(&u32::MAX.to_be_bytes());
    let dir = fresh_dir("lying-track-run");
    fs::write(dir.join("r.mp4"), &media).unwrap();
    fs::write(dir.join("r.mp4.orjournal"), &recording.journal).unwrap();
    alloc::bounded("recovery of a lying track run", 16 << 20, || {
        scan_repair_validate(&dir);
    });
}
