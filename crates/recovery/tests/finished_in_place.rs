//! Recordings chosen as classic MP4 or MOV (ADR-0264): written as
//! fragmented MP4 under a journal that names the classic container, and
//! finished in place at their stop by `openrecord_muxing::finish_in_place`.
//!
//! - Interrupted while it records, such a recording is the fragmented MP4
//!   it was: the scan finds it recoverable, the repair copies its complete
//!   fragments to `<stem>.recovered.<ext>`, the copy validates, and the
//!   copy then finishes in place as the classic file the user chose.
//! - Finished, it is a whole classic file: the scan finds nothing to do.
//! - Interrupted during its finish, after the classic `moov` was appended
//!   and before the head was written, every fragment is still recoverable,
//!   and the finish, run again, completes it.
//!
//! With ffprobe on `PATH`, the finished copies are read back: streams and
//! packets as the repair kept them. Without it, those checks print
//! `SKIPPED` (the samples are synthetic and never decoded).

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{LibraryState, RecordingLibrary};
use openrecord_application::ports::recovery::{
    RecoveryPort, RecoveryScan, RepairExtent, SessionScan, SessionStatus,
};
use openrecord_muxing::{finish_in_place, ClassicFlavor};
use openrecord_recovery::{crc32, FileRecordingLibrary, FileRecovery, RecoveryConfig};
use support::{fresh_dir, record_multitrack, End, MultitrackRecording};

/// 45 frames (1.5 s), a keyframe every 15, fragments of 100 ms, two AAC
/// tracks.
fn clip(name: &str, end: End) -> MultitrackRecording {
    record_multitrack(name, 45, 15, 2, end)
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

/// The flavor and journal name of the classic container of `name`.
fn classic_of(name: &str) -> (ClassicFlavor, &'static str) {
    if Path::new(name).extension().is_some_and(|ext| ext == "mov") {
        (ClassicFlavor::QuickTime, "mov")
    } else {
        (ClassicFlavor::Mp4, "mp4")
    }
}

/// `journal` with its header record naming `container` instead of
/// fragmented MP4, as the launcher writes it for a recording finished in
/// place.
fn journal_naming(journal: &[u8], media: &str, container: &str) -> Vec<u8> {
    let header_end = journal.iter().position(|&byte| byte == b'\n').unwrap() + 1;
    let json = format!(
        "{{\"type\":\"header\",\"version\":2,\"session\":7,\"media\":\"{media}\",\
         \"container\":\"{container}\"}}"
    );
    let header = format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes();
    [&header[..], &journal[header_end..]].concat()
}

/// Write `recording`, cut at `cut` bytes, as `name` in `dir`, with the
/// journal a crash there leaves (the whole journal when nothing is cut),
/// its header naming the classic container.
fn write_cut(dir: &Path, name: &str, recording: &MultitrackRecording, cut: usize) {
    let recording = &recording.recording;
    let (_, container) = classic_of(name);
    fs::write(dir.join(name), &recording.media[..cut]).unwrap();
    let journal = if cut == recording.media.len() {
        recording.journal.clone()
    } else {
        recording.journal_at(cut as u64)
    };
    fs::write(
        dir.join(format!("{name}.orjournal")),
        journal_naming(&journal, name, container),
    )
    .unwrap();
}

/// The top-level boxes of `data`.
fn top_level(data: &[u8]) -> Vec<[u8; 4]> {
    let mut kinds = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let size = match u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) {
            1 => usize::try_from(u64::from_be_bytes(
                data[at + 8..at + 16].try_into().unwrap(),
            ))
            .unwrap(),
            size => usize::try_from(size).unwrap(),
        };
        kinds.push(data[at + 4..at + 8].try_into().unwrap());
        at += size;
    }
    kinds
}

/// Packets ffprobe counts in each stream of the file at `path`, or `None`
/// without ffprobe.
fn ffprobe_packets(path: &Path) -> Option<Vec<u64>> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "fatal",
            "-count_packets",
            "-show_entries",
            "stream=nb_read_packets",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output();
    let Ok(output) = output else {
        println!("SKIPPED: ffprobe is not on PATH");
        return None;
    };
    // The synthetic AV1 does not decode: ffprobe's AV1 parser reports its
    // sequence headers, so only its exit status is checked.
    assert!(
        output.status.success(),
        "ffprobe: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| line.trim().parse().unwrap())
            .collect(),
    )
}

#[test]
fn an_interrupted_mp4_or_mov_recording_is_repaired_and_its_copy_finishes() {
    for name in ["clip.mp4", "clip.mov"] {
        let dir = fresh_dir(&format!("finished-in-place-cut-{name}"));
        let recording = clip(name, End::Cancelled);
        // A crash in the middle of the sixth fragment.
        let (start, size) = recording.recording.moof(6);
        write_cut(&dir, name, &recording, start + size + 40);
        let recovery = recovery();
        let scan = recovery.scan(&dir, &[]).unwrap();
        let found = session(&scan, name);
        assert_eq!(found.status, SessionStatus::Recoverable, "{name}");
        let kept = found.recoverable.clone().unwrap();
        assert_eq!(kept.fragments, 5, "{name}");

        let (_canceller, cancel) = cancellation_pair();
        let output = recovery
            .repair(found, RepairExtent::AllComplete, &cancel)
            .unwrap();
        let expected_name = name.replace("clip", "clip.recovered");
        assert_eq!(
            output.output.file_name().unwrap().to_str().unwrap(),
            expected_name
        );
        let validation = recovery.validate(found, &output.output, &cancel).unwrap();
        assert!(validation.passed, "{name}: {:?}", validation.mismatches);

        // The copy is the fragmented MP4 the recording was; it finishes
        // as the classic file the user chose.
        let (flavor, _) = classic_of(name);
        let copied = fs::read(&output.output).unwrap();
        let done = finish_in_place(&output.output, flavor).unwrap();
        assert!(!done.already);
        assert_eq!(done.movie_at, copied.len() as u64);
        let finished = fs::read(&output.output).unwrap();
        assert_eq!(top_level(&finished), [*b"ftyp", *b"mdat", *b"moov"]);
        let brand: &[u8; 4] = if flavor == ClassicFlavor::QuickTime {
            b"qt  "
        } else {
            b"isom"
        };
        assert_eq!(&finished[8..12], brand);
        if let Some(packets) = ffprobe_packets(&output.output) {
            // The video, then both AAC tracks, as the repair kept them.
            assert_eq!(packets.len(), 3, "{name}");
            assert_eq!(packets.iter().sum::<u64>(), kept.samples, "{name}");
        }
    }
}

#[test]
fn a_recording_finished_in_place_is_whole_and_needs_nothing() {
    for name in ["take.mp4", "take.mov"] {
        let dir = fresh_dir(&format!("finished-in-place-whole-{name}"));
        let recording = clip(name, End::Finalized);
        let media = &recording.recording.media;
        write_cut(&dir, name, &recording, media.len());
        let (flavor, _) = classic_of(name);
        finish_in_place(&dir.join(name), flavor).unwrap();
        let scan = recovery().scan(&dir, &[]).unwrap();
        let found = session(&scan, name);
        assert_eq!(found.status, SessionStatus::Clean, "{name}: {found:?}");
        assert!(found.problems.is_empty(), "{name}: {:?}", found.problems);
        // The library lists it complete, in its classic container.
        let library = FileRecordingLibrary::new(recovery())
            .list(&dir, &[])
            .unwrap();
        let entry = library
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap();
        assert_eq!(entry.state, LibraryState::Complete, "{name}");
        let container = if flavor == ClassicFlavor::QuickTime {
            Container::Mov
        } else {
            Container::Mp4
        };
        assert_eq!(entry.container, Some(container), "{name}");
        assert_eq!(
            entry.bytes,
            Some(fs::metadata(dir.join(name)).unwrap().len())
        );
    }
}

#[test]
fn a_finish_cut_before_its_head_keeps_every_fragment_and_completes_when_run_again() {
    let name = "late.mov";
    let dir = fresh_dir("finished-in-place-cut-finish");
    let recording = clip(name, End::Finalized);
    let media = recording.recording.media.clone();
    write_cut(&dir, name, &recording, media.len());
    // The whole finish, to know the moov it appends.
    let path = dir.join(name);
    finish_in_place(&path, ClassicFlavor::QuickTime).unwrap();
    let whole = fs::read(&path).unwrap();
    // The moov appended, the head and the brands not written yet.
    fs::write(&path, [&media[..], &whole[media.len()..]].concat()).unwrap();

    let recovery = recovery();
    let scan = recovery.scan(&dir, &[]).unwrap();
    let found = session(&scan, name);
    assert_eq!(found.status, SessionStatus::Recoverable, "{found:?}");
    assert_eq!(
        found.recoverable.as_ref().unwrap().samples,
        recording.packets.iter().sum::<u64>(),
        "every fragment is kept"
    );

    let done = finish_in_place(&path, ClassicFlavor::QuickTime).unwrap();
    assert!(!done.already);
    assert_eq!(fs::read(&path).unwrap(), whole);
    let scan = recovery.scan(&dir, &[]).unwrap();
    assert_eq!(session(&scan, name).status, SessionStatus::Clean);
}
