//! What NVENC encodes on Linux from frames in CPU memory, decoded again by
//! ffmpeg (ADR-0401): the pictures with their colours, their times, the
//! keyframes and the bitrate.
//!
//! The checks are those of `tests/tests/nvenc_clips_live.rs` on Windows, with
//! its moving bar and its noise. The bar is drawn on two colours here, and
//! the frames have padded rows, since the copy into the driver's buffer is
//! what differs. The files stay in the target's temporary folder.

#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{ContainerWriter, VideoTrackConfig};
use openrecord_application::ports::system_capabilities::{EncoderCapabilities, NvencPresence};
use openrecord_media_core::{ColorSpace, FrameRate, FrameStorage, PixelFormat, VideoFrame};
use openrecord_muxing::Fmp4Writer;
use openrecord_nvenc::cuda::CudaDevice;
use openrecord_nvenc::{NvencBackend, NvencDriverProbe, NVENC_BACKEND_ID};

const RATE: FrameRate = FrameRate::FPS_30;
const FRAMES: i64 = 60;
/// Bytes after each row, of a value no picture shows.
const PADDING: u32 = 24;
const PADDED: u8 = 200;
const BACKGROUND: u8 = 40;
const BAR: u8 = 220;
/// Cb and Cr of the left and right halves.
const COLOURS: [[u8; 2]; 2] = [[90, 170], [170, 100]];

fn backend() -> NvencBackend {
    let device = CudaDevice::create(None).expect("an NVIDIA card");
    println!("on {}", device.name());
    NvencBackend::new(device)
}

fn config(codec: VideoCodec, (width, height): (u32, u32), b_frames: u8) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: RATE,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 4_000,
            buffer_ms: 1_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: b_frames,
            ..GopConfig::streaming_default(30)
        },
        preset: QualityPreset::Balanced,
        latency: if b_frames == 0 {
            LatencyMode::LowLatency
        } else {
            LatencyMode::HighQuality
        },
    }
}

fn open(backend: &NvencBackend, config: VideoEncoderConfig) -> Box<dyn VideoEncoder + Send> {
    block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), config))
        .expect("an encoder")
}

fn bar_width(width: u32) -> u32 {
    (width / 16) & !1
}

fn bar_left(width: u32, index: i64) -> u32 {
    let travel = i64::from(width - bar_width(width));
    u32::try_from(index * travel / (FRAMES - 1)).unwrap() & !1
}

fn nv12(
    (width, height): (u32, u32),
    index: i64,
    luma: impl Fn(u32, u32) -> u8,
    chroma: impl Fn(u32, u32) -> [u8; 2],
) -> VideoFrame {
    let stride = width + PADDING;
    let mut data = Vec::with_capacity((stride * height * 3 / 2) as usize);
    let pad = |data: &mut Vec<u8>| data.extend([PADDED; PADDING as usize]);
    for y in 0..height {
        data.extend((0..width).map(|x| luma(x, y)));
        pad(&mut data);
    }
    for y in 0..height / 2 {
        data.extend((0..width / 2).flat_map(|x| chroma(x * 2, y * 2)));
        pad(&mut data);
    }
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width,
        height,
        stride,
        data: data.into(),
        color_space: ColorSpace::BT709_SDR,
        pts: RATE.pts(index),
    }
}

/// A bright bar that moves right, over two colours.
fn bar(size: (u32, u32), index: i64) -> VideoFrame {
    let left = bar_left(size.0, index);
    let bar = left..left + bar_width(size.0);
    nv12(
        size,
        index,
        |x, _| if bar.contains(&x) { BAR } else { BACKGROUND },
        |x, _| COLOURS[usize::from(x >= size.0 / 2)],
    )
}

/// Noise, different for each `index`: the RGB noise of the Windows test in
/// BT.709 limited range, so that the bitrates compare.
fn noise((width, height): (u32, u32), index: i64) -> VideoFrame {
    let mut state =
        0x9E37_79B9_7F4A_7C15_u64 ^ index.unsigned_abs().wrapping_mul(0xD6E8_FEB8_6659_FD93);
    let pixels: Vec<[f32; 3]> = (0..width * height)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let [b, g, r, ..] = state.to_le_bytes();
            [r, g, b].map(f32::from)
        })
        .collect();
    let at = |x: u32, y: u32| pixels[(y * width + x) as usize];
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 16 to 240.
    let byte = |value: f32| value.round() as u8;
    nv12(
        (width, height),
        index,
        |x, y| {
            let [r, g, b] = at(x, y);
            byte(16.0 + 0.1826 * r + 0.6142 * g + 0.0620 * b)
        },
        |x, y| {
            let [r, g, b] = [0, 1, 2].map(|channel| {
                let four = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
                four.iter().map(|pixel| pixel[channel]).sum::<f32>() / 4.0
            });
            [
                byte(128.0 - 0.1006 * r - 0.3386 * g + 0.4392 * b),
                byte(128.0 + 0.4392 * r - 0.3989 * g - 0.0403 * b),
            ]
        },
    )
}

fn folder() -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nvenc_linux");
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn write_mp4(
    path: &Path,
    config: &VideoEncoderConfig,
    record: bytes::Bytes,
    packets: &[EncodedPacket],
) {
    let track = VideoTrackConfig {
        codec: config.codec,
        width: config.width,
        height: config.height,
        frame_rate: RATE,
        timescale: RATE.num,
        codec_config: Some(record),
        color_space: ColorSpace::BT709_SDR,
    };
    let file = std::fs::File::create(path).unwrap();
    let mut writer = Fmp4Writer::new(file, track, Duration::from_secs(2)).unwrap();
    for packet in packets {
        writer.write_packet(0, packet).unwrap();
    }
    writer.finish().unwrap();
}

fn output(command: &mut Command) -> Vec<u8> {
    let output = command.output().expect("ffmpeg is installed");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && errors.is_empty(), "{errors}");
    output.stdout
}

/// Every picture ffmpeg decodes from `path`, as packed NV12.
fn decoded(path: &Path) -> Vec<u8> {
    output(
        Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            .args([
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "nv12",
                "-f",
                "rawvideo",
                "-",
            ]),
    )
}

/// The time in seconds of each picture ffprobe decodes, in display order,
/// and whether it is a keyframe.
fn times(path: &Path) -> Vec<(f64, bool)> {
    let text = output(
        Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
            .args([
                "frame=key_frame,best_effort_timestamp_time",
                "-of",
                "csv=p=0",
            ])
            .arg(path),
    );
    String::from_utf8(text)
        .unwrap()
        .lines()
        .map(|line| {
            let mut fields = line.trim_end_matches(',').split(',');
            let key = fields.next() == Some("1");
            (fields.next().unwrap().parse().unwrap(), key)
        })
        .collect()
}

fn close(found: u8, wanted: u8, by: u8, what: &str) {
    assert!(
        found.abs_diff(wanted) <= by,
        "{what}: {found}, not {wanted}"
    );
}

fn check_pictures(path: &Path, (width, height): (u32, u32)) {
    let (w, h) = (width as usize, height as usize);
    let pictures = decoded(path);
    let size = w * h * 3 / 2;
    assert_eq!(pictures.len(), size * usize::try_from(FRAMES).unwrap());
    let mut worst = 0;
    for (index, picture) in (0..).zip(pictures.chunks(size)) {
        let left = bar_left(width, index);
        let right = left + bar_width(width) - 1;
        for y in [0, h / 4, h / 2, h - 1] {
            let row = &picture[y * w..][..w];
            let bright = |x: &u8| *x > 130;
            let first = u32::try_from(row.iter().position(bright).expect("a bar")).unwrap();
            let last = u32::try_from(row.iter().rposition(bright).unwrap()).unwrap();
            let error = first.abs_diff(left).max(last.abs_diff(right));
            worst = worst.max(error);
            assert!(
                error <= (width / 256).max(2),
                "picture {index} row {y}: bar at {first}..={last}, not {left}..={right}"
            );
        }
        // Both planes, their first and last rows, on each side.
        for y in [0, h / 4, h / 2 - 1] {
            let row = &picture[(h + y) * w..][..w];
            for (x, colour) in [((w / 4) & !1, COLOURS[0]), ((w * 3 / 4) & !1, COLOURS[1])] {
                close(row[x], colour[0], 12, &format!("Cb {index} at {x},{y}"));
                close(row[x + 1], colour[1], 12, &format!("Cr {index} at {x},{y}"));
            }
        }
    }
    println!("  bar edges within {worst} px on every picture, colours in place");
}

fn check_times(path: &Path) {
    let times = times(path);
    assert_eq!(times.len(), usize::try_from(FRAMES).unwrap());
    let start = times[0].0;
    for (index, (time, _)) in (0_u32..).zip(&times) {
        let wanted = f64::from(index) / 30.0;
        assert!((time - start - wanted).abs() < 0.001, "{index}: {time}");
    }
    let keys: Vec<usize> = (0..times.len()).filter(|index| times[*index].1).collect();
    assert_eq!(keys, [0, 30], "a keyframe every 30 pictures");
    println!("  one picture each 1/30 s, keyframes at {keys:?}");
}

#[test]
#[ignore = "needs an NVIDIA card with its Linux driver, and ffmpeg"]
fn clips_decode_to_the_pictures_that_went_in_live() {
    let backend = backend();
    assert!(matches!(
        NvencDriverProbe.nvenc(),
        NvencPresence::Present { api } if api >= (13, 0)
    ));
    for (codec, size, b_frames) in [
        (VideoCodec::H264, (256, 144), 0),
        (VideoCodec::H264, (1920, 1080), 2),
        (VideoCodec::H264, (854, 482), 0),
        (VideoCodec::Hevc, (256, 144), 2),
        (VideoCodec::Hevc, (1920, 1080), 0),
    ] {
        let config = config(codec, size, b_frames);
        let mut encoder = open(&backend, config.clone());
        assert_eq!(encoder.input_storage(), FrameStorage::Cpu);
        let mut packets = Vec::new();
        for index in 0..FRAMES {
            encoder.feed(&bar(size, index)).unwrap();
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        assert_eq!(packets.len(), usize::try_from(FRAMES).unwrap());
        let ordered = packets.is_sorted_by_key(|packet| packet.pts.ticks);
        assert_eq!(ordered, b_frames == 0);
        let path = folder().join(format!("{codec:?}_{}x{}_b{b_frames}.mp4", size.0, size.1));
        write_mp4(&path, &config, encoder.codec_config().unwrap(), &packets);
        println!("{codec:?} {}x{}, {b_frames} B-frames:", size.0, size.1);
        check_pictures(&path, size);
        check_times(&path);
    }
}

fn kbps(packets: &[EncodedPacket], pictures: u32) -> f64 {
    let bytes: usize = packets.iter().map(|packet| packet.data.len()).sum();
    f64::from(u32::try_from(bytes).unwrap()) * 8.0 * 30.0 / f64::from(pictures) / 1000.0
}

/// 6 s at each rate, with the tolerance of the Windows test: one buffer
/// and one picture over the whole.
#[test]
#[ignore = "needs an NVIDIA card with its Linux driver"]
fn the_bitrate_asked_for_is_spent_on_noise_live() {
    const SIZE: (u32, u32) = (640, 360);
    const PHASE: u32 = 180;
    let slack = (0.25 + 1.0 / 30.0) / 6.0;
    let cbr = |bitrate_kbps| RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 250,
    };
    let quality = RateControlMode::ConstantQuality { quality: 23 };
    let backend = backend();
    let pictures: Vec<_> = (0..PHASE).map(|index| noise(SIZE, index.into())).collect();
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        let phase = |encoder: &mut Box<dyn VideoEncoder + Send>, start: u32| {
            let mut packets = Vec::new();
            for (index, picture) in (start..).zip(&pictures) {
                let picture = picture.with_pts(RATE.pts(index.into()));
                encoder.feed(&picture).unwrap();
                encoder.drain(&mut packets).unwrap();
            }
            kbps(&packets, PHASE)
        };
        let near = |found: f64, wanted: f64| {
            assert!(
                (found / wanted - 1.0).abs() <= slack,
                "{codec:?}: {found:.0}"
            );
        };
        for wanted in [1_000_u32, 4_000] {
            let asked = VideoEncoderConfig {
                rate_control: cbr(wanted),
                ..config(codec, SIZE, 0)
            };
            let found = phase(&mut open(&backend, asked), 0);
            println!("{codec:?}: {wanted} kb/s asked, {found:.0} spent");
            near(found, wanted.into());
        }
        let asked = VideoEncoderConfig {
            rate_control: quality,
            ..config(codec, SIZE, 0)
        };
        let mut encoder = open(&backend, asked);
        let before = phase(&mut encoder, 0);
        encoder.switch_rate(cbr(1_000), true).unwrap();
        let during = phase(&mut encoder, PHASE);
        encoder.switch_rate(quality, false).unwrap();
        let after = phase(&mut encoder, 2 * PHASE);
        println!(
            "{codec:?}: quality {before:.0} kb/s, switched to 1000: {during:.0}, back: {after:.0}"
        );
        near(during, 1_000.0);
        assert!(before > 2.0 * during && after > 2.0 * during);
    }
}

/// An encoder is opened, fed and dropped on three threads, next to another
/// on the same card, as the program does.
#[test]
#[ignore = "needs an NVIDIA card with its Linux driver"]
fn encoders_move_between_threads_and_share_a_card_live() {
    const SIZE: (u32, u32) = (1920, 1080);
    let backend = Arc::new(backend());
    let encoders: Vec<_> = (0..2)
        .map(|_| {
            let backend = Arc::clone(&backend);
            std::thread::spawn(move || open(&backend, config(VideoCodec::H264, SIZE, 2)))
        })
        .collect();
    let encoders: Vec<_> = encoders
        .into_iter()
        .map(|made| made.join().unwrap())
        .collect();
    let pictures: Arc<Vec<_>> = Arc::new((0..FRAMES).map(|index| bar(SIZE, index)).collect());
    let running: Vec<_> = encoders
        .into_iter()
        .map(|mut encoder| {
            let pictures = Arc::clone(&pictures);
            std::thread::spawn(move || {
                let (mut packets, start) = (Vec::new(), Instant::now());
                for picture in pictures.iter() {
                    encoder.feed(picture).unwrap();
                    encoder.drain(&mut packets).unwrap();
                }
                encoder.flush(&mut packets).unwrap();
                println!("60 pictures of 1920x1080 in {:?}", start.elapsed());
                assert_eq!(packets.len(), 60);
                encoder
            })
        })
        .collect();
    for encoder in running {
        drop(encoder.join().unwrap());
    }
    // The context went with the last encoder; another is made.
    drop(open(&backend, config(VideoCodec::H264, SIZE, 0)));
}

/// What cannot be encoded is refused with the port's errors, and the
/// encoder goes on.
#[test]
#[ignore = "needs an NVIDIA card with its Linux driver"]
fn wrong_frames_and_settings_are_refused_live() {
    const SIZE: (u32, u32) = (256, 144);
    let backend = backend();
    let huge = config(VideoCodec::H264, (16_384, 16_384), 0);
    let refused = block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), huge));
    assert!(matches!(refused, Err(EncoderError::UnsupportedConfig(_))));
    let mut encoder = open(&backend, config(VideoCodec::H264, SIZE, 0));
    let mut short = bar(SIZE, 0);
    if let VideoFrame::Cpu { data, .. } = &mut short {
        *data = Arc::from(&data[..1_000]);
    }
    for wrong in [short, bar((128, 144), 0)] {
        assert!(matches!(
            encoder.feed(&wrong),
            Err(EncoderError::InvalidFrame(_))
        ));
    }
    // Fed without draining: busy once every buffer is taken, never lost.
    let mut fed = 0;
    while encoder.feed(&bar(SIZE, fed)).is_ok() {
        fed += 1;
        assert!(fed < 32, "a bound");
    }
    assert!(matches!(
        encoder.feed(&bar(SIZE, fed)),
        Err(EncoderError::EncoderBusy)
    ));
    let mut packets = Vec::new();
    encoder.drain(&mut packets).unwrap();
    encoder.feed(&bar(SIZE, fed)).unwrap();
    encoder.flush(&mut packets).unwrap();
    assert_eq!(packets.len(), usize::try_from(fed).unwrap() + 1);
}
