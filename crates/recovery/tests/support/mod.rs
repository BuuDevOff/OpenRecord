//! Real recordings on disk for the scanner and repair tests.
//!
//! A recording is written by the real fragmented MP4 writer of
//! `openrecord-muxing` with the real journal writer, replaying what the
//! mux loop of `openrecord-application` does (ADR-0013): a checkpoint each
//! time the writer's committed bytes grow, the last one after `finish`,
//! then a final record unless the recording was cancelled. The journal
//! reads the recording back for its fragment checksums (version 2,
//! ADR-0073), as `create_journal_file` makes it do.
//!
//! The packets are synthetic AV1 (a temporal delimiter, a sequence header
//! on keyframes, one frame OBU of varying length); they do not decode, and
//! the scanner never decodes. Multitrack recordings add AAC tracks of
//! synthetic 1024-sample packets, written by the multitrack writer the
//! recordings with sound use (ADR-0022, ADR-0074).

// Each test binary uses part of these helpers.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, ContainerWriter, MuxSummary, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::recovery::{RecoveryJournal, RecoveryPort, RecoveryScan};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{Fmp4MultitrackWriter, Fmp4Writer};
use openrecord_recovery::{crc32, FileRecovery, JournalHeader, JournalWriter, RecoveryConfig};

/// An empty directory for one test, under Cargo's target directory.
pub fn fresh_dir(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("recovery-scan")
        .join(test);
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02];
    let mut size = payload.len();
    loop {
        let byte = u8::try_from(size & 0x7F).unwrap();
        size >>= 7;
        if size == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend_from_slice(payload);
    out
}

fn packet(index: i64, keyframe: bool) -> EncodedPacket {
    let mut data = vec![0x12, 0x00];
    if keyframe {
        data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
    }
    let len = 40 + usize::try_from(index % 11).unwrap() * 9;
    data.extend(obu(6, &vec![u8::try_from(index & 0x7F).unwrap(); len]));
    EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: FrameRate::FPS_30.pts(index),
        dts: FrameRate::FPS_30.pts(index),
        is_keyframe: keyframe,
    }
}

fn track() -> VideoTrackConfig {
    VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: 320,
        height: 180,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(Bytes::from_static(&[0x81, 0x00, 0x0C, 0x00])),
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A recording in memory that the writer appends to while its journal
/// reads it back, as both do with the file of a real recording.
#[derive(Debug, Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Shared {
    fn sync_data(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A read handle on a [`Shared`] recording.
#[derive(Debug)]
struct SharedReader {
    data: Shared,
    at: u64,
}

impl Read for SharedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let data = self.data.0.lock().unwrap();
        let start = usize::try_from(self.at).unwrap().min(data.len());
        let count = buf.len().min(data.len() - start);
        buf[..count].copy_from_slice(&data[start..start + count]);
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for SharedReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let len = self.data.0.lock().unwrap().len() as u64;
        self.at = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::End(delta) => len.checked_add_signed(delta).unwrap(),
            SeekFrom::Current(delta) => self.at.checked_add_signed(delta).unwrap(),
        };
        Ok(self.at)
    }
}

/// The track of every test recording.
pub fn track_for_tests() -> VideoTrackConfig {
    track()
}

/// Frame `index` of every test recording.
pub fn packet_for_tests(index: i64, keyframe: bool) -> EncodedPacket {
    packet(index, keyframe)
}

/// How a recording ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Stopped cleanly: finished and finalized.
    Finalized,
    /// Cancelled: finished and checkpointed, never finalized.
    Cancelled,
}

/// A recording and its journal, in memory.
#[derive(Debug, Clone)]
pub struct Recording {
    pub media: Vec<u8>,
    pub journal: Vec<u8>,
    /// The init segment first, then the end of each fragment.
    pub checkpoints: Vec<MuxSummary>,
    /// Where each journal record ends, the header first.
    pub record_ends: Vec<usize>,
}

impl Recording {
    /// The end of the init segment.
    pub fn init_len(&self) -> u64 {
        self.checkpoints[0].bytes_written
    }

    /// The last checkpoint at or before `offset`.
    pub fn checkpoint_at(&self, offset: u64) -> Option<MuxSummary> {
        self.checkpoints
            .iter()
            .rev()
            .find(|checkpoint| checkpoint.bytes_written <= offset)
            .copied()
    }

    /// The journal as a crash at `offset` of the recording leaves it, when
    /// every record is synced before the next write: the header and the
    /// checkpoints the file already holds.
    pub fn journal_at(&self, offset: u64) -> Vec<u8> {
        let kept = self
            .checkpoints
            .iter()
            .filter(|checkpoint| checkpoint.bytes_written <= offset)
            .count();
        self.journal[..self.record_ends[kept]].to_vec()
    }

    /// The start and size of the `moof` of fragment `n` (from 1).
    pub fn moof(&self, n: usize) -> (usize, usize) {
        let start = usize::try_from(self.checkpoints[n - 1].bytes_written).unwrap();
        let size = u32::from_be_bytes(self.media[start..start + 4].try_into().unwrap());
        (start, usize::try_from(size).unwrap())
    }

    /// Write the recording as `name`, and its journal next to it.
    pub fn write(&self, dir: &Path, name: &str) {
        fs::write(dir.join(name), &self.media).unwrap();
        fs::write(dir.join(format!("{name}.orjournal")), &self.journal).unwrap();
    }
}

/// Record `frames` frames at 30 fps, a keyframe every `gop`, in fragments
/// of at most 100 ms, as `media` with every record synced.
pub fn record(media: &str, frames: i64, gop: i64, end: End) -> Recording {
    record_with(media, frames, gop, end, true)
}

/// [`record`], choosing whether the records are durable.
pub fn record_with(media: &str, frames: i64, gop: i64, end: End, durable: bool) -> Recording {
    let header = JournalHeader {
        session: 7,
        media: media.into(),
        container: "fmp4".into(),
    };
    let shared = Shared::default();
    let mut journal = Vec::new();
    let mut checkpoints = Vec::new();
    let mut record_ends = Vec::new();
    {
        let mut writer =
            Fmp4Writer::new(shared.clone(), track(), Duration::from_millis(100)).unwrap();
        let mut journal_writer = JournalWriter::new(&mut journal, &header)
            .unwrap()
            .with_media(SharedReader {
                data: shared.clone(),
                at: 0,
            });
        let mut checkpointed = 0;
        let mut advance =
            |writer: &dyn ContainerWriter, journal: &mut dyn RecoveryJournal| -> bool {
                let checkpoint = writer.checkpoint();
                if checkpoint.committed.bytes_written <= checkpointed {
                    return false;
                }
                checkpointed = checkpoint.committed.bytes_written;
                journal.checkpoint(&checkpoint, durable).unwrap();
                checkpoints.push(checkpoint.committed);
                true
            };
        for index in 0..frames {
            writer
                .write_packet(0, &packet(index, index % gop == 0))
                .unwrap();
            advance(&writer, &mut journal_writer);
        }
        let summary = writer.finish().unwrap();
        advance(&writer, &mut journal_writer);
        if end == End::Finalized {
            journal_writer.finalize(&summary, durable).unwrap();
        }
        assert_eq!(
            journal_writer.records(),
            1 + checkpoints.len() as u64 + u64::from(end == End::Finalized)
        );
    }
    let data = shared.take();
    let mut at = 0;
    for line in journal.split_inclusive(|&byte| byte == b'\n') {
        at += line.len();
        record_ends.push(at);
    }
    assert_eq!(data.len() as u64, checkpoints.last().unwrap().bytes_written);
    Recording {
        media: data,
        journal,
        checkpoints,
        record_ends,
    }
}

/// Samples per channel of an AAC packet.
pub const AAC_SAMPLES: i64 = 1024;
/// Sample rate of the audio tracks.
pub const AUDIO_RATE: i64 = 48_000;
/// Encoder delay of the audio tracks, hidden by their edit lists.
pub const PRIMING: u32 = 1024;

fn audio_track(index: usize) -> AudioTrackConfig {
    AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        // AAC-LC, 48 kHz, stereo.
        codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
        priming_samples: PRIMING,
        frame_samples: 1024,
        name: format!("Track {}", index + 1),
        language: *b"und",
        default: index == 0,
        avg_bitrate: 160_000,
        max_bitrate: 160_000,
    }
}

/// AAC packet `index` of audio track `track`: opaque bytes of varying
/// length, 1024 samples from media time `index * 1024`.
fn audio_packet(track: usize, index: i64) -> EncodedPacket {
    let len = 60 + usize::try_from((index + i64::try_from(track).unwrap()) % 13).unwrap() * 7;
    let fill = u8::try_from((index * 3 + i64::try_from(track).unwrap()) & 0xFF).unwrap();
    let pts = Timestamp::new(index * AAC_SAMPLES, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![fill; len]),
        pts,
        dts: pts,
        is_keyframe: true,
    }
}

/// A recording with sound and its journal, and how many packets each
/// track got.
#[derive(Debug, Clone)]
pub struct MultitrackRecording {
    pub recording: Recording,
    /// Packets written per track: the video first, then each audio track.
    pub packets: Vec<u64>,
}

/// Record `frames` frames at 30 fps, a keyframe every `gop`, and
/// `audio_tracks` AAC tracks covering the same time, interleaved as the
/// mux loop receives them (each audio packet once the video has reached
/// it), in fragments of at most 100 ms, every record synced.
pub fn record_multitrack(
    media: &str,
    frames: i64,
    gop: i64,
    audio_tracks: usize,
    end: End,
) -> MultitrackRecording {
    let header = JournalHeader {
        session: 7,
        media: media.into(),
        container: "fmp4".into(),
    };
    let mut tracks = vec![TrackConfig::Video(track())];
    tracks.extend((0..audio_tracks).map(|index| TrackConfig::Audio(audio_track(index))));
    let mut data = Vec::new();
    let mut journal = Vec::new();
    let mut checkpoints = Vec::new();
    let mut record_ends = Vec::new();
    let mut packets = vec![0_u64; 1 + audio_tracks];
    {
        let mut writer =
            Fmp4MultitrackWriter::new(&mut data, tracks, Duration::from_millis(100)).unwrap();
        let mut journal_writer = JournalWriter::new(&mut journal, &header).unwrap();
        let mut checkpointed = 0;
        let mut advance =
            |writer: &dyn ContainerWriter, journal: &mut dyn RecoveryJournal| -> bool {
                let checkpoint = writer.checkpoint();
                if checkpoint.committed.bytes_written <= checkpointed {
                    return false;
                }
                checkpointed = checkpoint.committed.bytes_written;
                journal.checkpoint(&checkpoint, true).unwrap();
                checkpoints.push(checkpoint.committed);
                true
            };
        // Audio samples the video covers after `frame` frames.
        let covered = |frame: i64| frame * AUDIO_RATE / 30;
        let mut next_audio = 0_i64;
        for index in 0..frames {
            writer
                .write_packet(0, &packet(index, index % gop == 0))
                .unwrap();
            packets[0] += 1;
            advance(&writer, &mut journal_writer);
            while (next_audio + 1) * AAC_SAMPLES <= covered(index + 1) {
                for audio in 0..audio_tracks {
                    writer
                        .write_packet(1 + audio, &audio_packet(audio, next_audio))
                        .unwrap();
                    packets[1 + audio] += 1;
                    advance(&writer, &mut journal_writer);
                }
                next_audio += 1;
            }
        }
        let summary = writer.finish().unwrap();
        advance(&writer, &mut journal_writer);
        if end == End::Finalized {
            journal_writer.finalize(&summary, true).unwrap();
        }
    }
    let mut at = 0;
    for line in journal.split_inclusive(|&byte| byte == b'\n') {
        at += line.len();
        record_ends.push(at);
    }
    assert_eq!(data.len() as u64, checkpoints.last().unwrap().bytes_written);
    assert_eq!(
        checkpoints.last().unwrap().samples,
        packets.iter().sum::<u64>(),
        "every packet is in the file"
    );
    MultitrackRecording {
        recording: Recording {
            media: data,
            journal,
            checkpoints,
            record_ends,
        },
        packets,
    }
}

/// A journal header record written by hand, with its checksum.
pub fn raw_header(version: u32, media: &str) -> Vec<u8> {
    let json = format!(
        "{{\"type\":\"header\",\"version\":{version},\"session\":7,\"media\":\"{media}\",\
         \"container\":\"fmp4\"}}"
    );
    format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes()
}

/// One file as seen before and after a scan.
#[derive(Debug)]
pub struct Seen {
    pub len: u64,
    pub modified: SystemTime,
    pub crc: u32,
    pub bytes: Vec<u8>,
}

/// Check that two snapshots of a directory are the same: the same
/// entries, and every file with the same length, modification time,
/// checksum and content.
pub fn assert_same(
    before: &BTreeMap<String, Option<Seen>>,
    after: &BTreeMap<String, Option<Seen>>,
) {
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>(),
        "a file was added or removed"
    );
    for (name, seen) in before {
        match (seen, &after[name]) {
            (Some(before), Some(after)) => {
                assert_eq!(before.len, after.len, "{name} changed length");
                assert_eq!(before.modified, after.modified, "{name} was modified");
                assert_eq!(before.crc, after.crc, "{name} changed content");
                assert!(before.bytes == after.bytes, "{name} changed content");
            }
            (None, None) => {}
            _ => panic!("{name} changed kind"),
        }
    }
}

/// Every entry of `dir`, with the length, modification time, checksum and
/// content of the files.
pub fn snapshot(dir: &Path) -> BTreeMap<String, Option<Seen>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            let path = entry.path();
            let metadata = fs::metadata(&path).unwrap();
            let seen = metadata.is_file().then(|| {
                let bytes = fs::read(&path).unwrap();
                Seen {
                    len: metadata.len(),
                    modified: metadata.modified().unwrap(),
                    crc: crc32(&bytes),
                    bytes,
                }
            });
            (name, seen)
        })
        .collect()
}

/// Scan `dir` and check that nothing in it changed: no entry added or
/// removed, every file with the same length, modification time, checksum
/// and content.
pub fn scan_unchanged(
    dir: &Path,
    in_progress: &[PathBuf],
    recent_window: Duration,
) -> RecoveryScan {
    let before = snapshot(dir);
    let recovery = FileRecovery::new(RecoveryConfig {
        recent_window,
        ..RecoveryConfig::default()
    });
    let scan = recovery.scan(dir, in_progress).unwrap();
    assert_same(&before, &snapshot(dir));
    scan
}

/// [`scan_unchanged`] with the recent flag disabled.
pub fn scan(dir: &Path) -> RecoveryScan {
    scan_unchanged(dir, &[], Duration::ZERO)
}

/// Every entry under `dir`, by path relative to it with `/` separators,
/// without following any link: files with their length, modification
/// time, checksum and content; folders (`name/`) and links (`name@`) by
/// name only. A link's target is never read.
pub fn snapshot_tree(dir: &Path) -> BTreeMap<String, Option<Seen>> {
    let mut seen = BTreeMap::new();
    let mut folders = vec![(dir.to_path_buf(), String::new())];
    while let Some((folder, prefix)) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().into_string().unwrap());
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.file_type().is_symlink() {
                seen.insert(format!("{name}@"), None);
            } else if metadata.is_dir() {
                seen.insert(format!("{name}/"), None);
                folders.push((path, format!("{name}/")));
            } else {
                let bytes = fs::read(&path).unwrap();
                seen.insert(
                    name,
                    Some(Seen {
                        len: metadata.len(),
                        modified: metadata.modified().unwrap(),
                        crc: crc32(&bytes),
                        bytes,
                    }),
                );
            }
        }
    }
    seen
}

/// How a link to a folder was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderLink {
    /// A directory symbolic link.
    Symlink,
    /// A Windows junction, which needs no privilege.
    Junction,
}

/// Make `link` a directory symbolic link to `target`, and with `junction`
/// on Windows a junction instead. `None` when the system refuses (a
/// symbolic link needs a privilege or Developer Mode on Windows).
pub fn folder_link(target: &Path, link: &Path, junction: bool) -> Option<FolderLink> {
    if junction {
        return make_junction(target, link).then_some(FolderLink::Junction);
    }
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(target, link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link);
    match made {
        Ok(()) => Some(FolderLink::Symlink),
        Err(error) => {
            println!("SKIPPED symbolic link: the system refused it ({error})");
            None
        }
    }
}

#[cfg(windows)]
fn make_junction(target: &Path, link: &Path) -> bool {
    use std::os::windows::process::CommandExt;

    // `mklink /J` is a command of cmd.exe, and makes a junction without
    // elevation. The paths are quoted by hand: cmd.exe parses its own line.
    let output = std::process::Command::new("cmd")
        .raw_arg(format!(
            "/C mklink /J \"{}\" \"{}\"",
            link.display(),
            target.display()
        ))
        .output();
    match output {
        Ok(output) if output.status.success() => true,
        Ok(output) => {
            println!(
                "SKIPPED junction: mklink failed ({})",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            false
        }
        Err(error) => {
            println!("SKIPPED junction: cmd could not run ({error})");
            false
        }
    }
}

#[cfg(not(windows))]
fn make_junction(_target: &Path, _link: &Path) -> bool {
    println!("SKIPPED junction: junctions exist on Windows only");
    false
}

/// `journal` as version 1 would have written it: the header names
/// version 1 and no record carries checksums. Each line keeps its format
/// and gets its own CRC-32 again.
pub fn to_version_1(journal: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in journal.split_inclusive(|&byte| byte == b'\n') {
        let line = std::str::from_utf8(line).unwrap().trim_end_matches('\n');
        let (json, _) = line.rsplit_once(' ').unwrap();
        let mut value: serde_json::Value = serde_json::from_str(json).unwrap();
        let record = value.as_object_mut().unwrap();
        if record["type"] == "header" {
            record.insert("version".into(), 1.into());
        }
        record.remove("checksums");
        let json = serde_json::to_string(&value).unwrap();
        out.extend(format!("{json} {:08x}\n", crc32(json.as_bytes())).into_bytes());
    }
    out
}
