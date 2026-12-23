//! The next launch after a recording ended badly, as the recovery report
//! goes through it: the use case of `openrecord-application` over the real
//! files adapter, on files the app's own writers made, cut where a crash
//! would cut them.
//!
//! - Every file of one crash (two canvases, one of them split in parts,
//!   with two sound tracks, in each container) is found and repaired, and
//!   ffprobe reads each copy back: its tracks, how long it lasts, and its
//!   sound in step with the picture. The packets are synthetic and never
//!   decoded. Without ffprobe the test says `SKIPPED` for that part only.
//! - A recording moved since the launch is said to be gone.
//! - A file another program holds open is not given up, and its original
//!   can still be removed once that program closed it (Windows; elsewhere
//!   an open file can be read and removed).

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, SyncWrite, TrackConfig,
};
use openrecord_application::ports::recovery::{RecoveryJournal, SessionStatus};
use openrecord_application::ports::startup_recovery::{
    ActiveOutputs, OutputsInProgress, RecoveryItem, RecoveryStatus, RecoveryStep, StartupRecovery,
};
use openrecord_application::services::startup_recovery::StartupRecoveryService;
use openrecord_media_core::Timestamp;
use openrecord_muxing::{MatroskaFlavor, MatroskaWriter};
use openrecord_recovery::{FileRecovery, JournalHeader, JournalWriter, RecoveryConfig};
use support::{fresh_dir, packet_for_tests, record_multitrack, track_for_tests, End};

/// Nothing is being recorded.
struct Idle;

impl ActiveOutputs for Idle {
    fn in_progress(&self) -> OutputsInProgress {
        OutputsInProgress::default()
    }
}

/// The recovery report of the next launch over `folder`, scanned. The
/// files were written just now, so the wait for a file that changed a few
/// seconds ago is off.
fn next_launch(folder: &Path) -> StartupRecoveryService {
    let port = FileRecovery::new(RecoveryConfig {
        recent_window: Duration::ZERO,
        ..RecoveryConfig::default()
    });
    let service =
        StartupRecoveryService::new(Arc::new(port), Ok(folder.to_path_buf()), Arc::new(Idle));
    service.scan().unwrap();
    service
}

fn listed(service: &StartupRecoveryService) -> Vec<RecoveryItem> {
    match service.status() {
        RecoveryStatus::Scanned(list) => list.recordings,
        other => panic!("{other:?}"),
    }
}

/// `name` as a crash leaves it in the middle of a fragment of the
/// fragmented MP4 the app writes, with two sound tracks and its journal.
fn crashed_mp4(folder: &Path, name: &str, frames: i64) {
    let recording = record_multitrack(name, frames, 15, 2, End::Cancelled).recording;
    let (start, size) = recording.moof(recording.checkpoints.len() - 2);
    let cut = start + size + 40;
    fs::write(folder.join(name), &recording.media[..cut]).unwrap();
    fs::write(
        folder.join(format!("{name}.orjournal")),
        recording.journal_at(cut as u64),
    )
    .unwrap();
}

/// A sink the test reads while the writer holds it.
#[derive(Debug, Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Sink {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The identification header of a stereo Opus track that hides 312
/// samples (RFC 7845, section 5.1).
const OPUS_HEAD: &[u8] = b"OpusHead\x01\x02\x38\x01\x80\xBB\0\0\0\0\0";

/// [`crashed_mp4`], in Matroska or WebM: `frames` pictures and two Opus
/// tracks of 20 ms packets, never finished, cut inside a block.
fn crashed_matroska(folder: &Path, name: &str, flavor: MatroskaFlavor, frames: i64) {
    let sound = |index: usize| {
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Opus,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(OPUS_HEAD)),
            priming_samples: 312,
            frame_samples: 960,
            name: format!("Track {}", index + 1),
            language: *b"und",
            default: index == 0,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        })
    };
    let sink = Sink::default();
    let mut writer = MatroskaWriter::new(
        sink.clone(),
        flavor,
        vec![TrackConfig::Video(track_for_tests()), sound(0), sound(1)],
        Duration::from_millis(250),
    )
    .unwrap();
    let header = JournalHeader {
        session: 9,
        media: name.into(),
        container: match flavor {
            MatroskaFlavor::Matroska => "mkv",
            MatroskaFlavor::WebM => "webm",
        }
        .into(),
    };
    let mut journal = Vec::new();
    let mut journal_writer = JournalWriter::new(&mut journal, &header).unwrap();
    let mut packets: Vec<(usize, EncodedPacket)> = (0..frames)
        .map(|index| (0, packet_for_tests(index, index % 15 == 0)))
        .collect();
    for track in [1, 2] {
        packets.extend((0..frames * 1600 / 960).map(|index| {
            let at = Timestamp::new(960 * index - 312, 48_000);
            let packet = EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                // One 20 ms CELT frame of silence.
                data: Bytes::from_static(&[0xFC, 0xFF, 0xFE]),
                pts: at,
                dts: at,
                is_keyframe: true,
            };
            (track, packet)
        }));
    }
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let mut checkpointed = 0;
    for (track, packet) in &packets {
        writer.write_packet(*track, packet).unwrap();
        let checkpoint = writer.checkpoint();
        if checkpoint.committed.bytes_written > checkpointed {
            checkpointed = checkpoint.committed.bytes_written;
            journal_writer.checkpoint(&checkpoint, true).unwrap();
        }
    }
    drop(journal_writer);
    let mut media = sink.0.lock().unwrap().clone();
    media.pop();
    fs::write(folder.join(name), media).unwrap();
    fs::write(folder.join(format!("{name}.orjournal")), journal).unwrap();
}

/// When the first packet of each track of the file at `path` starts and
/// its last one ends, in seconds, as ffprobe reads them; `None` without
/// ffprobe.
fn ffprobe_spans(path: &Path) -> Option<Vec<(f64, f64)>> {
    let output = Command::new("ffprobe")
        .args(["-v", "fatal", "-show_entries"])
        .arg("packet=stream_index,pts_time,duration_time")
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output();
    let Ok(output) = output else {
        println!("SKIPPED: ffprobe is not on PATH");
        return None;
    };
    assert!(output.status.success(), "{:?}", output.status);
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split(',');
        let track: usize = fields.next().unwrap().parse().unwrap();
        let start: f64 = fields.next().unwrap().parse().unwrap();
        let lasts: f64 = fields.next().unwrap().parse().unwrap_or(0.0);
        if spans.len() <= track {
            spans.resize(track + 1, (f64::MAX, f64::MIN));
        }
        let span = &mut spans[track];
        *span = (span.0.min(start), span.1.max(start + lasts));
    }
    Some(spans)
}

#[test]
fn every_file_of_a_crash_is_repaired_with_its_tracks_and_its_sound_in_step() {
    let folder = fresh_dir("after-crash-every-file");
    // The program split in two parts, another canvas beside it, and what
    // was recorded in the other containers.
    crashed_mp4(&folder, "take.mp4", 90);
    crashed_mp4(&folder, "take (2).mp4", 45);
    crashed_mp4(&folder, "take - Mobile.mp4", 60);
    crashed_mp4(&folder, "take.mov", 60);
    crashed_matroska(&folder, "take.mkv", MatroskaFlavor::Matroska, 60);
    crashed_matroska(&folder, "take.webm", MatroskaFlavor::WebM, 60);

    let service = next_launch(&folder);
    let found = listed(&service);
    assert_eq!(found.len(), 6, "{found:#?}");
    for item in &found {
        assert_eq!(item.status, SessionStatus::Recoverable, "{item:?}");
        service.repair(item.key).unwrap();
    }
    for item in listed(&service) {
        let RecoveryStep::Repaired(copy) = &item.step else {
            panic!("{item:?}");
        };
        assert!(copy.is_partial(), "{item:?}");
        assert!(folder.join(&item.name).is_file(), "the original stays");
        let Some(spans) = ffprobe_spans(&folder.join(&copy.name)) else {
            continue;
        };
        assert_eq!(spans.len(), 3, "{}: the picture and two sounds", copy.name);
        let (starts, ends) = spans[0];
        let lasts = ends - starts;
        assert!(
            (lasts - copy.kept.as_secs_f64()).abs() < 0.05,
            "{}: {lasts} s for {:?} said",
            copy.name,
            copy.kept
        );
        for sound in &spans[1..] {
            assert!((sound.0 - starts).abs() < 0.05, "{}: {spans:?}", copy.name);
            assert!((sound.1 - ends).abs() < 0.15, "{}: {spans:?}", copy.name);
        }
    }
}

/// Moved or deleted by the user while the report is open: said when it is
/// asked for, and the other recording is still repaired.
#[test]
fn a_recording_gone_since_the_launch_is_said_and_the_other_is_repaired() {
    let folder = fresh_dir("after-crash-gone");
    crashed_mp4(&folder, "first.mp4", 45);
    crashed_mp4(&folder, "second.mp4", 45);
    let service = next_launch(&folder);
    let found = listed(&service);
    assert_eq!(found.len(), 2);
    let elsewhere = folder.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::rename(folder.join("first.mp4"), elsewhere.join("first.mp4")).unwrap();
    for item in &found {
        service.repair(item.key).unwrap();
    }
    for item in listed(&service) {
        match (item.name.as_str(), &item.step) {
            ("first.mp4", RecoveryStep::RepairFailed { reason }) => assert_eq!(
                reason,
                "\"first.mp4\" is no longer there; check the folder again"
            ),
            ("second.mp4", RecoveryStep::Repaired(_)) => {}
            _ => panic!("{item:?}"),
        }
    }
}

/// `path` opened as a program that shares `share` of it with others.
#[cfg(windows)]
fn held(path: &Path, share: u32) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;

    fs::OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(path)
        .unwrap()
}

#[cfg(windows)]
#[test]
fn a_recording_another_program_holds_is_repaired_once_it_is_closed() {
    use openrecord_application::ports::recovery::UnrecoverableReason;

    let folder = fresh_dir("after-crash-held");
    crashed_mp4(&folder, "take.mp4", 60);
    let other = held(&folder.join("take.mp4"), 0);
    let service = next_launch(&folder);
    let item = listed(&service).remove(0);
    assert_eq!(
        item.status,
        SessionStatus::Unrecoverable(UnrecoverableReason::Unreadable)
    );
    assert_eq!(item.details, ["Another program has this file open."]);

    drop(other);
    service.scan().unwrap();
    let item = listed(&service).remove(0);
    assert_eq!(item.status, SessionStatus::Recoverable);
    service.repair(item.key).unwrap();
    assert!(matches!(
        listed(&service)[0].step,
        RecoveryStep::Repaired(_)
    ));
}

#[cfg(windows)]
#[test]
fn an_original_another_program_holds_stays_whole_and_goes_once_it_is_closed() {
    use openrecord_application::ports::startup_recovery::ConfirmedRemoval;

    const FILE_SHARE_READ_WRITE: u32 = 0x3;

    let folder = fresh_dir("after-crash-held-original");
    crashed_mp4(&folder, "take.mp4", 60);
    let service = next_launch(&folder);
    let key = listed(&service)[0].key;
    // A player reads it: the repair can too, but it cannot be removed.
    let player = held(&folder.join("take.mp4"), FILE_SHARE_READ_WRITE);
    service.repair(key).unwrap();
    let RecoveryStep::Repaired(copy) = listed(&service).remove(0).step else {
        panic!("not repaired");
    };
    let removal = ConfirmedRemoval {
        key,
        copy: copy.name.clone(),
        partial: copy.is_partial(),
    };
    service.remove_original(&removal).unwrap();
    let RecoveryStep::RemoveFailed { reason, .. } = listed(&service).remove(0).step else {
        panic!("removed while it is open");
    };
    assert_eq!(
        reason,
        "\"take.mp4\" is open in another program; close it there, then try again"
    );
    let journal = folder.join("take.mp4.orjournal");
    assert!(folder.join("take.mp4").is_file());
    assert!(
        journal.is_file(),
        "a recording that stays keeps its journal"
    );

    // Closed, the same button does it.
    drop(player);
    service.remove_original(&removal).unwrap();
    assert!(matches!(
        listed(&service)[0].step,
        RecoveryStep::Removed { .. }
    ));
    assert!(!folder.join("take.mp4").exists() && !journal.exists());
    assert!(folder.join(&copy.name).is_file(), "the copy stays");
}
