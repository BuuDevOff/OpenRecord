//! Golden media files of the muxers (TASK.md 14.3): each container the
//! muxer writes, from the same synthetic packets, must come out byte for
//! byte as the file checked in under `tests/fixtures/golden`.
//!
//! The packets are made here, not encoded: AV1 temporal units with a
//! sequence header on each keyframe, AAC and Opus frames of a few bytes,
//! at fixed times, so the files are a few KB and the same on every
//! platform. The creation time is fixed. A change to any byte the muxer
//! writes (a box, an element, an order, a size, a time) fails the test
//! and shows the first byte that differs; the actual file is left in
//! `CARGO_TARGET_TMPDIR/golden-media` to compare.
//!
//! A deliberate change of the format is checked in with its new golden
//! files: `OPENRECORD_BLESS_GOLDEN=1 cargo test -p openrecord-muxing
//! --test golden_media` writes them, then `git add -f` (the repository
//! ignores media files) and review the change with the commit.
//!
//! Each golden file is also read back with the crate's own readers, and
//! with ffprobe when it is installed, so a golden file is a file players
//! open, not only bytes that did not change.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, SyncWrite, TrackConfig, VideoTrackConfig,
};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{scan_fragmented_mp4, scan_matroska, Muxer};

/// Video frames: one and a half seconds at 30 fps.
const FRAMES: i64 = 45;
/// A keyframe every second.
const GOP: i64 = 30;
/// When every file says it was made: 2027-01-15 08:00:00 UTC.
const CREATED_SECONDS: u64 = 1_800_000_000;
/// `av1C` of an 8-bit 4:2:0 main profile stream.
const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
/// The Opus identification header: stereo, 312 samples of pre-skip,
/// 48 kHz, no gain, mapping family 0.
const OPUS_HEAD: [u8; 19] = [
    b'O', b'p', b'u', b's', b'H', b'e', b'a', b'd', 1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0,
];

fn created() -> std::time::SystemTime {
    UNIX_EPOCH + Duration::from_secs(CREATED_SECONDS)
}

/// A sink whose bytes the test reads after the writer is gone.
#[derive(Debug, Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    fn bytes(&self) -> Vec<u8> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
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
        true
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .rewrite_behind(distance, bytes)
    }
}

// ---------------------------------------------------------------- media

/// An AV1 OBU with its size field.
fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

fn av1_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: 160,
        height: 90,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(Bytes::from_static(&AV1C)),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// Frame `index`: a temporal delimiter, a sequence header on keyframes,
/// and a frame OBU that names the frame.
fn av1_frame(index: i64) -> EncodedPacket {
    let keyframe = index % GOP == 0;
    let mut data = obu(2, &[]);
    if keyframe {
        data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
    }
    data.extend(obu(6, &[u8::try_from(index).unwrap(); 7]));
    let at = FrameRate::FPS_30.pts(index);
    EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: at,
        dts: at,
        is_keyframe: keyframe,
    }
}

fn audio_track(codec: AudioCodec) -> TrackConfig {
    let opus = codec == AudioCodec::Opus;
    TrackConfig::Audio(AudioTrackConfig {
        codec,
        sample_rate: 48_000,
        channels: 2,
        timescale: 48_000,
        codec_config: Some(if opus {
            Bytes::from_static(&OPUS_HEAD)
        } else {
            Bytes::from_static(&[0x11, 0x90])
        }),
        priming_samples: if opus { 312 } else { 1024 },
        frame_samples: if opus { 960 } else { 1024 },
        name: "Program".into(),
        language: *b"eng",
        default: true,
        avg_bitrate: 128_000,
        max_bitrate: 128_000,
    })
}

/// Audio frame `index` of `samples` samples: a few bytes that name it.
fn audio_frame(index: i64, samples: i64, codec: AudioCodec) -> EncodedPacket {
    let data = if codec == AudioCodec::Opus {
        // A 20 ms CELT frame of silence.
        vec![0xFC, 0xFF, 0xFE]
    } else {
        vec![0x21, 0x10, u8::try_from(index % 256).unwrap(), 0x07]
    };
    let at = Timestamp::new(index * samples, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(data),
        pts: at,
        dts: at,
        is_keyframe: true,
    }
}

/// The packets of the tracks, by track, in time order across tracks.
fn packets(audio: Option<AudioCodec>) -> Vec<(usize, EncodedPacket)> {
    let mut out: Vec<(usize, EncodedPacket)> = (0..FRAMES).map(|i| (0, av1_frame(i))).collect();
    if let Some(codec) = audio {
        let samples = if codec == AudioCodec::Opus { 960 } else { 1024 };
        let count = FRAMES * 48_000 / 30 / samples;
        out.extend((0..count).map(|i| (1, audio_frame(i, samples, codec))));
    }
    out.sort_by_key(|(track, packet)| {
        let at = packet.dts;
        (at.ticks * 48_000 / i64::from(at.time_base_hz), *track)
    });
    out
}

/// One golden file: its name, container and audio.
struct Case {
    name: &'static str,
    container: Container,
    audio: Option<AudioCodec>,
}

const CASES: [Case; 6] = [
    Case {
        name: "av1.fmp4.mp4",
        container: Container::FMp4,
        audio: None,
    },
    Case {
        name: "av1-aac.fmp4.mp4",
        container: Container::FMp4,
        audio: Some(AudioCodec::Aac),
    },
    Case {
        name: "av1-aac.mp4",
        container: Container::Mp4,
        audio: Some(AudioCodec::Aac),
    },
    Case {
        name: "av1-aac.mov",
        container: Container::Mov,
        audio: Some(AudioCodec::Aac),
    },
    Case {
        name: "av1-aac.mkv",
        container: Container::Mkv,
        audio: Some(AudioCodec::Aac),
    },
    Case {
        name: "av1-opus.webm",
        container: Container::WebM,
        audio: Some(AudioCodec::Opus),
    },
];

/// The file the muxer writes for `case`.
fn written(case: &Case) -> Vec<u8> {
    let mut tracks = vec![av1_track()];
    if let Some(codec) = case.audio {
        tracks.push(audio_track(codec));
    }
    let sink = Shared::default();
    let muxer = Muxer::new(Duration::from_secs(1)).with_creation_time(created());
    let mut writer = muxer
        .open(case.container, tracks, Box::new(sink.clone()))
        .unwrap_or_else(|error| panic!("{}: the muxer refused: {error}", case.name));
    for (track, packet) in packets(case.audio) {
        writer
            .write_packet(track, &packet)
            .unwrap_or_else(|error| panic!("{}: a packet was refused: {error}", case.name));
    }
    writer.finish().unwrap();
    drop(writer);
    sink.bytes()
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/golden")
}

fn bless() -> bool {
    std::env::var("OPENRECORD_BLESS_GOLDEN").is_ok_and(|value| value == "1")
}

/// Compare `actual` with the golden file of `case`, or write it when
/// blessing.
fn compare(case: &Case, actual: &[u8]) {
    let path = golden_dir().join(case.name);
    if bless() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let golden = std::fs::read(&path).unwrap_or_else(|_| {
        panic!(
            "{}: no golden file; write it with OPENRECORD_BLESS_GOLDEN=1",
            case.name
        )
    });
    if golden == actual {
        return;
    }
    let kept = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("golden-media");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join(case.name), actual).unwrap();
    let first = golden
        .iter()
        .zip(actual)
        .position(|(a, b)| a != b)
        .unwrap_or(golden.len().min(actual.len()));
    panic!(
        "{}: the muxer's bytes changed: {} bytes written, {} in the golden file, first \
         difference at byte {first}; the file written is in CARGO_TARGET_TMPDIR/golden-media",
        case.name,
        actual.len(),
        golden.len()
    );
}

#[test]
fn every_container_matches_its_golden_file() {
    for case in &CASES {
        compare(case, &written(case));
    }
}

#[test]
fn writing_twice_gives_the_same_bytes() {
    for case in &CASES {
        assert_eq!(written(case), written(case), "{}", case.name);
    }
}

/// The golden files read back with this crate's readers: fragments of
/// fragmented MP4, every sample of Matroska and WebM.
#[test]
fn the_golden_files_read_back() {
    for case in &CASES {
        let path = golden_dir().join(case.name);
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() < 32 * 1024, "{} is not small", case.name);
        let samples = packets(case.audio).len();
        match case.container {
            Container::FMp4 => {
                let scan = scan_fragmented_mp4(&bytes).unwrap();
                assert!(
                    scan.fragments >= 2,
                    "{}: {} fragments",
                    case.name,
                    scan.fragments
                );
                assert_eq!(scan.samples, samples as u64, "{}", case.name);
            }
            Container::Mkv | Container::WebM => {
                let scan = scan_matroska(&bytes).unwrap();
                assert_eq!(scan.blocks.len(), samples, "{}", case.name);
                assert_eq!(scan.created, Some(created()), "{}", case.name);
            }
            Container::Mp4 | Container::Mov => {
                assert!(bytes.windows(4).any(|w| w == b"moov"), "{}", case.name);
            }
        }
    }
}

/// ffprobe opens each golden file and finds its streams, when it is
/// installed.
#[test]
fn ffprobe_opens_the_golden_files() {
    let runs = Command::new("ffprobe")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !runs {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFPROBE").as_deref() != Ok("1"),
            "ffprobe is required but does not run"
        );
        println!("SKIPPED ffprobe_opens_the_golden_files: ffprobe is not on PATH");
        return;
    }
    for case in &CASES {
        let path = golden_dir().join(case.name);
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{}: {stderr}", case.name);
        let codecs: Vec<String> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(|line| line.trim().to_owned())
            .collect();
        let mut expected = vec!["av1".to_owned()];
        if let Some(codec) = case.audio {
            expected.push(
                if codec == AudioCodec::Opus {
                    "opus"
                } else {
                    "aac"
                }
                .to_owned(),
            );
        }
        assert_eq!(codecs, expected, "{}", case.name);
    }
}
