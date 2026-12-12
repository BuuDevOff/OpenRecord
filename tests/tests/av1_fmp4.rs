//! End to end: rav1e encodes, the fragmented MP4 muxer writes a file, and
//! ffprobe decodes every frame of it (ADR-0009, ADR-0010).
//!
//! ffprobe is required when `OPENRECORD_REQUIRE_FFPROBE=1` (the Linux CI
//! runner installs ffmpeg). Without it, the file is still written and its
//! structure checked, and the decode check is reported as skipped.

use std::sync::Arc;
use std::time::Duration;

mod common;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{Container, MuxingPort, TrackConfig, VideoTrackConfig};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};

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
                color_space: ColorSpace::BT709_SDR,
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

    if let Some(report) = common::probe_video(&path) {
        common::assert_decoded(&report, (WIDTH, HEIGHT), 60, 2.0);
        common::assert_bt709_limited(&report);
    }

    // A crash in the middle of the second fragment: the scanner keeps the
    // init segment and the first fragment, and that prefix, copied to a
    // new file, decodes on its own (ADR-0012).
    let data = std::fs::read(&path).expect("read output");
    let cut = &data[..data.len() - 10];
    let scan = scan_fragmented_mp4(cut).expect("recoverable");
    assert_eq!((scan.fragments, scan.samples), (1, 30));
    let recovered = path.with_file_name("av1_fmp4_recovered.mp4");
    std::fs::write(
        &recovered,
        &cut[..usize::try_from(scan.readable_len).unwrap()],
    )
    .unwrap();
    if let Some(report) = common::probe_video(&recovered) {
        common::assert_decoded(&report, (WIDTH, HEIGHT), 30, 1.0);
    }
}
