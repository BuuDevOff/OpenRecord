//! A replay saved from the replay buffer (TASK.md 8.3, ADR-0121) through
//! this crate's muxer into a real file, read back with this crate's
//! scanners: fragmented MP4 and Matroska hold every packet of the
//! snapshot, start on a video keyframe at zero and span what the buffer
//! held.
//!
//! The packets are synthetic AV1 temporal units and AAC frames: what the
//! containers carry, not pictures or sound a decoder would accept.

use std::path::PathBuf;
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxSink, TrackConfig, VideoTrackConfig,
};
use openrecord_application::services::replay_buffer::{ReplayBuffer, ReplayClip, ReplaySettings};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::{scan_fragmented_mp4, scan_matroska, Muxer};

/// Frames per GOP: one second at 30 fps.
const GOP: i64 = 30;
/// Frames pushed: ten seconds.
const FRAMES: i64 = 300;
/// The replay length.
const SECONDS: u32 = 3;
const AV1C: [u8; 4] = [0x81, 0x00, 0x0C, 0x00];
const ASC: [u8; 2] = [0x11, 0x90];

/// An AV1 OBU of `kind` with its size field.
fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

/// Video frame `index`: a temporal delimiter, a sequence header on
/// keyframes, then a frame OBU.
fn frame(index: i64) -> EncodedPacket {
    let keyframe = index % GOP == 0;
    let mut data = obu(2, &[]);
    if keyframe {
        data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
    }
    data.extend(obu(6, &[u8::try_from(index % 251).unwrap(); 120]));
    EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: FrameRate::FPS_30.pts(index),
        dts: FrameRate::FPS_30.pts(index),
        is_keyframe: keyframe,
    }
}

/// AAC frame `index` at 48 kHz.
fn aac(index: i64) -> EncodedPacket {
    let at = Timestamp::new(index * 1024, 48_000);
    EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![0x21, u8::try_from(index % 256).unwrap(), 0xA0, 0xA1]),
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

/// A buffer of [`SECONDS`] fed ten seconds of video and audio, the audio
/// arriving a little behind the video, as the fan-out receives it.
fn filled() -> ReplayBuffer {
    let buffer =
        ReplayBuffer::new(ReplaySettings::new(SECONDS, ReplaySettings::DEFAULT_MAX_BYTES).unwrap());
    buffer.begin(tracks()).unwrap();
    let mut next_audio = 0;
    for index in 0..FRAMES {
        buffer.push(0, &frame(index));
        let behind = (index + 1) * 1_600 - 3_200;
        while (next_audio + 1) * 1024 <= behind {
            buffer.push(1, &aac(next_audio));
            next_audio += 1;
        }
    }
    buffer
}

/// A file of its own in the temporary folder, removed when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new(extension: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-replay-{}-{:?}.{extension}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        Self(path)
    }

    fn sink(&self) -> MuxSink {
        Box::new(std::fs::File::create(&self.0).unwrap())
    }

    fn read(&self) -> Vec<u8> {
        std::fs::read(&self.0).unwrap()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn count(clip: &ReplayClip, track: usize) -> usize {
    clip.packets()
        .iter()
        .filter(|(index, _)| *index == track)
        .count()
}

#[test]
fn a_replay_saved_as_fragmented_mp4_reads_back_whole() {
    let buffer = filled();
    let clip = buffer.snapshot().unwrap();
    let held = Duration::from_secs(u64::from(SECONDS));
    assert!(clip.duration() >= held, "{:?}", clip.duration());
    assert!(clip.duration() <= held + Duration::from_secs(1));
    assert_eq!(count(&clip, 0), usize::try_from(3 * GOP).unwrap());

    let file = TempFile::new("mp4");
    let (summary, _) = clip
        .write(&Muxer::default(), Container::FMp4, file.sink())
        .unwrap();
    let data = file.read();
    assert_eq!(summary.bytes_written, data.len() as u64);
    let scan = scan_fragmented_mp4(&data).unwrap();
    assert_eq!(scan.readable_len, data.len() as u64, "every box is whole");
    assert_eq!(scan.samples, clip.packets().len() as u64, "every packet");
    assert!(scan.fragments >= 2, "{scan:?}");
    let duration = scan.duration.expect("per-sample durations");
    let gap = duration.abs_diff(clip.duration());
    assert!(
        gap <= Duration::from_millis(100),
        "{duration:?} for {clip:?}"
    );
}

#[test]
fn a_replay_saved_as_matroska_reads_back_whole() {
    let buffer = filled();
    let clip = buffer.snapshot().unwrap();

    let file = TempFile::new("mkv");
    clip.write(&Muxer::default(), Container::Mkv, file.sink())
        .unwrap();
    let data = file.read();
    let scan = scan_matroska(&data).unwrap();
    assert_eq!(scan.readable_len, data.len(), "every element is whole");
    assert_eq!(scan.tracks.len(), 2);
    assert_eq!(scan.tracks[0].track_type, 1, "video first");
    assert_eq!(scan.tracks[1].track_type, 2, "then the audio");
    assert_eq!(scan.blocks.len(), clip.packets().len(), "every packet");

    let video: Vec<_> = scan
        .blocks
        .iter()
        .filter(|block| block.track == scan.tracks[0].number)
        .collect();
    assert_eq!(video.len(), count(&clip, 0));
    assert!(video[0].keyframe, "the replay starts on a keyframe");
    assert_eq!(video[0].time, 0, "from zero");
    let keyframes = video.iter().filter(|block| block.keyframe).count();
    assert_eq!(keyframes, 3, "three whole GOPs");

    let audio: Vec<_> = scan
        .blocks
        .iter()
        .filter(|block| block.track == scan.tracks[1].number)
        .collect();
    assert_eq!(audio.len(), count(&clip, 1));
    let tick = Duration::from_nanos(scan.timestamp_scale_ns);
    let first_audio = tick * u32::try_from(audio[0].time).unwrap();
    // The first AAC frame that plays at or after the keyframe.
    assert!(
        first_audio < Duration::from_micros(21_334),
        "{first_audio:?}"
    );
}

/// Packets ffprobe reads per stream of `path`, by codec type, or `None`
/// when ffprobe does not run.
fn ffprobe_packets(path: &std::path::Path) -> Option<Vec<(String, usize)>> {
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_entries",
            "stream=codec_type,nb_read_packets",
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
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| {
                let (kind, packets) = line.trim().split_once(',')?;
                Some((kind.to_owned(), packets.parse().ok()?))
            })
            .collect(),
    )
}

#[test]
fn ffprobe_reads_every_packet_of_a_saved_replay() {
    let clip = filled().snapshot().unwrap();
    let expected = vec![
        ("video".to_owned(), count(&clip, 0)),
        ("audio".to_owned(), count(&clip, 1)),
    ];
    for (container, extension) in [(Container::FMp4, "mp4"), (Container::Mkv, "mkv")] {
        let file = TempFile::new(&format!("probe.{extension}"));
        clip.write(&Muxer::default(), container, file.sink())
            .unwrap();
        let Some(streams) = ffprobe_packets(&file.0) else {
            println!(
                "SKIPPED ffprobe_reads_every_packet_of_a_saved_replay: ffprobe is not on PATH"
            );
            return;
        };
        assert_eq!(streams, expected, "{container:?}");
    }
}
