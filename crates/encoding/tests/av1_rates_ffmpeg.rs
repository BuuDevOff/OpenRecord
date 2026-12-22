//! The software AV1 encoder at each rate control the app sets, decoded
//! back by ffmpeg (TASK.md 7.3): every picture once, in order, close to
//! the one fed, at a bitrate near the one asked. Without ffmpeg on
//! `PATH` the test prints `SKIPPED`.

use std::process::Command;
use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoderConfig,
};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 96;
const FPS: u32 = 30;
const FRAMES: u32 = 30;

fn config(rate_control: RateControlMode) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate { num: FPS, den: 1 },
        color_space: ColorSpace::BT709_SDR,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: FPS / 2,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

/// The I420 picture of frame `index`: a ramp with grain and a square that
/// moves.
fn picture(index: u32) -> Vec<u8> {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut data = vec![128_u8; w * h * 3 / 2];
    let square = (index as usize * 2) % (w - 24);
    for y in 0..h {
        for x in 0..w {
            let mut hash = u32::try_from(x * 31 + y * 1_009).unwrap() ^ index.wrapping_mul(7_919);
            hash = hash.wrapping_mul(0x2C1B_3C6D) >> 24;
            data[y * w + x] = if (square..square + 24).contains(&x) && (36..60).contains(&y) {
                235
            } else {
                u8::try_from(40 + x * 120 / w + y * 40 / h + (hash as usize % 12)).unwrap()
            };
        }
    }
    data
}

fn encode(rate_control: RateControlMode) -> Vec<EncodedPacket> {
    let backend = BackendId::new(RAV1E_BACKEND_ID);
    let mut encoder =
        block_on(Rav1eBackend.open_video_encoder(&backend, config(rate_control))).expect("open");
    let mut packets = Vec::new();
    for index in 0..FRAMES {
        let frame = VideoFrame::Cpu {
            format: PixelFormat::I420,
            width: WIDTH,
            height: HEIGHT,
            stride: WIDTH,
            data: Arc::from(picture(index)),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(i64::from(index), FPS),
        };
        encoder.feed(&frame).expect("feed");
        encoder.drain(&mut packets).expect("drain");
    }
    encoder.flush(&mut packets).expect("flush");
    packets
}

/// The packets in an IVF file.
fn ivf(packets: &[EncodedPacket]) -> Vec<u8> {
    let mut out = b"DKIF\0\0\x20\0AV01".to_vec();
    out.extend_from_slice(&u16::try_from(WIDTH).unwrap().to_le_bytes());
    out.extend_from_slice(&u16::try_from(HEIGHT).unwrap().to_le_bytes());
    for number in [FPS, 1, u32::try_from(packets.len()).unwrap(), 0] {
        out.extend_from_slice(&number.to_le_bytes());
    }
    for packet in packets {
        out.extend_from_slice(&u32::try_from(packet.data.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&packet.pts.ticks.to_le_bytes());
        out.extend_from_slice(&packet.data);
    }
    out
}

fn decode(packets: &[EncodedPacket], name: &str) -> Vec<Vec<u8>> {
    let dir = std::env::temp_dir().join(format!("openrecord-av1-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    let (stream, raw) = (dir.join("stream.ivf"), dir.join("decoded.yuv"));
    std::fs::write(&stream, ivf(packets)).expect("write the stream");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-y", "-i"])
        .arg(&stream)
        .args(["-fps_mode", "passthrough", "-f", "rawvideo"])
        .args(["-pix_fmt", "yuv420p"])
        .arg(&raw)
        .output()
        .expect("ffmpeg runs");
    let decoded = std::fs::read(&raw).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let size = (WIDTH * HEIGHT * 3 / 2) as usize;
    decoded.chunks_exact(size).map(<[u8]>::to_vec).collect()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let error: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2))
        .sum();
    let mean = error / f64::from(u32::try_from(a.len()).unwrap());
    10.0 * (255.0_f64 * 255.0 / mean.max(1e-9)).log10()
}

#[test]
fn every_rate_control_of_the_software_encoder_decodes_in_ffmpeg() {
    let present = Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !present {
        println!("SKIPPED: ffmpeg is not on PATH");
        return;
    }
    let bitrates = [
        (
            "cbr",
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 300,
                buffer_ms: 1_000,
            },
        ),
        (
            "vbr",
            RateControlMode::VariableBitrate {
                average_kbps: 300,
                max_kbps: 600,
            },
        ),
    ];
    let qualities = [
        ("cq", RateControlMode::ConstantQuality { quality: 30 }),
        ("cqp", RateControlMode::ConstantQuantization { qp: 30 }),
    ];
    for (name, rate) in bitrates.into_iter().chain(qualities) {
        let packets = encode(rate);
        assert_eq!(packets.len(), FRAMES as usize, "{name}: one per frame");
        let bytes: usize = packets.iter().map(|packet| packet.data.len()).sum();
        let kbps = f64::from(u32::try_from(bytes).unwrap()) * 8.0 * f64::from(FPS)
            / f64::from(FRAMES)
            / 1_000.0;
        let decoded = decode(&packets, name);
        assert_eq!(decoded.len(), FRAMES as usize, "{name}: every picture");
        let mut worst = f64::INFINITY;
        for (index, seen) in decoded.iter().enumerate() {
            let index = u32::try_from(index).unwrap();
            let db = psnr(&picture(index), seen);
            assert!(
                index + 1 == FRAMES || db > psnr(&picture(index + 1), seen),
                "{name}: picture {index} is the next one"
            );
            worst = worst.min(db);
        }
        println!("AV1 {name}: {kbps:.0} kbit/s, worst PSNR {worst:.1} dB");
        assert!(worst > 22.0, "{name}: {worst:.1} dB");
        if name == "cbr" || name == "vbr" {
            assert!((120.0..=600.0).contains(&kbps), "{name}: {kbps:.0} kbit/s");
        }
    }
}
