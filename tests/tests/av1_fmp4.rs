//! End to end: rav1e encodes, the fragmented MP4 muxer writes a file, and
//! ffprobe decodes every frame of it (ADR-0009, ADR-0010).
//!
//! ffprobe is required when `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI
//! runner installs ffmpeg). Without it, the file is still written and its
//! structure checked, and the decode check is reported as skipped.

use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::Muxer;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;

/// A moving gradient with a moving bright square, in I420.
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let shift = usize::try_from(index).unwrap() * 4;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y) % 200 + 16).unwrap()
            };
        }
    }
    data[w * h..].fill(128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

fn encode() -> (Vec<EncodedPacket>, bytes::Bytes) {
    let config = VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 32 },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    };
    let mut encoder =
        block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config))
            .expect("rav1e opens");
    let mut packets = Vec::new();
    for index in 0..FRAMES {
        let input = frame(index);
        loop {
            match encoder.feed(&input) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                Err(error) => panic!("encode failed: {error}"),
            }
        }
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    let av1c = encoder.codec_config().expect("av1C record");
    (packets, av1c)
}

fn ffprobe_required() -> bool {
    std::env::var("OPENRECORD_REQUIRE_FFPROBE").is_ok_and(|value| value == "1")
}

#[test]
fn rav1e_output_muxed_as_fragmented_mp4_decodes_in_ffprobe() {
    let (packets, av1c) = encode();
    assert_eq!(packets.len(), 60);

    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("av1_fmp4_e2e.mp4");
    let file = std::fs::File::create(&path).expect("create output");
    let mut writer = Muxer::default()
        .open(
            Container::FMp4,
            vec![TrackConfig::Video(VideoTrackConfig {
                codec: VideoCodec::Av1,
                width: WIDTH,
                height: HEIGHT,
                frame_rate: FrameRate::FPS_30,
                timescale: FrameRate::FPS_30.num,
                codec_config: Some(av1c),
            })],
            Box::new(file),
        )
        .expect("open muxer");
    for packet in &packets {
        writer.write_packet(0, packet).expect("write packet");
    }
    let summary = writer.finish().expect("finish");
    drop(writer);

    println!("{}: {summary:?}", path.display());
    assert_eq!(summary.samples, 60);
    assert_eq!(summary.fragments, 2, "one fragment per 30-frame GOP");
    assert_eq!(summary.duration, Duration::from_secs(2));
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        summary.bytes_written
    );

    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height,nb_read_frames,r_frame_rate:format=duration",
            "-of",
            "json",
        ])
        .arg(&path)
        .output();
    let output = match probe {
        Ok(output) => output,
        Err(error) => {
            assert!(
                !ffprobe_required(),
                "ffprobe is required but could not run: {error}"
            );
            println!("SKIPPED decode check: ffprobe is not installed ({error})");
            return;
        }
    };
    assert!(
        output.status.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("ffprobe json");
    println!("ffprobe: {report}");
    let stream = &report["streams"][0];
    assert_eq!(stream["codec_name"], "av1");
    assert_eq!(stream["width"], 160);
    assert_eq!(stream["height"], 90);
    assert_eq!(stream["r_frame_rate"], "30/1");
    assert_eq!(stream["nb_read_frames"], "60", "every frame decodes");
    let duration: f64 = report["format"]["duration"]
        .as_str()
        .and_then(|value| value.parse().ok())
        .expect("format duration");
    assert!((duration - 2.0).abs() < 0.05, "duration {duration}");
}
