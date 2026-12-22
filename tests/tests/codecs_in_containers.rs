//! Real encoder output in every container that takes its codec
//! (TASK.md 7.1c.2 and 7.5j, ADR-0070, ADR-0324), read and decoded by
//! ffprobe where it is installed (required on the Linux CI runner):
//!
//! - the committed NVENC clips (`tests/fixtures/nvenc`), H.264 and HEVC,
//!   in fragmented MP4, classic MP4, MOV and Matroska, on every platform;
//!   no NVIDIA GPU is asked for anything;
//! - VP8 and VP9 from the Microsoft encoder of the VP9 Video Extensions
//!   in Matroska and WebM, on Windows. Without the extension the test
//!   prints `SKIPPED`.

#[allow(dead_code)]
mod common;

use std::path::{Path, PathBuf};

use bytes::Bytes;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_muxing::Muxer;
use openrecord_tests::fmp4;

/// A folder removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-codecs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a scratch folder");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the first box of type `kind` holds: its size, type, then content.
fn first_box(file: &[u8], kind: [u8; 4]) -> Vec<u8> {
    let at = file
        .windows(4)
        .position(|name| name == kind)
        .expect("the box");
    let size = u32::from_be_bytes(file[at - 4..at].try_into().unwrap()) as usize;
    file[at + 4..at - 4 + size].to_vec()
}

fn track(
    codec: VideoCodec,
    size: (u32, u32),
    timescale: u32,
    record: Option<Bytes>,
) -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec,
        width: size.0,
        height: size.1,
        frame_rate: FrameRate::FPS_30,
        timescale,
        codec_config: record,
        color_space: ColorSpace::BT709_SDR,
    })
}

/// `packets` written as `container` into `folder`.
fn write(
    folder: &Path,
    container: Container,
    track: TrackConfig,
    packets: &[EncodedPacket],
) -> PathBuf {
    let path = folder.join(format!("{container:?}.media"));
    let file = std::fs::File::create(&path).expect("create the file");
    let mut writer = Muxer::default()
        .open(container, vec![track], Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for packet in packets {
        writer.write_packet(0, packet).expect("write a packet");
    }
    let summary = writer.finish().expect("finish");
    assert_eq!(summary.samples, packets.len() as u64, "{container:?}");
    path
}

#[test]
fn nvenc_clips_are_written_in_every_container_that_takes_them() {
    let scratch = Scratch::new("nvenc");
    for (clip, codec, name) in [
        ("h264_256x144_10f.mp4", VideoCodec::H264, "h264"),
        ("hevc_256x144_10f.mp4", VideoCodec::Hevc, "hevc"),
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/nvenc")
            .join(clip);
        let clip = std::fs::read(source).expect("the clip");
        let movie = fmp4::read(&clip).expect("read it");
        let read = &movie.tracks[0];
        let time = |ticks: i64| Timestamp::new(ticks, read.timescale);
        let packets: Vec<EncodedPacket> = read
            .samples
            .iter()
            .map(|sample| {
                let decoded = i64::try_from(sample.decode_time).expect("a time");
                EncodedPacket {
                    video_codec: Some(codec),
                    framing: PacketFraming::LengthPrefixed4,
                    data: Bytes::from(sample.data.clone()),
                    pts: time(decoded + sample.composition_offset),
                    dts: time(decoded),
                    is_keyframe: sample.sync,
                }
            })
            .collect();
        assert_eq!(packets.len(), 10);
        let kind = if codec == VideoCodec::H264 {
            b"avcC"
        } else {
            b"hvcC"
        };
        let record = Some(Bytes::from(first_box(&clip, *kind)));
        let track = track(codec, (256, 144), read.timescale, record);
        for container in [
            Container::FMp4,
            Container::Mp4,
            Container::Mov,
            Container::Mkv,
        ] {
            let path = write(&scratch.0, container, track.clone(), &packets);
            if let Some(report) = common::probe_video(&path) {
                common::assert_decoded_codec(&report, name, (256, 144), 10, 10.0 / 30.0);
                common::assert_bt709_limited(&report);
            }
        }
        let refused = Muxer::default().open(
            Container::WebM,
            vec![track],
            Box::new(Vec::<u8>::new()) as _,
        );
        assert!(refused.is_err(), "WebM takes no {name}");
    }
}

#[cfg(windows)]
#[test]
fn vp8_and_vp9_from_media_foundation_are_written_in_matroska_and_webm() {
    use std::sync::Arc;

    use futures::executor::block_on;
    use openrecord_application::ports::encoding::{
        BackendId, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
        VideoEncoderConfig,
    };
    use openrecord_encoding::media_foundation::software_choice;
    use openrecord_encoding::{MediaFoundationBackend, MF_SOFTWARE_BACKEND_ID};
    use openrecord_media_core::{PixelFormat, VideoFrame};

    const SIZE: (u32, u32) = (320, 180);
    let backend = MediaFoundationBackend::new();
    let entries = backend.inventory().expect("list the encoder MFTs");
    let scratch = Scratch::new("vpx");
    for (codec, name) in [(VideoCodec::Vp8, "vp8"), (VideoCodec::Vp9, "vp9")] {
        if software_choice(&entries, codec).is_none() {
            println!("SKIPPED {name}: the VP9 Video Extensions are not installed");
            continue;
        }
        let config = VideoEncoderConfig {
            codec,
            input_pixel_format: PixelFormat::Nv12,
            width: SIZE.0,
            height: SIZE.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantBitrate {
                bitrate_kbps: 800,
                buffer_ms: 1_000,
            },
            gop: GopConfig {
                keyframe_interval_frames: 15,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
        };
        let mut encoder =
            block_on(backend.open_video_encoder(&BackendId::new(MF_SOFTWARE_BACKEND_ID), config))
                .expect("open the encoder");
        let mut packets = Vec::new();
        for index in 0..45_u32 {
            let luma = (SIZE.0 * SIZE.1) as usize;
            let data: Vec<u8> = (0..luma * 3 / 2)
                .map(|at| {
                    if at < luma {
                        u8::try_from(16 + (at + index as usize * 5) % 200).unwrap()
                    } else {
                        128
                    }
                })
                .collect();
            let frame = VideoFrame::Cpu {
                format: PixelFormat::Nv12,
                width: SIZE.0,
                height: SIZE.1,
                stride: SIZE.0,
                data: Arc::from(data),
                color_space: ColorSpace::BT709_SDR,
                pts: Timestamp::new(i64::from(index), 30),
            };
            encoder.feed(&frame).expect("feed");
            encoder.drain(&mut packets).expect("drain");
        }
        encoder.flush(&mut packets).expect("flush");
        for container in [Container::Mkv, Container::WebM] {
            let track = track(codec, SIZE, 30, encoder.codec_config());
            let path = write(&scratch.0, container, track, &packets);
            if let Some(report) = common::probe_video(&path) {
                common::assert_decoded_codec(&report, name, SIZE, 45, 1.5);
            }
        }
    }
}
