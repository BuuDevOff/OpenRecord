//! The Media Foundation backend bound to one adapter (ADR-0330): it
//! offers that adapter's hardware MFTs and no other's, and Microsoft's
//! software encoders whatever the adapter. No hardware MFT is opened.

#![cfg(windows)]

use std::sync::Arc;
use std::time::Instant;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoderConfig,
};
use openrecord_encoding::media_foundation::{
    software_choice, MediaFoundationBackend, MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID,
};
use openrecord_media_core::{
    ColorSpace, FrameRate, FrameStorage, PixelFormat, Timestamp, VideoFrame,
};

/// An identifier no adapter has.
const NO_ADAPTER: i64 = 0x7FFF_FFFF_0000_0001;

fn config((width, height): (u32, u32), rate_control: RateControlMode) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: 60,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    }
}

#[test]
fn an_adapter_without_an_encoder_offers_microsofts_only() {
    let backend = MediaFoundationBackend::on_adapter(NO_ADAPTER);
    let entries = backend.inventory().expect("the MFTs are listed");
    assert!(entries.iter().all(|entry| !entry.hardware), "{entries:?}");
    let everywhere = MediaFoundationBackend::new().inventory().unwrap();
    assert_eq!(
        software_choice(&entries, VideoCodec::H264),
        software_choice(&everywhere, VideoCodec::H264)
    );
    let config = config((320, 240), RateControlMode::ConstantQuality { quality: 23 });
    let refused = block_on(
        backend.open_video_encoder(&BackendId::new(MF_HARDWARE_BACKEND_ID), config.clone()),
    );
    assert!(
        matches!(refused, Err(EncoderError::UnsupportedConfig(_))),
        "{refused:?}"
    );
    if software_choice(&entries, VideoCodec::H264).is_none() {
        println!("SKIPPED: no Microsoft software H.264 encoder MFT is registered");
        return;
    }
    let software =
        block_on(backend.open_video_encoder(&BackendId::new(MF_SOFTWARE_BACKEND_ID), config))
            .expect("Microsoft's encoder opens");
    assert_eq!(software.input_storage(), FrameStorage::Cpu);
}

/// How fast Microsoft's software H.264 encoder is, for the size the app
/// gives it: `cargo test -p openrecord-encoding --test mf_adapter_choice
/// -- --ignored --nocapture`.
#[test]
#[ignore = "measures speed; prints figures"]
fn the_speed_of_microsofts_software_encoder() {
    for size in [(1280_u32, 720_u32), (1920, 1080)] {
        for rate in [
            RateControlMode::ConstantQuality { quality: 23 },
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 6_000,
                buffer_ms: 1_000,
            },
        ] {
            let mut encoder =
                block_on(MediaFoundationBackend::new().open_video_encoder(
                    &BackendId::new(MF_SOFTWARE_BACKEND_ID),
                    config(size, rate),
                ))
                .expect("Microsoft's encoder opens");
            // Eight pictures of blocks that move, with grain.
            let pictures: Vec<Arc<[u8]>> = (0..8_usize)
                .map(|index| {
                    let (w, h) = (size.0 as usize, size.1 as usize);
                    let mut seed = 0x9E37_79B9_u32;
                    let luma = (0..w * h).map(|at| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let (x, y) = (at % w + index * 6, at / w + index * 2);
                        let block = u8::try_from((x / 40 * 37 + y / 40 * 91) % 180).unwrap_or(0);
                        block + 20 + u8::try_from(seed >> 29).unwrap_or(0)
                    });
                    let mut data: Vec<u8> = luma.collect();
                    data.resize(w * h * 3 / 2, 128);
                    Arc::from(data)
                })
                .collect();
            let (mut packets, mut times) = (Vec::new(), Vec::new());
            for (time, picture) in (0_i64..150).zip(pictures.iter().cycle()) {
                let frame = VideoFrame::Cpu {
                    format: PixelFormat::Nv12,
                    width: size.0,
                    height: size.1,
                    stride: size.0,
                    data: Arc::clone(picture),
                    color_space: ColorSpace::BT709_SDR,
                    pts: Timestamp::new(time, 30),
                };
                let started = Instant::now();
                encoder.feed(&frame).unwrap();
                encoder.drain(&mut packets).unwrap();
                times.push(started.elapsed());
            }
            times.sort();
            let mean = times.iter().sum::<std::time::Duration>() / 150;
            println!(
                "{size:?} {rate:?}: mean {mean:?}, p95 {:?}, worst {:?}, {} packets",
                times[142],
                times[149],
                packets.len()
            );
        }
    }
}
