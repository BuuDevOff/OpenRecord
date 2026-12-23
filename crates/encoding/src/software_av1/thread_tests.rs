//! The threads the user gives rav1e (ADR-0345): what comes out is as
//! complete on any number of them, and one gives the very stream rav1e
//! makes when it chooses.

use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::encoding::GopConfig;
use openrecord_media_core::{ColorSpace, FrameRate};

use super::*;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const RATE: FrameRate = FrameRate::FPS_30;

/// The recordings' own settings on the software path.
fn config() -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 30 },
        gop: GopConfig {
            keyframe_interval_frames: 60,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

fn picture(index: u32) -> VideoFrame {
    let mut data = Vec::with_capacity((WIDTH * HEIGHT * 3 / 2) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let value = 16 + ((x + index * 4) / 3 + y / 2 + (x * y) / 97 % 32) % 220;
            data.push(u8::try_from(value).unwrap());
        }
    }
    data.resize((WIDTH * HEIGHT * 3 / 2) as usize, 128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: RATE.pts(i64::from(index)),
    }
}

fn encoded(threads: Option<u8>, frames: u32) -> Vec<EncodedPacket> {
    let port = ThreadedRav1e {
        threads: threads.and_then(NonZeroU8::new),
    };
    let id = BackendId::new(RAV1E_BACKEND_ID);
    let mut encoder = block_on(port.open_video_encoder(&id, config())).expect("a session");
    let mut packets = Vec::new();
    for index in 0..frames {
        encoder.feed(&picture(index)).expect("a frame taken");
        encoder.drain(&mut packets).expect("drained");
    }
    encoder.flush(&mut packets).expect("flushed");
    packets
}

#[test]
fn every_thread_count_gives_every_picture_in_order_from_a_keyframe() {
    const FRAMES: u32 = 3;
    let chosen_by_rav1e = encoded(None, FRAMES);
    for threads in [Some(1), Some(2), Some(64)] {
        let packets = encoded(threads, FRAMES);
        let times: Vec<Timestamp> = packets.iter().map(|packet| packet.pts).collect();
        let expected: Vec<Timestamp> = (0..i64::from(FRAMES)).map(|n| RATE.pts(n)).collect();
        assert_eq!(times, expected, "{threads:?}");
        assert!(packets[0].is_keyframe, "{threads:?}");
        assert!(packets.iter().all(|packet| !packet.data.is_empty()));
        let same = packets
            .iter()
            .zip(&chosen_by_rav1e)
            .all(|(ours, theirs)| ours.data == theirs.data);
        // More threads cut the picture into tiles, which is how they are
        // used at all; one keeps it whole, as rav1e does by itself.
        assert_eq!(
            same,
            threads.is_none_or(|threads| threads == 1),
            "{threads:?}"
        );
    }
}

#[test]
fn a_picture_has_a_tile_for_each_thread_down_to_a_smallest_one() {
    let tiles_of = |threads, width, height| tiles(NonZeroU8::new(threads).unwrap(), width, height);
    assert_eq!(tiles_of(1, 640, 360), 1);
    assert_eq!(tiles_of(4, 640, 360), 4);
    assert_eq!(tiles_of(64, 640, 360), 9, "no smaller tile");
    assert_eq!(tiles_of(8, 128, 72), 1);
    assert_eq!(tiles_of(16, 7_680, 4_320), 16);
}

#[test]
fn another_backend_is_refused() {
    let port = ThreadedRav1e::default();
    let other = BackendId::new("other");
    assert!(block_on(port.open_video_encoder(&other, config())).is_err());
}

/// By hand, on an idle machine: what the threads change (ADR-0345).
#[test]
#[ignore = "measures speed: run by hand"]
fn how_fast_each_thread_count_is() {
    for threads in [None, Some(1), Some(2), Some(4), Some(8)] {
        let start = std::time::Instant::now();
        let packets = encoded(threads, 90);
        let bytes: usize = packets.iter().map(|packet| packet.data.len()).sum();
        let speed = 90.0 / start.elapsed().as_secs_f64();
        println!("{threads:?}: {speed:.0} fps, {bytes} bytes");
    }
}
