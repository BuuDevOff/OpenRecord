//! Scan, repair and validation of Matroska recordings and classic MP4 and
//! MOV files on disk (ADR-0073).
//!
//! A Matroska recording is written by the real `MatroskaWriter` of
//! `openrecord-muxing` with a `mkv` journal, replaying the mux loop: a
//! checkpoint each time a cluster closes. Its sink can rewrite, as a file
//! can, or not, as a pipe: then every cluster keeps its unknown size. The
//! video is synthetic AV1 and the audio AAC-shaped bytes; nothing here
//! decodes (the workspace's `recovery_matroska` test does).

mod support;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, MuxSummary, SyncWrite, TrackConfig,
};
use openrecord_application::ports::recovery::{
    RecoveryJournal, RecoveryPort, RecoveryScan, RepairExtent, SessionScan, SessionStatus,
    UnrecoverableReason,
};
use openrecord_media_core::Timestamp;
use openrecord_muxing::{ClassicFlavor, ClassicMp4Writer, MatroskaFlavor, MatroskaWriter};
use openrecord_recovery::{FileRecovery, JournalHeader, JournalWriter, RecoveryConfig};
use support::{assert_same, fresh_dir, packet_for_tests, snapshot, track_for_tests};

/// A sink the test reads while the writer holds it.
#[derive(Debug, Clone)]
struct Shared {
    bytes: Arc<Mutex<Vec<u8>>>,
    rewrite: bool,
}

impl Shared {
    fn new(rewrite: bool) -> Self {
        Self {
            bytes: Arc::default(),
            rewrite,
        }
    }

    fn snapshot(&self) -> Vec<u8> {
        self.bytes.lock().unwrap().clone()
    }
}

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Shared {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    fn can_rewrite(&self) -> bool {
        self.rewrite
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.bytes.lock().unwrap().rewrite_behind(distance, bytes)
    }
}

/// A recording and its journal, in memory.
struct Recording {
    /// The finished file.
    media: Vec<u8>,
    journal: Vec<u8>,
    /// The end of each closed cluster, as its checkpoint says.
    checkpoints: Vec<MuxSummary>,
    /// Where each journal record ends, the header first.
    record_ends: Vec<usize>,
}

impl Recording {
    /// The journal a crash at `offset` leaves: the header and the
    /// checkpoints the file already holds.
    fn journal_at(&self, offset: u64) -> Vec<u8> {
        let kept = self
            .checkpoints
            .iter()
            .filter(|checkpoint| checkpoint.bytes_written <= offset)
            .count();
        self.journal[..self.record_ends[kept]].to_vec()
    }
}

fn audio_track() -> TrackConfig {
    TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
        priming_samples: 1024,
        frame_samples: 1024,
        name: "Mic".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 128_000,
        max_bitrate: 128_000,
    })
}

fn audio_packet(index: i64) -> EncodedPacket {
    let at = Timestamp::new(1024 * index - 1024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![0x21, u8::try_from(index % 256).unwrap(), 0x5A, 0x5A]),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

/// 60 frames at 30 fps, a keyframe every 20, with 1024-sample audio
/// packets, in clusters of at most 250 ms; finished and finalized.
fn record(name: &str, rewrite: bool) -> Recording {
    let sink = Shared::new(rewrite);
    let tracks = vec![TrackConfig::Video(track_for_tests()), audio_track()];
    let mut writer = MatroskaWriter::new(
        sink.clone(),
        MatroskaFlavor::Matroska,
        tracks,
        Duration::from_millis(250),
    )
    .unwrap();
    let header = JournalHeader {
        session: 9,
        media: name.into(),
        container: "mkv".into(),
    };
    let mut journal = Vec::new();
    let mut checkpoints = Vec::new();
    {
        let mut journal_writer = JournalWriter::new(&mut journal, &header).unwrap();
        let mut packets: Vec<(usize, EncodedPacket)> = (0..60)
            .map(|index| (0, packet_for_tests(index, index % 20 == 0)))
            .chain((0..95).map(|index| (1, audio_packet(index))))
            .collect();
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
        let mut checkpointed = 0;
        let mut advance = |writer: &dyn ContainerWriter, journal: &mut dyn RecoveryJournal| {
            let checkpoint = writer.checkpoint();
            if checkpoint.committed.bytes_written > checkpointed {
                checkpointed = checkpoint.committed.bytes_written;
                journal.checkpoint(&checkpoint, true).unwrap();
                checkpoints.push(checkpoint.committed);
            }
        };
        for (track, packet) in &packets {
            writer.write_packet(*track, packet).unwrap();
            advance(&writer, &mut journal_writer);
        }
        let summary = writer.finish().unwrap();
        advance(&writer, &mut journal_writer);
        journal_writer.finalize(&summary, true).unwrap();
    }
    let mut record_ends = Vec::new();
    let mut at = 0;
    for line in journal.split_inclusive(|&byte| byte == b'\n') {
        at += line.len();
        record_ends.push(at);
    }
    Recording {
        media: sink.snapshot(),
        journal,
        checkpoints,
        record_ends,
    }
}

fn recovery() -> FileRecovery {
    FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    })
}

fn scan(recovery: &FileRecovery, dir: &Path) -> RecoveryScan {
    let before = snapshot(dir);
    let scan = recovery.scan(dir, &[]).unwrap();
    assert_same(&before, &snapshot(dir));
    scan
}

fn session(scan: &RecoveryScan, name: &str) -> SessionScan {
    scan.sessions
        .iter()
        .find(|session| session.media_name() == name)
        .unwrap_or_else(|| panic!("no session {name}"))
        .clone()
}

/// Cut `recording` at `cut`, with the journal a crash there leaves, then
/// scan, repair and validate it. The copy's bytes, and what it holds.
fn recover_cut(recovery: &FileRecovery, dir: &Path, recording: &Recording, cut: usize) -> Vec<u8> {
    for entry in fs::read_dir(dir).unwrap() {
        fs::remove_file(entry.unwrap().path()).unwrap();
    }
    fs::write(dir.join("clip.mkv"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mkv.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();
    let found = session(&scan(recovery, dir), "clip.mkv");
    let closed = recording
        .checkpoints
        .iter()
        .rev()
        .find(|checkpoint| checkpoint.bytes_written <= cut as u64)
        .unwrap();
    // Cut on a closed cluster, nothing is lost: the file is whole but
    // for its index, and still copied.
    let expected = if closed.bytes_written == cut as u64 {
        SessionStatus::Whole
    } else {
        SessionStatus::Recoverable
    };
    assert_eq!(found.status, expected, "cut {cut}");
    let recoverable = found.recoverable.clone().unwrap();
    assert_eq!(
        (
            recoverable.bytes,
            recoverable.fragments,
            recoverable.samples
        ),
        (closed.bytes_written, closed.fragments, closed.samples),
        "cut {cut}"
    );
    let (_canceller, cancel) = cancellation_pair();
    let output = recovery
        .repair(&found, RepairExtent::AllComplete, &cancel)
        .unwrap_or_else(|error| panic!("cut {cut}: {error}"));
    let validation = recovery.validate(&found, &output.output, &cancel).unwrap();
    assert!(validation.passed, "cut {cut}: {validation}");
    assert!(validation.complete, "cut {cut}");
    assert_eq!(validation.found.as_ref(), Some(&recoverable), "cut {cut}");
    fs::read(&output.output).unwrap()
}

#[test]
fn cut_recordings_are_repaired_and_validated_at_every_cluster_and_inside_blocks() {
    let recovery = recovery();
    for rewrite in [true, false] {
        let recording = record("clip.mkv", rewrite);
        let dir = fresh_dir(if rewrite {
            "mkv_cuts_file"
        } else {
            "mkv_cuts_pipe"
        });
        let mut copies = 0;
        // Every closed cluster but the last (its cut is the finished
        // file's clusters without Cues), and 1, 7 and 40 bytes past it:
        // in the next cluster's header, in its first block's header and in
        // its blocks.
        for checkpoint in &recording.checkpoints[..recording.checkpoints.len() - 1] {
            let at = usize::try_from(checkpoint.bytes_written).unwrap();
            for cut in [at, at + 1, at + 7, at + 40] {
                let copy = recover_cut(&recovery, &dir, &recording, cut);
                assert!(copy.len() > at, "cut {cut}: the copy has Cues");
                copies += 1;
            }
        }
        println!(
            "{}: {} clusters, {copies} cuts scanned, repaired and validated",
            if rewrite { "file sink" } else { "pipe sink" },
            recording.checkpoints.len()
        );
        assert!(recording.checkpoints.len() >= 6);
    }
}

#[test]
fn a_finished_recording_is_clean_and_a_foreign_one_is_not_a_recording() {
    let recovery = recovery();
    let dir = fresh_dir("mkv_clean_foreign");
    let recording = record("clip.mkv", true);
    fs::write(dir.join("clip.mkv"), &recording.media).unwrap();
    fs::write(dir.join("clip.mkv.orjournal"), &recording.journal).unwrap();
    // Another application's Matroska file, cut, without a journal.
    let mut foreign = recording.media.clone();
    let app = foreign
        .windows(11)
        .position(|window| window == b"Open Record")
        .unwrap();
    foreign[app..app + 11].copy_from_slice(b"Other Write");
    let half = foreign.len() / 2;
    fs::write(dir.join("other.mkv"), &foreign[..half]).unwrap();
    // Our own recording, cut, whose journal is gone.
    fs::write(dir.join("lone.mkv"), &recording.media[..half]).unwrap();
    let found = scan(&recovery, &dir);
    assert_eq!(session(&found, "clip.mkv").status, SessionStatus::Clean);
    assert_eq!(
        session(&found, "other.mkv").status,
        SessionStatus::NotARecording
    );
    let lone = session(&found, "lone.mkv");
    assert_eq!(lone.status, SessionStatus::Recoverable);
    println!(
        "clip.mkv {:?}, other.mkv {:?}, lone.mkv {:?} with {} clusters",
        SessionStatus::Clean,
        SessionStatus::NotARecording,
        lone.status,
        lone.recoverable.unwrap().fragments
    );
}

/// A classic MP4 or MOV recording cut before its `moov`: `ftyp`, the
/// `mdat` and its samples.
fn classic(flavor: ClassicFlavor) -> Vec<u8> {
    let sink = Shared::new(true);
    let mut writer = ClassicMp4Writer::new(
        sink.clone(),
        flavor,
        vec![TrackConfig::Video(track_for_tests())],
        Duration::from_millis(500),
    )
    .unwrap();
    for index in 0..30 {
        writer
            .write_packet(0, &packet_for_tests(index, index % 15 == 0))
            .unwrap();
    }
    sink.snapshot()
}

#[test]
fn classic_files_cut_before_their_index_are_not_recoverable_with_the_reason() {
    let recovery = recovery();
    let dir = fresh_dir("classic_movie_missing");
    for (name, flavor) in [
        ("cut.mp4", ClassicFlavor::Mp4),
        ("cut.mov", ClassicFlavor::QuickTime),
    ] {
        fs::write(dir.join(name), classic(flavor)).unwrap();
    }
    // A journal from before Recording::start refused classic files.
    fs::write(dir.join("journaled.mp4"), classic(ClassicFlavor::Mp4)).unwrap();
    let mut journal = Vec::new();
    let header = JournalHeader {
        session: 3,
        media: "journaled.mp4".into(),
        container: "mp4".into(),
    };
    JournalWriter::new(&mut journal, &header).unwrap();
    fs::write(dir.join("journaled.mp4.orjournal"), journal).unwrap();
    let found = scan(&recovery, &dir);
    for name in ["cut.mp4", "cut.mov", "journaled.mp4"] {
        let status = session(&found, name).status;
        assert_eq!(
            status,
            SessionStatus::Unrecoverable(UnrecoverableReason::MovieMissing),
            "{name}"
        );
        println!("{name}: {}", UnrecoverableReason::MovieMissing);
    }
}

#[test]
fn a_validated_copy_lets_the_original_go() {
    let recovery = recovery();
    let recording = record("clip.mkv", true);
    let dir = fresh_dir("mkv_discard");
    let cut = usize::try_from(recording.checkpoints[2].bytes_written).unwrap() + 40;
    fs::write(dir.join("clip.mkv"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mkv.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();
    let found = session(&scan(&recovery, &dir), "clip.mkv");
    let (_canceller, cancel) = cancellation_pair();
    let output = recovery
        .repair(&found, RepairExtent::AllComplete, &cancel)
        .unwrap();
    let validation = recovery.validate(&found, &output.output, &cancel).unwrap();
    assert!(validation.passed, "{validation}");
    // The copy ends with its Cues, past its last cluster, and still counts
    // as whole.
    let discarded = recovery.discard(&found, &validation).unwrap();
    assert_eq!(discarded.kept, vec![output.output.clone()]);
    assert_eq!(
        discarded.removed.len(),
        2,
        "the journal, then the recording"
    );
    assert!(!dir.join("clip.mkv").exists());
    assert!(!dir.join("clip.mkv.orjournal").exists());
    assert!(output.output.exists());
}

#[test]
fn a_copy_made_before_a_restart_is_checked_and_lets_the_original_go() {
    let recording = record("clip.mkv", true);
    let dir = fresh_dir("mkv_restart_copy");
    let cut = usize::try_from(recording.checkpoints[2].bytes_written).unwrap() + 40;
    fs::write(dir.join("clip.mkv"), &recording.media[..cut]).unwrap();
    fs::write(
        dir.join("clip.mkv.orjournal"),
        recording.journal_at(cut as u64),
    )
    .unwrap();
    let (_canceller, cancel) = cancellation_pair();
    {
        // The instance that repairs is gone, as after a restart.
        let earlier = recovery();
        let found = session(&scan(&earlier, &dir), "clip.mkv");
        earlier
            .repair(&found, RepairExtent::AllComplete, &cancel)
            .unwrap();
    }
    let later = recovery();
    let found = session(&scan(&later, &dir), "clip.mkv");
    assert_eq!(found.outputs, vec![dir.join("clip.recovered.mkv")]);
    let validation = later.validate(&found, &found.outputs[0], &cancel).unwrap();
    assert!(validation.passed && validation.complete, "{validation}");
    let discarded = later.discard(&found, &validation).unwrap();
    assert_eq!(discarded.kept, found.outputs);
    assert!(!dir.join("clip.mkv").exists());
    assert!(!dir.join("clip.mkv.orjournal").exists());
}
