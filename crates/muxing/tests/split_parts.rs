//! A recording split into consecutive files (TASK.md 8.1f, ADR-0083,
//! ADR-0176) through this crate's real writers into real files, read
//! back with this crate's scanners and, when it is on `PATH`, ffprobe:
//!
//! - every part is a whole file that starts on a video keyframe, at the
//!   keyframe the split picked: the first at or after the duration limit,
//!   or the one asked for once the size limit was reached;
//! - every packet is in exactly one part (each carries a marker of its
//!   own), so nothing is lost or repeated between parts;
//! - the parts' video durations add up to the whole recording's, to the
//!   frame, and their audio to it within one audio frame per boundary;
//! - each part has its own recovery journal, finalized with the part's
//!   length.
//!
//! The packets are synthetic AV1 temporal units and AAC frames: what the
//! containers carry, not pictures or sound a decoder would accept.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Checkpoint, Container, MuxSummary, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::recovery::RecoveryJournal;
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::recording::{
    PartFiles, RecordedFile, RecordingOutput, SplitLimits, SplitPlan, SplitWriter,
};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{scan_fragmented_mp4, scan_matroska, Muxer};

/// Frames per GOP the encoder makes on its own: one second at 30 fps.
const GOP: i64 = 30;
/// Frames recorded: ten seconds.
const FRAMES: i64 = 300;
/// Samples per AAC frame.
const AAC_SAMPLES: i64 = 1024;
const AUDIO_RATE: i64 = 48_000;
/// Engine samples per video frame.
const SAMPLES_PER_FRAME: i64 = AUDIO_RATE / 30;
const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
const ASC: [u8; 2] = [0x11, 0x90];

// ---------------------------------------------------------------- media

/// The marker of video frame `index` or audio frame `index`: eight bytes
/// no other packet and no box holds.
fn marker(audio: bool, index: i64) -> [u8; 8] {
    let index = u32::try_from(index).unwrap().to_be_bytes();
    let kind = if audio { b'A' } else { b'V' };
    [
        0xF7, b'O', b'R', kind, index[0], index[1], index[2], index[3],
    ]
}

/// An AV1 OBU of `kind` with its size field.
fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

/// Video frame `index`: a temporal delimiter, a sequence header on
/// keyframes, then a frame OBU holding its marker.
fn video(index: i64, keyframe: bool) -> EncodedPacket {
    let mut data = obu(2, &[]);
    if keyframe {
        data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
    }
    let mut payload = marker(false, index).to_vec();
    payload.extend_from_slice(&[0x55; 112]);
    data.extend(obu(6, &payload));
    EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: FrameRate::FPS_30.pts(index),
        dts: FrameRate::FPS_30.pts(index),
        is_keyframe: keyframe,
    }
}

/// AAC frame `index`, holding its marker.
fn aac(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * AAC_SAMPLES, 48_000);
    let mut data = vec![0x21];
    data.extend_from_slice(&marker(true, index));
    data.extend_from_slice(&[0xA0; 7]);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(data),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

fn tracks() -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::Av1,
            width: 320,
            height: 180,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: Some(Bytes::from_static(&AV1C)),
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&ASC)),
            priming_samples: 0,
            frame_samples: 1024,
            name: "Program".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        }),
    ]
}

// ---------------------------------------------------------------- files

/// A folder of its own in the temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-split-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What one part's journal was told.
#[derive(Debug, Default)]
struct Journaled {
    checkpoints: Vec<u64>,
    finalized: Option<MuxSummary>,
}

/// A journal that keeps its records in memory.
#[derive(Debug)]
struct MemoryJournal(Arc<Mutex<Journaled>>);

impl RecoveryJournal for MemoryJournal {
    fn checkpoint(&mut self, checkpoint: &Checkpoint, _durable: bool) -> io::Result<()> {
        self.0
            .lock()
            .unwrap()
            .checkpoints
            .push(checkpoint.committed.bytes_written);
        Ok(())
    }

    fn finalize(&mut self, summary: &MuxSummary, _durable: bool) -> io::Result<()> {
        self.0.lock().unwrap().finalized = Some(*summary);
        Ok(())
    }
}

/// The journals made, by path, in order.
type Journals = Arc<Mutex<Vec<(PathBuf, Arc<Mutex<Journaled>>)>>>;

/// Create `path` as a new file, refusing a taken name, with a journal in
/// memory.
fn create(path: &Path, journals: &Journals) -> io::Result<RecordingOutput> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let journaled = Arc::new(Mutex::new(Journaled::default()));
    journals
        .lock()
        .unwrap()
        .push((path.to_owned(), Arc::clone(&journaled)));
    Ok(RecordingOutput {
        sink: Box::new(file),
        journal: Some(Box::new(MemoryJournal(journaled))),
    })
}

/// One split recording written into `folder`.
struct Written {
    /// Every part, the first one first.
    paths: Vec<PathBuf>,
    files: Vec<RecordedFile>,
    journals: Journals,
    /// The frames that were keyframes.
    keyframes: Vec<i64>,
    /// AAC frames written.
    audio_frames: i64,
}

/// Write [`FRAMES`] frames and the audio beside them, a little behind the
/// video as a fan-out receives it, through a split writer in `container`
/// under `limits`. The encoder makes a keyframe every [`GOP`] frames and
/// whenever the writer asks for one.
fn write_split(folder: &Path, container: Container, limits: SplitLimits) -> Written {
    let extension = if container == Container::Mkv {
        "mkv"
    } else {
        "mp4"
    };
    let first = folder.join(format!("Take 001.{extension}"));
    let journals: Journals = Arc::default();
    let creator = {
        let journals = Arc::clone(&journals);
        move |path: &Path| create(path, &journals)
    };
    let parts = PartFiles::new(&first, creator.clone());
    let made = parts.made();
    let plan = SplitPlan {
        limits,
        next: Box::new(parts),
        muxing: Arc::new(Muxer::default()),
    };
    let mut writer = SplitWriter::open(
        plan,
        container,
        tracks(),
        create(&first, &journals).unwrap(),
        SyncPolicy::EveryCheckpoint,
    )
    .unwrap();
    let mut keyframes = Vec::new();
    let mut next_audio = 0;
    for index in 0..FRAMES {
        let keyframe = index % GOP == 0 || writer.keyframe_wanted();
        if keyframe {
            keyframes.push(index);
        }
        writer.write(0, video(index, keyframe)).unwrap();
        let behind = (index + 1) * SAMPLES_PER_FRAME - 2 * SAMPLES_PER_FRAME;
        while (next_audio + 1) * AAC_SAMPLES <= behind {
            writer.write(1, aac(next_audio)).unwrap();
            next_audio += 1;
        }
    }
    // The rest of the audio of the last frame, then the end of the track.
    while (next_audio + 1) * AAC_SAMPLES <= FRAMES * SAMPLES_PER_FRAME {
        writer.write(1, aac(next_audio)).unwrap();
        next_audio += 1;
    }
    writer.close_track(1).unwrap();
    let (report, log) = writer.finish();
    assert!(
        matches!(report.exit, MuxLoopExit::Finished(_)),
        "{:?}",
        report.exit
    );
    assert_eq!(log.open_failures, 0);
    let mut paths = vec![first];
    paths.extend(made.lock().unwrap().iter().cloned());
    assert_eq!(paths.len(), log.files.len(), "one path per part");
    Written {
        paths,
        files: log.files,
        journals,
        keyframes,
        audio_frames: next_audio,
    }
}

/// The frame index of a video timestamp.
fn frame_of(at: Timestamp) -> i64 {
    at.ticks * 30 / i64::from(at.time_base_hz)
}

/// Where each marker of `audio` or video sits: the part holding it, and
/// how many times it was found in all.
fn find_markers(parts: &[Vec<u8>], audio: bool, count: i64) -> Vec<(usize, usize)> {
    (0..count)
        .map(|index| {
            let wanted = marker(audio, index);
            let mut found = 0;
            let mut part_of = usize::MAX;
            for (part, data) in parts.iter().enumerate() {
                let here = data.windows(8).filter(|w| *w == wanted).count();
                if here > 0 {
                    part_of = part;
                }
                found += here;
            }
            (part_of, found)
        })
        .collect()
}

/// Checks every split recording passes, whatever its container.
fn check_parts(written: &Written, expected_starts: &[i64]) -> Vec<Vec<u8>> {
    let starts: Vec<i64> = written
        .files
        .iter()
        .map(|file| frame_of(file.start.expect("every part has video")))
        .collect();
    assert_eq!(starts, expected_starts);
    for start in &starts {
        assert!(written.keyframes.contains(start), "part at {start}");
    }
    for (index, file) in written.files.iter().enumerate() {
        assert_eq!(file.number, u32::try_from(index + 1).unwrap());
        let end = file.end.map(frame_of);
        assert_eq!(
            end,
            starts.get(index + 1).copied(),
            "each part ends where the next starts"
        );
    }
    let names: Vec<String> = written
        .paths
        .iter()
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names[0], "Take 001");
    for (index, name) in names.iter().enumerate().skip(1) {
        assert_eq!(*name, format!("Take 001 part {:03}", index + 1));
    }

    let parts: Vec<Vec<u8>> = written
        .paths
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    // Every packet in exactly one part, in the part whose span holds it.
    let video = find_markers(&parts, false, FRAMES);
    for (frame, (part, found)) in video.iter().enumerate() {
        assert_eq!(*found, 1, "frame {frame}");
        let frame = i64::try_from(frame).unwrap();
        let expected = starts.iter().rposition(|start| *start <= frame).unwrap();
        assert_eq!(*part, expected, "frame {frame}");
    }
    let audio = find_markers(&parts, true, written.audio_frames);
    for (frame, (part, found)) in audio.iter().enumerate() {
        assert_eq!(*found, 1, "audio frame {frame}");
        // Audio presented before a part's first picture is in the part
        // before.
        let at = i64::try_from(frame).unwrap() * AAC_SAMPLES;
        let expected = starts
            .iter()
            .rposition(|start| start * SAMPLES_PER_FRAME <= at)
            .unwrap();
        assert_eq!(*part, expected, "audio frame {frame}");
    }
    let video_total: u64 = written.files.iter().map(|file| file.video_packets).sum();
    let audio_total: u64 = written.files.iter().map(|file| file.audio_packets).sum();
    assert_eq!(video_total, u64::try_from(FRAMES).unwrap());
    assert_eq!(audio_total, u64::try_from(written.audio_frames).unwrap());

    // Each part has its own journal, finalized with its length.
    let journals = written.journals.lock().unwrap();
    assert_eq!(journals.len(), parts.len());
    for ((path, journaled), data) in journals.iter().zip(&parts) {
        assert!(written.paths.contains(path));
        let journaled = journaled.lock().unwrap();
        let finalized = journaled.finalized.expect("finalized");
        assert_eq!(finalized.bytes_written, data.len() as u64);
        assert!(!journaled.checkpoints.is_empty(), "checkpoints journaled");
        assert!(journaled
            .checkpoints
            .windows(2)
            .all(|pair| pair[0] < pair[1]));
    }
    parts
}

/// Duration of one video frame.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 30);
/// Duration of one AAC frame.
const AAC_FRAME: Duration = Duration::from_nanos(21_333_334);

fn close(a: Duration, b: Duration, within: Duration) -> bool {
    a.abs_diff(b) <= within
}

// ---------------------------------------------------------------- tests

#[test]
fn a_duration_split_in_fragmented_mp4_starts_each_part_at_the_next_keyframe() {
    let folder = TempDir::new("fmp4-duration");
    // 2.5 s: the keyframe after it is at 3 s, every second.
    let limits = SplitLimits {
        max_bytes: None,
        max_duration: Some(Duration::from_millis(2_500)),
    };
    let written = write_split(&folder.0, Container::FMp4, limits);
    let parts = check_parts(&written, &[0, 90, 180, 270]);

    let mut total = Duration::ZERO;
    for (data, file) in parts.iter().zip(&written.files) {
        let scan = scan_fragmented_mp4(data).unwrap();
        assert_eq!(scan.readable_len, data.len() as u64, "every box is whole");
        assert_eq!(
            scan.samples,
            file.video_packets + file.audio_packets,
            "every packet of the part"
        );
        let summary = file.summary.expect("finished");
        assert_eq!(summary.bytes_written, data.len() as u64);
        total += summary.duration;
    }
    // Each part lasts its frames; the audio may run past its last picture
    // by less than an audio frame.
    let whole = FRAME * u32::try_from(FRAMES).unwrap();
    assert!(
        close(total, whole, AAC_FRAME * 4),
        "{total:?} for {whole:?}"
    );
    ffprobe_check(&written);
}

#[test]
fn a_size_split_in_matroska_ends_each_part_at_the_keyframe_it_asked_for() {
    let folder = TempDir::new("mkv-size");
    let limits = SplitLimits {
        max_bytes: Some(6_000),
        max_duration: None,
    };
    let written = write_split(&folder.0, Container::Mkv, limits);
    // Every part but the last reached the limit, and the next part
    // started at the very next frame, a keyframe asked for.
    let starts: Vec<i64> = written
        .files
        .iter()
        .map(|file| frame_of(file.start.unwrap()))
        .collect();
    assert!(starts.len() >= 3, "{starts:?}");
    for (index, file) in written.files.iter().enumerate() {
        if index + 1 < written.files.len() {
            assert!(file.payload_bytes >= 6_000, "part {index}: {file:?}");
            // One frame of video and its audio over the limit at most.
            assert!(file.payload_bytes < 6_000 + 400, "part {index}: {file:?}");
        }
    }
    let parts = check_parts(&written, &starts);

    let mut video_total = 0_i64;
    let mut audio_total = Duration::ZERO;
    for (data, file) in parts.iter().zip(&written.files) {
        let scan = scan_matroska(data).unwrap();
        assert_eq!(scan.readable_len, data.len(), "every element is whole");
        assert_eq!(scan.tracks.len(), 2);
        let tick = Duration::from_nanos(scan.timestamp_scale_ns);
        let video: Vec<_> = scan
            .blocks
            .iter()
            .filter(|block| block.track == scan.tracks[0].number)
            .collect();
        assert_eq!(video.len() as u64, file.video_packets);
        assert!(video[0].keyframe, "the part starts on a keyframe");
        assert_eq!(video[0].time, 0, "from zero");
        video_total += i64::try_from(video.len()).unwrap();
        let audio: Vec<_> = scan
            .blocks
            .iter()
            .filter(|block| block.track == scan.tracks[1].number)
            .collect();
        assert_eq!(audio.len() as u64, file.audio_packets);
        assert!(scan.tracks[1].codec_delay_ns == 0, "no priming in a part");
        if let (Some(first), Some(last)) = (audio.first(), audio.last()) {
            let ticks = last.time - first.time;
            audio_total += tick * u32::try_from(ticks).unwrap() + AAC_FRAME;
        }
    }
    assert_eq!(video_total, FRAMES, "the parts hold every frame");
    let whole = AAC_FRAME * u32::try_from(written.audio_frames).unwrap();
    assert!(
        close(
            audio_total,
            whole,
            Duration::from_millis(u64::try_from(parts.len()).unwrap())
        ),
        "{audio_total:?} for {whole:?}"
    );
    ffprobe_check(&written);
}

#[test]
fn a_split_in_matroska_by_duration_lasts_the_limit_to_the_frame() {
    let folder = TempDir::new("mkv-duration");
    let limits = SplitLimits {
        max_bytes: None,
        max_duration: Some(Duration::from_secs(2)),
    };
    let written = write_split(&folder.0, Container::Mkv, limits);
    let parts = check_parts(&written, &[0, 60, 120, 180, 240]);
    let mut total = Duration::ZERO;
    for data in &parts {
        let scan = scan_matroska(data).unwrap();
        let tick = Duration::from_nanos(scan.timestamp_scale_ns);
        let video: Vec<_> = scan
            .blocks
            .iter()
            .filter(|block| block.track == scan.tracks[0].number)
            .collect();
        let ticks = video.last().unwrap().time - video[0].time;
        let lasts = tick * u32::try_from(ticks).unwrap() + FRAME;
        assert!(
            close(lasts, Duration::from_secs(2), Duration::from_millis(1)),
            "{lasts:?}"
        );
        total += lasts;
    }
    let whole = FRAME * u32::try_from(FRAMES).unwrap();
    assert!(close(total, whole, Duration::from_millis(5)), "{total:?}");
}

#[test]
fn a_taken_part_name_is_never_overwritten() {
    let folder = TempDir::new("taken");
    let taken = folder.0.join("Take 001 part 002.mp4");
    std::fs::write(&taken, b"someone else's").unwrap();
    let limits = SplitLimits {
        max_bytes: None,
        max_duration: Some(Duration::from_secs(5)),
    };
    let written = write_split(&folder.0, Container::FMp4, limits);
    assert_eq!(std::fs::read(&taken).unwrap(), b"someone else's");
    assert_eq!(written.paths.len(), 2);
    assert_eq!(
        written.paths[1].file_name().unwrap().to_string_lossy(),
        "Take 001 part 002 (2).mp4"
    );
    let data = std::fs::read(&written.paths[1]).unwrap();
    assert_eq!(
        scan_fragmented_mp4(&data).unwrap().readable_len,
        data.len() as u64
    );
}

// ---------------------------------------------------------------- ffprobe

/// Whether the check must run (the Linux CI runner installs ffmpeg).
fn required() -> bool {
    std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1")
}

/// Packets ffprobe reads per stream of `path`, by codec type, and the
/// file's duration in seconds; `None` when ffprobe does not run.
fn ffprobe(path: &Path) -> Option<(Vec<(String, u64)>, f64)> {
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_entries",
            "stream=codec_type,nb_read_packets:format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let mut streams = Vec::new();
    let mut duration = None;
    for line in text.lines() {
        match line.trim().split_once(',') {
            Some((kind, packets)) => streams.push((kind.to_owned(), packets.parse().ok()?)),
            None => duration = line.trim().parse().ok(),
        }
    }
    Some((streams, duration?))
}

/// ffprobe reads every packet of every part, and the parts' durations add
/// up to the recording's; prints `SKIPPED` without ffprobe.
fn ffprobe_check(written: &Written) {
    let mut total = 0.0;
    for (path, file) in written.paths.iter().zip(&written.files) {
        let Some((streams, duration)) = ffprobe(path) else {
            assert!(!required(), "ffprobe is required but does not run");
            println!("SKIPPED ffprobe: not on PATH");
            return;
        };
        assert_eq!(
            streams,
            vec![
                ("video".to_owned(), file.video_packets),
                ("audio".to_owned(), file.audio_packets),
            ],
            "{}",
            path.display()
        );
        total += duration;
    }
    let whole = f64::from(u32::try_from(FRAMES).unwrap()) / 30.0;
    let boundaries = f64::from(u32::try_from(written.paths.len() - 1).unwrap());
    assert!(
        (total - whole).abs() <= 0.022 * (boundaries + 1.0),
        "{total} s for {whole} s"
    );
}
