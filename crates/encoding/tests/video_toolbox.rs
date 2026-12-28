//! VideoToolbox H.264 and HEVC encoding through the encoder port (macOS,
//! ADR-0386), on every encoder the backends offer here: the hardware ones
//! and Apple's software H.264 one.
//!
//! Each stream is decoded back by the local ffmpeg and compared with its
//! input picture by picture, and ffprobe reads what it says of itself. A
//! missing encoder, or ffmpeg and ffprobe missing from `PATH`, prints
//! `SKIPPED` and why; `OPENRECORD_REQUIRE_VT=1` makes it a failure, for a
//! machine known to have them all.

#![cfg(target_os = "macos")]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, BackendKind, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode,
    PacketFraming, QualityPreset, RateControlMode, RateControlModeKind, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use openrecord_encoding::{
    Rav1eBackend, VideoToolboxBackend, RAV1E_BACKEND_ID, VT_HARDWARE_BACKEND_ID,
    VT_SOFTWARE_BACKEND_ID,
};
use openrecord_media_core::bitstream::{
    h264_nal, h264_nal_type, hevc_nal, hevc_nal_type, parse_avc_sps, split_annex_b,
};
use openrecord_media_core::{
    ColorRange, ColorSpace, FrameRate, MatrixCoefficients, PixelFormat, Timestamp, VideoFrame,
};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const FPS: u32 = 30;

// ------------------------------------------------------------- fixtures

fn skip(test: &str, why: &str) {
    assert!(
        std::env::var("OPENRECORD_REQUIRE_VT").as_deref() != Ok("1"),
        "{test}: {why}, and OPENRECORD_REQUIRE_VT=1"
    );
    println!("SKIPPED {test}: {why}");
}

/// Every backend and codec to test, with the rate controls offered.
fn encoders(test: &str) -> Vec<(&'static str, VideoCodec, Vec<RateControlModeKind>)> {
    let described = block_on(VideoToolboxBackend::new().describe_backends()).expect("describe");
    let mut found = Vec::new();
    for (id, codec) in [
        (VT_HARDWARE_BACKEND_ID, VideoCodec::H264),
        (VT_HARDWARE_BACKEND_ID, VideoCodec::Hevc),
        (VT_SOFTWARE_BACKEND_ID, VideoCodec::H264),
    ] {
        match described
            .iter()
            .find(|d| d.id.as_str() == id && d.supports_video_codec(codec))
        {
            Some(descriptor) => found.push((id, codec, descriptor.rate_control_modes.clone())),
            None => skip(test, &format!("this Mac has no {codec:?} on {id}")),
        }
    }
    found
}

/// Whether ffmpeg and ffprobe run.
fn tools_present(test: &str) -> bool {
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    };
    if runs("ffmpeg") && runs("ffprobe") {
        return true;
    }
    skip(test, "ffmpeg or ffprobe is not on PATH");
    false
}

fn cbr(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 1_000,
    }
}

fn config(codec: VideoCodec, rate_control: RateControlMode) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate { num: FPS, den: 1 },
        color_space: ColorSpace::BT709_SDR,
        rate_control,
        gop: GopConfig {
            keyframe_interval_frames: FPS,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Balanced,
        latency: LatencyMode::LowLatency,
    }
}

fn open(
    id: &str,
    config: VideoEncoderConfig,
) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
    block_on(VideoToolboxBackend::new().open_video_encoder(&BackendId::new(id), config))
}

/// Texture of -12 to +12 that changes with every frame, so the encoder
/// has detail to spend its bits on.
fn grain(x: usize, y: usize, index: u32) -> i32 {
    let mut hash = u32::try_from(x).unwrap().wrapping_mul(0x9E37_79B1)
        ^ u32::try_from(y).unwrap().wrapping_mul(0x85EB_CA77)
        ^ index.wrapping_mul(0xC2B2_AE3D);
    hash ^= hash >> 15;
    hash = hash.wrapping_mul(0x2C1B_3C6D);
    hash ^= hash >> 12;
    i32::try_from(hash % 25).unwrap() - 12
}

/// The NV12 picture of frame `index`, rows padded to `stride`: a luma
/// ramp with grain, a bright square moving right, and chroma that changes
/// slowly.
fn picture(index: u32, stride: u32) -> Vec<u8> {
    let (w, h, s) = (WIDTH as usize, HEIGHT as usize, stride as usize);
    let mut data = vec![0_u8; s * (h + h / 2)];
    let square = (index as usize * 4) % (w - 48);
    for y in 0..h {
        for x in 0..w {
            let ramp = i32::try_from(x * 140 / w + y * 50 / h + 24).unwrap();
            let inside = (square..square + 48).contains(&x) && (96..144).contains(&y);
            data[y * s + x] = if inside {
                235
            } else {
                u8::try_from(ramp + grain(x, y, index)).unwrap()
            };
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let at = (h + y) * s + 2 * x;
            data[at] = u8::try_from(96 + (x + index as usize) % 64).unwrap();
            data[at + 1] = u8::try_from(128 + (y * 2) % 48).unwrap();
        }
    }
    data
}

fn frame(index: u32, stride: u32) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width: WIDTH,
        height: HEIGHT,
        stride,
        data: Arc::from(picture(index, stride)),
        color_space: ColorSpace::BT709_SDR,
        // 90 kHz, starting at 2 s: packets must keep these exactly.
        pts: Timestamp::new(180_000 + i64::from(index) * 3_000, 90_000),
    }
}

/// Feed frames `range` and read what comes out.
fn feed(encoder: &mut dyn VideoEncoder, range: std::ops::Range<u32>) -> Vec<EncodedPacket> {
    let mut packets = Vec::new();
    for index in range {
        encoder.feed(&frame(index, WIDTH)).expect("feed a frame");
        encoder.drain(&mut packets).expect("drain");
    }
    packets
}

/// Feed `count` frames (requesting keyframes at `keyframes`) and flush.
fn encode(
    encoder: &mut dyn VideoEncoder,
    count: u32,
    stride: u32,
    keyframes: &[u32],
) -> Vec<EncodedPacket> {
    let mut packets = Vec::new();
    for index in 0..count {
        if keyframes.contains(&index) {
            encoder.request_keyframe();
        }
        encoder.feed(&frame(index, stride)).expect("feed a frame");
        encoder.drain(&mut packets).expect("drain");
    }
    encoder.flush(&mut packets).expect("flush");
    packets
}

/// The parameter sets an `avcC` or `hvcC` record holds, in order.
fn record_parameter_sets(codec: VideoCodec, record: &[u8]) -> Vec<Vec<u8>> {
    let mut sets = Vec::new();
    let take = |at: &mut usize, sets: &mut Vec<Vec<u8>>| {
        let len = usize::from(u16::from_be_bytes([record[*at], record[*at + 1]]));
        sets.push(record[*at + 2..*at + 2 + len].to_vec());
        *at += 2 + len;
    };
    if codec == VideoCodec::Hevc {
        let mut at = 23;
        for _ in 0..record[22] {
            let count = u16::from_be_bytes([record[at + 1], record[at + 2]]);
            at += 3;
            for _ in 0..count {
                take(&mut at, &mut sets);
            }
        }
    } else {
        let mut at = 6;
        for _ in 0..record[5] & 0x1F {
            take(&mut at, &mut sets);
        }
        let pps = record[at];
        at += 1;
        for _ in 0..pps {
            take(&mut at, &mut sets);
        }
    }
    sets
}

/// The parameter sets inside a packet, in order.
fn in_band(codec: VideoCodec, packet: &EncodedPacket) -> Vec<Vec<u8>> {
    split_annex_b(&packet.data)
        .expect("Annex B")
        .into_iter()
        .filter(|unit| match codec {
            VideoCodec::Hevc => matches!(
                hevc_nal_type(unit),
                hevc_nal::VPS | hevc_nal::SPS | hevc_nal::PPS
            ),
            _ => matches!(h264_nal_type(unit), h264_nal::SPS | h264_nal::PPS),
        })
        .map(<[u8]>::to_vec)
        .collect()
}

/// The frame index of a packet, from its presentation time.
fn index_of(packet: &EncodedPacket) -> u32 {
    assert_eq!(packet.pts.time_base_hz, 90_000, "the frames' own time base");
    u32::try_from((packet.pts.ticks - 180_000) / 3_000).expect("a frame index")
}

fn keyframes(packets: &[EncodedPacket]) -> Vec<u32> {
    packets
        .iter()
        .filter(|packet| packet.is_keyframe)
        .map(index_of)
        .collect()
}

/// `packets` written as an elementary stream in a folder of its own.
fn written(codec: VideoCodec, packets: &[EncodedPacket], name: &str) -> (PathBuf, &'static str) {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "openrecord-vt-{}-{number}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("scratch folder");
    let bytes: Vec<u8> = packets
        .iter()
        .flat_map(|packet| packet.data.iter().copied())
        .collect();
    std::fs::write(dir.join("stream"), bytes).expect("write the stream");
    let format = if codec == VideoCodec::Hevc {
        "hevc"
    } else {
        "h264"
    };
    (dir, format)
}

/// Decode an elementary stream with ffmpeg into NV12 pictures.
fn decode(codec: VideoCodec, packets: &[EncodedPacket], name: &str) -> Vec<Vec<u8>> {
    let (dir, format) = written(codec, packets, name);
    let raw = dir.join("decoded.nv12");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", format, "-i"])
        .arg(dir.join("stream"))
        .args(["-fps_mode", "passthrough", "-f", "rawvideo"])
        .args(["-pix_fmt", "nv12"])
        .arg(&raw)
        .output()
        .expect("ffmpeg runs");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "ffmpeg failed: {errors}");
    assert!(errors.trim().is_empty(), "ffmpeg complains: {errors}");
    let decoded = std::fs::read(&raw).expect("decoded pictures");
    let _ = std::fs::remove_dir_all(&dir);
    let size = (WIDTH * HEIGHT * 3 / 2) as usize;
    assert_eq!(decoded.len() % size, 0, "whole NV12 pictures");
    decoded.chunks_exact(size).map(<[u8]>::to_vec).collect()
}

/// What ffprobe says of `entry` for the stream or its frames.
fn probe(codec: VideoCodec, packets: &[EncodedPacket], entry: &str) -> Vec<String> {
    let (dir, format) = written(codec, packets, "probe");
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-f", format, "-select_streams", "v:0"])
        .args(["-show_entries", entry, "-of", "csv=p=0"])
        .arg(dir.join("stream"))
        .output()
        .expect("ffprobe runs");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().trim_end_matches(',').to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Peak signal-to-noise ratio of two pictures, in decibels.
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let error: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2))
        .sum::<f64>()
        / f64::from(u32::try_from(a.len()).unwrap());
    if error == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0_f64 * 255.0 / error).log10()
    }
}

/// Every decoded picture is the frame of `fed` at its place, within
/// `min_db`, and nearer to it than to the next one.
fn assert_pictures_match(decoded: &[Vec<u8>], fed: &[u32], min_db: f64) -> f64 {
    assert_eq!(decoded.len(), fed.len(), "one picture per frame");
    let mut worst = f64::INFINITY;
    for (picture_out, &index) in decoded.iter().zip(fed) {
        let db = psnr(&picture(index, WIDTH), picture_out);
        assert!(
            db > psnr(&picture(index + 1, WIDTH), picture_out),
            "picture {index} looks like the next frame"
        );
        worst = worst.min(db);
    }
    assert!(worst >= min_db, "worst PSNR {worst:.2} dB < {min_db} dB");
    worst
}

fn every(count: u32) -> Vec<u32> {
    (0..count).collect()
}

fn total_bytes(packets: &[EncodedPacket]) -> usize {
    packets.iter().map(|packet| packet.data.len()).sum()
}

/// Kilobits per second of `packets`, one for each frame at [`FPS`].
fn kbps(packets: &[EncodedPacket]) -> f64 {
    let bits = f64::from(u32::try_from(total_bytes(packets)).unwrap()) * 8.0;
    let count = f64::from(u32::try_from(packets.len()).unwrap());
    bits * f64::from(FPS) / count / 1_000.0
}

// ---------------------------------------------------------------- tests

#[test]
fn the_encoders_of_this_mac_are_listed_hardware_first() {
    let backend = VideoToolboxBackend::new();
    let entries = backend.inventory().expect("list the encoders");
    for entry in &entries {
        println!("{entry:?}");
    }
    let ports: Vec<Box<dyn EncodingPort>> = vec![Box::new(backend), Box::new(Rav1eBackend)];
    let mut described = Vec::new();
    for port in &ports {
        described.extend(block_on(port.describe_backends()).expect("describe"));
    }
    let ids: Vec<&str> = described.iter().map(|d| d.id.as_str()).collect();
    println!("{ids:?}");
    assert_eq!(ids.last(), Some(&RAV1E_BACKEND_ID));
    assert!(ids.contains(&VT_SOFTWARE_BACKEND_ID), "every Mac has it");
    if entries.iter().any(|entry| entry.hardware) {
        assert_eq!(ids[0], VT_HARDWARE_BACKEND_ID);
        assert_eq!(described[0].kind, BackendKind::HardwareApple);
    }
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        match backend.choice(&entries, codec) {
            Some((id, entry)) => println!("{codec:?} runs on {id} ({})", entry.name),
            None => println!("{codec:?} has no encoder here"),
        }
    }
}

#[test]
fn a_constant_bitrate_decodes_back_to_its_frames() {
    let test = "a_constant_bitrate_decodes_back_to_its_frames";
    if !tools_present(test) {
        return;
    }
    let count = 4 * FPS;
    for (id, codec, _) in encoders(test) {
        for target in [400, 1_600] {
            let mut encoder = open(id, config(codec, cbr(target))).expect("open");
            let record = encoder.codec_config().expect("a record at open");
            // Rows padded past the width: they are copied one by one.
            let packets = encode(encoder.as_mut(), count, WIDTH + 64, &[45]);
            assert_eq!(packets.len(), count as usize, "one packet per frame");
            assert_eq!(encoder.codec_config().as_ref(), Some(&record));
            assert_eq!(
                record_parameter_sets(codec, &record),
                in_band(codec, &packets[0]),
                "the record is the first keyframe's parameter sets"
            );
            assert_eq!(record[0], 1, "configurationVersion");
            if codec == VideoCodec::Hevc {
                assert_eq!(record[1] & 0x1F, 1, "Main profile");
            } else {
                assert_eq!(record[1], 100, "High profile");
                assert_eq!(record[4] & 3, 3, "4-byte NAL unit lengths");
            }
            for (position, packet) in packets.iter().enumerate() {
                assert_eq!(index_of(packet) as usize, position, "no reordering");
                assert_eq!(packet.dts, packet.pts);
                assert_eq!(packet.video_codec, Some(codec));
                assert_eq!(packet.framing, PacketFraming::AnnexB);
                let sets = in_band(codec, packet);
                let expected = if codec == VideoCodec::Hevc { 3 } else { 2 };
                assert_eq!(sets.len(), if packet.is_keyframe { expected } else { 0 });
                if packet.is_keyframe && codec == VideoCodec::H264 {
                    assert_eq!(parse_avc_sps(&sets[0]).unwrap().profile_idc, 100);
                }
            }
            let shown = keyframes(&packets);
            println!("{id} {codec:?} keyframes {shown:?}");
            for needed in [0, 45] {
                assert!(shown.contains(&needed), "{shown:?}");
            }
            assert!(
                shown.windows(2).all(|pair| pair[1] - pair[0] <= FPS),
                "no more than the interval apart: {shown:?}"
            );
            let spent = kbps(&packets);
            let decoded = decode(codec, &packets, "cbr");
            let worst = assert_pictures_match(&decoded, &every(count), 24.0);
            println!("{id} {codec:?} CBR {target}: {spent:.0} kbit/s, worst PSNR {worst:.2} dB");
            assert!(
                (0.8..=1.2).contains(&(spent / f64::from(target))),
                "{id} {codec:?}: {spent:.0} kbit/s for {target}"
            );
        }
    }
}

#[test]
fn a_variable_bitrate_keeps_its_average_under_its_peak() {
    let test = "a_variable_bitrate_keeps_its_average_under_its_peak";
    for (id, codec, _) in encoders(test) {
        let rate = RateControlMode::VariableBitrate {
            average_kbps: 1_000,
            max_kbps: 2_000,
        };
        let mut encoder = open(id, config(codec, rate)).expect("open");
        let packets = encode(encoder.as_mut(), 4 * FPS, WIDTH, &[]);
        assert_eq!(packets.len(), 4 * FPS as usize);
        let peak = packets.windows(FPS as usize).map(kbps).fold(0.0, f64::max);
        let average = kbps(&packets);
        println!("{id} {codec:?} VBR 1000 to 2000: {average:.0}, most in a second {peak:.0}");
        assert!((800.0..=1_200.0).contains(&average), "{average:.0}");
        assert!(peak <= 2_200.0, "{peak:.0}");
    }
}

/// The matrix and the range a canvas chooses are written in the stream,
/// where a platform reads them.
#[test]
fn the_stream_says_its_colour() {
    let test = "the_stream_says_its_colour";
    if !tools_present(test) {
        return;
    }
    for (id, codec, _) in encoders(test) {
        for (matrix, name) in [
            (MatrixCoefficients::Bt709, "bt709"),
            (MatrixCoefficients::Bt601, "smpte170m"),
        ] {
            for (range, said) in [(ColorRange::Limited, "tv"), (ColorRange::Full, "pc")] {
                let mut asked = config(codec, cbr(1_000));
                asked.color_space = ColorSpace {
                    matrix,
                    range,
                    ..ColorSpace::BT709_SDR
                };
                let mut encoder = open(id, asked).expect("the encoder takes the colour");
                let packets = encode(encoder.as_mut(), 5, WIDTH, &[]);
                let entry = "stream=color_range,color_space,color_transfer,color_primaries";
                let read = probe(codec, &packets, entry);
                println!("{id} {codec:?} {matrix:?} {range:?}: {read:?}");
                let fields: Vec<&str> = read[0].split(',').collect();
                assert_eq!(fields, [said, name, "bt709", "bt709"]);
            }
        }
    }
}

#[test]
fn the_decoded_full_range_picture_has_its_colours() {
    let test = "the_decoded_full_range_picture_has_its_colours";
    if !tools_present(test) {
        return;
    }
    for (id, codec, _) in encoders(test) {
        let mut asked = config(codec, cbr(2_000));
        asked.color_space.range = ColorRange::Full;
        let mut encoder = open(id, asked).expect("open");
        let flat = |luma: u8, cb: u8, cr: u8, index: i64| {
            let pixels = (WIDTH * HEIGHT) as usize;
            let mut data = vec![luma; pixels];
            data.extend([cb, cr].repeat(pixels / 4));
            VideoFrame::Cpu {
                format: PixelFormat::Nv12,
                width: WIDTH,
                height: HEIGHT,
                stride: WIDTH,
                data: Arc::from(data),
                color_space: asked_range(),
                pts: Timestamp::new(180_000 + index * 3_000, 90_000),
            }
        };
        let colours = [
            (255, 128, 128),
            (0, 128, 128),
            (76, 85, 255),
            (29, 255, 107),
        ];
        let mut packets = Vec::new();
        for (index, (luma, cb, cr)) in colours.into_iter().enumerate() {
            encoder.request_keyframe();
            encoder
                .feed(&flat(luma, cb, cr, i64::try_from(index).unwrap()))
                .expect("feed");
        }
        encoder.flush(&mut packets).expect("flush");
        let decoded = decode(codec, &packets, "colours");
        for (picture, expected) in decoded.iter().zip(colours) {
            let middle = (WIDTH * HEIGHT / 2 + WIDTH / 2) as usize;
            let chroma = (WIDTH * HEIGHT + WIDTH * HEIGHT / 4 + WIDTH / 2) as usize & !1;
            let read = (picture[middle], picture[chroma], picture[chroma + 1]);
            println!("{id} {codec:?}: {expected:?} decoded as {read:?}");
            for (a, b) in [
                (read.0, expected.0),
                (read.1, expected.1),
                (read.2, expected.2),
            ] {
                assert!(a.abs_diff(b) <= 3, "{read:?} for {expected:?}");
            }
        }
        assert_eq!(decoded.len(), colours.len());
    }
}

fn asked_range() -> ColorSpace {
    ColorSpace {
        range: ColorRange::Full,
        ..ColorSpace::BT709_SDR
    }
}

/// The encode loop skips frames and captures jitter: every packet keeps
/// the time of the frame it holds, in every latency mode.
#[test]
fn packets_keep_their_frames_times_through_skips_and_jitter() {
    let test = "packets_keep_their_frames_times_through_skips_and_jitter";
    if !tools_present(test) {
        return;
    }
    for (id, codec, _) in encoders(test) {
        for latency in [LatencyMode::ZeroLatency, LatencyMode::HighQuality] {
            let mut settings = config(codec, cbr(1_500));
            settings.latency = latency;
            let mut encoder = open(id, settings).expect("open");
            let fed: Vec<u32> = (0..60)
                .filter(|index| ![10, 11, 25, 40, 41, 42].contains(index))
                .collect();
            // Up to 4 ms early or late, at 90 kHz.
            let time =
                |index: u32| 180_000 + i64::from(index) * 3_000 + (i64::from(index % 5) - 2) * 180;
            let mut packets = Vec::new();
            for &index in &fed {
                let at = frame(index, WIDTH).with_pts(Timestamp::new(time(index), 90_000));
                encoder.feed(&at).expect("feed a frame");
                encoder.drain(&mut packets).expect("drain");
            }
            encoder.flush(&mut packets).expect("flush");
            let shown: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
            let expected: Vec<i64> = fed.iter().map(|&index| time(index)).collect();
            assert_eq!(shown, expected, "{id} {codec:?} {latency:?}");
            let decoded = decode(codec, &packets, "skips");
            assert_pictures_match(&decoded, &fed, 24.0);
            let types = probe(codec, &packets, "frame=pict_type");
            assert!(!types.iter().any(|kind| kind.contains('B')), "{types:?}");
        }
    }
}

#[test]
fn keyframes_come_on_request_and_with_every_frame_at_interval_zero() {
    let test = "keyframes_come_on_request_and_with_every_frame_at_interval_zero";
    for (id, codec, _) in encoders(test) {
        let mut settings = config(codec, cbr(800));
        settings.gop.keyframe_interval_frames = 300;
        let mut encoder = open(id, settings.clone()).expect("open");
        let packets = encode(encoder.as_mut(), 40, WIDTH, &[13, 27]);
        assert_eq!(keyframes(&packets), [0, 13, 27], "{id} {codec:?}");

        settings.gop.keyframe_interval_frames = 0;
        let mut all_intra = open(id, settings).expect("open");
        let packets = encode(all_intra.as_mut(), 10, WIDTH, &[]);
        assert!(packets.iter().all(|packet| packet.is_keyframe));
    }
}

#[test]
fn quality_and_qp_change_the_stream_size_and_decode() {
    let test = "quality_and_qp_change_the_stream_size_and_decode";
    if !tools_present(test) {
        return;
    }
    for (id, codec, kinds) in encoders(test) {
        type Rate = fn(u8) -> RateControlMode;
        let rates: [(RateControlModeKind, Rate); 2] = [
            (RateControlModeKind::Cq, |quality| {
                RateControlMode::ConstantQuality { quality }
            }),
            (RateControlModeKind::Cqp, |qp| {
                RateControlMode::ConstantQuantization { qp }
            }),
        ];
        for (kind, rate) in rates {
            if !kinds.contains(&kind) {
                println!("{id} {codec:?} does not offer {kind:?}");
                assert!(open(id, config(codec, rate(20))).is_err());
                continue;
            }
            let mut sizes = Vec::new();
            for value in [12, 20, 23, 30, 40] {
                let mut encoder = open(id, config(codec, rate(value))).expect("open");
                let packets = encode(encoder.as_mut(), FPS, WIDTH, &[]);
                let decoded = decode(codec, &packets, "quality");
                let worst = assert_pictures_match(&decoded, &every(FPS), 18.0);
                let spent = kbps(&packets);
                println!("{id} {codec:?} {kind:?} {value}: {spent:.0} kbit/s, {worst:.2} dB");
                sizes.push((spent, worst));
            }
            assert!(sizes.windows(2).all(|pair| pair[0].0 > pair[1].0));
            assert!(sizes.windows(2).all(|pair| pair[0].1 > pair[1].1));
        }
    }
}

/// A stream's bitrate moves while it runs, on the encoder itself: the bits
/// follow, no keyframe is forced, and the record stays.
#[test]
fn a_running_encoder_takes_another_bitrate() {
    let test = "a_running_encoder_takes_another_bitrate";
    if !tools_present(test) {
        return;
    }
    for (id, codec, _) in encoders(test) {
        for (from, to) in [(400, 1_600), (1_600, 400)] {
            let mut settings = config(codec, cbr(from));
            settings.gop.keyframe_interval_frames = 300;
            let mut encoder = open(id, settings).expect("open");
            let record = encoder.codec_config();
            let mut packets = feed(encoder.as_mut(), 0..60);
            encoder.switch_rate(cbr(to), false).expect("switch");
            assert_eq!(encoder.config().rate_control, cbr(to));
            packets.extend(feed(encoder.as_mut(), 60..180));
            encoder.flush(&mut packets).expect("flush");
            assert_eq!(packets.len(), 180, "{id} {codec:?}: no frame lost");
            assert_eq!(encoder.codec_config(), record);
            assert_eq!(keyframes(&packets), [0], "{id} {codec:?}");
            let (before, after) = (kbps(&packets[..60]), kbps(&packets[120..]));
            println!("{id} {codec:?} from {from} to {to}: {before:.0}, then {after:.0} kbit/s");
            let ratio = after / f64::from(to);
            assert!((0.6..=1.4).contains(&ratio), "{after:.0} for {to}");
            let decoded = decode(codec, &packets, "bitrate-switch");
            assert_pictures_match(&decoded, &every(180), 22.0);
            assert!(encoder.switch_rate(cbr(800), false).is_err(), "flushed");
        }
    }
}

/// Record's constant quality becomes a stream's constant bitrate and back
/// (ADR-0090): each switch starts on a keyframe, loses no frame, and the
/// file and the stream keep the record they opened with.
#[test]
fn a_running_encoder_takes_another_kind_of_rate_control() {
    let test = "a_running_encoder_takes_another_kind_of_rate_control";
    if !tools_present(test) {
        return;
    }
    for (id, codec, kinds) in encoders(test) {
        let recording = if kinds.contains(&RateControlModeKind::Cq) {
            RateControlMode::ConstantQuality { quality: 23 }
        } else {
            RateControlMode::VariableBitrate {
                average_kbps: 1_500,
                max_kbps: 3_000,
            }
        };
        let mut settings = config(codec, recording);
        settings.gop.keyframe_interval_frames = 300;
        let mut encoder = open(id, settings).expect("open");
        let record = encoder.codec_config();
        let mut packets = feed(encoder.as_mut(), 0..20);
        encoder.switch_rate(cbr(800), true).expect("to a bitrate");
        assert_eq!(encoder.config().rate_control, cbr(800));
        packets.extend(feed(encoder.as_mut(), 20..40));
        encoder.switch_rate(recording, true).expect("and back");
        packets.extend(feed(encoder.as_mut(), 40..60));
        encoder.flush(&mut packets).expect("flush");
        let shown: Vec<u32> = packets.iter().map(index_of).collect();
        assert_eq!(shown, every(60), "{id} {codec:?}: every frame once");
        assert_eq!(keyframes(&packets), [0, 20, 40], "{id} {codec:?}");
        assert_eq!(encoder.codec_config(), record, "{id} {codec:?}");
        let decoded = decode(codec, &packets, "kind-switch");
        assert_pictures_match(&decoded, &every(60), 22.0);
    }
}

/// The rates of the app write the same parameter sets at each size, so its
/// files stay valid when a stream joins a recording; and so does another
/// session of the same settings, which a slate of Instant Delay is.
#[test]
fn the_apps_rates_share_their_parameter_sets_at_every_canvas_size() {
    let test = "the_apps_rates_share_their_parameter_sets_at_every_canvas_size";
    let mut refused = Vec::new();
    for (id, codec, kinds) in encoders(test) {
        for (width, height, fps) in [
            (1_280, 720, 30),
            (1_280, 720, 60),
            (1_920, 1_080, 30),
            (1_920, 1_080, 60),
            (1_080, 1_920, 60),
            (2_560, 1_440, 30),
            (2_560, 1_440, 60),
            (1_440, 2_560, 60),
            (3_840, 2_160, 30),
            (3_840, 2_160, 60),
            (2_160, 3_840, 30),
        ] {
            let mut settings = config(
                codec,
                if kinds.contains(&RateControlModeKind::Cq) {
                    RateControlMode::ConstantQuality { quality: 23 }
                } else {
                    cbr(12_000)
                },
            );
            (settings.width, settings.height) = (width, height);
            settings.frame_rate = FrameRate { num: fps, den: 1 };
            let mut encoder = open(id, settings.clone())
                .unwrap_or_else(|error| panic!("{id} {codec:?} {width}x{height}: {error}"));
            assert_eq!(
                open(id, settings).expect("open again").codec_config(),
                encoder.codec_config(),
                "the same settings give the same record"
            );
            for kbps in [2_500, 6_000, 20_000] {
                if let Err(error) = encoder.switch_rate(cbr(kbps), false) {
                    refused.push(format!(
                        "{id} {codec:?} {width}x{height} at {fps}, {kbps} kbit/s: {error}"
                    ));
                }
            }
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn a_trial_tells_whether_a_config_encodes() {
    let test = "a_trial_tells_whether_a_config_encodes";
    let backend = VideoToolboxBackend::new();
    for (name, codec, kinds) in encoders(test) {
        let id = BackendId::new(name);
        let first = if kinds.contains(&RateControlModeKind::Cq) {
            RateControlMode::ConstantQuality { quality: 23 }
        } else {
            cbr(12_000)
        };
        let mut full_hd = config(codec, first);
        (full_hd.width, full_hd.height) = (1_920, 1_080);
        full_hd.frame_rate = FrameRate::FPS_60;
        let started = Instant::now();
        backend
            .trial(&id, full_hd.clone(), cbr(6_000))
            .expect("1080p60");
        println!("{name} {codec:?}: a trial took {:?}", started.elapsed());
        // A switch it cannot make fails the trial too.
        assert!(backend.trial(&id, full_hd.clone(), cbr(0)).is_err());
        full_hd.width = 8_192;
        assert!(backend.trial(&id, full_hd, cbr(6_000)).is_err());
    }
    let other = BackendId::new("software.other");
    assert!(backend
        .trial(&other, config(VideoCodec::H264, cbr(800)), cbr(900))
        .is_err());
}

#[test]
fn frames_the_session_cannot_read_and_configs_it_cannot_honour_are_refused() {
    let test = "frames_the_session_cannot_read_and_configs_it_cannot_honour_are_refused";
    for (id, codec, _) in encoders(test) {
        let unsupported = |config: VideoEncoderConfig| {
            matches!(open(id, config), Err(EncoderError::UnsupportedConfig(_)))
        };
        assert!(unsupported(config(VideoCodec::Av1, cbr(800))));
        let mut odd = config(codec, cbr(800));
        odd.width = 321;
        assert!(unsupported(odd));
        let mut b_frames = config(codec, cbr(800));
        b_frames.gop.max_b_frames = 2;
        assert!(unsupported(b_frames));

        let mut encoder = open(id, config(codec, cbr(800))).expect("open");
        let mut small = frame(0, WIDTH);
        if let VideoFrame::Cpu { width, .. } = &mut small {
            *width = WIDTH / 2;
        }
        let mut short = frame(0, WIDTH);
        if let VideoFrame::Cpu { data, .. } = &mut short {
            *data = Arc::from(vec![0_u8; 16]);
        }
        for bad in [small, short] {
            assert!(matches!(
                encoder.feed(&bad),
                Err(EncoderError::InvalidFrame(_))
            ));
        }
        encoder.feed(&frame(1, WIDTH)).expect("a good frame");
        for late in [0, 1] {
            assert!(matches!(
                encoder.feed(&frame(late, WIDTH)),
                Err(EncoderError::InvalidFrame(_))
            ));
        }
        let mut packets = Vec::new();
        encoder.flush(&mut packets).expect("flush");
        assert_eq!(packets.len(), 1);
        assert!(matches!(
            encoder.feed(&frame(2, WIDTH)),
            Err(EncoderError::InvalidFrame(_))
        ));
    }
}

/// How fast each encoder is, printed: a rate to read, not a promise. The
/// smallest and the largest pictures open too.
#[test]
fn sizes_from_the_smallest_to_the_largest_encode() {
    let test = "sizes_from_the_smallest_to_the_largest_encode";
    for (id, codec, _) in encoders(test) {
        for (width, height, count) in [
            (16_u32, 16_u32, 30_u32),
            (1_280, 720, 60),
            (1_920, 1_080, 60),
            (2_160, 3_840, 20),
            (4_096, 2_304, 20),
        ] {
            let mut settings = config(codec, cbr(6_000));
            (settings.width, settings.height) = (width, height);
            let opened = open(id, settings);
            let Ok(mut encoder) = opened else {
                println!("{id} {codec:?} {width}x{height}: {:?}", opened.err());
                assert_eq!(width, 16, "only the smallest may be refused");
                continue;
            };
            let bytes = (width * height * 3 / 2) as usize;
            let mut packets = Vec::new();
            let started = Instant::now();
            for index in 0..count {
                let data: Vec<u8> = (0..bytes)
                    .map(|at| u8::try_from((at / 7 + index as usize * 3) % 200 + 20).unwrap())
                    .collect();
                let picture = VideoFrame::Cpu {
                    format: PixelFormat::Nv12,
                    width,
                    height,
                    stride: width,
                    data: Arc::from(data),
                    color_space: ColorSpace::BT709_SDR,
                    pts: Timestamp::new(i64::from(index) * 3_000, 90_000),
                };
                while let Err(error) = encoder.feed(&picture) {
                    assert!(matches!(error, EncoderError::EncoderBusy), "{error}");
                }
                encoder.drain(&mut packets).expect("drain");
            }
            encoder.flush(&mut packets).expect("flush");
            let rate = f64::from(count) / started.elapsed().as_secs_f64();
            println!("{id} {codec:?} {width}x{height}: {rate:.0} frames a second, test included");
            assert_eq!(packets.len(), count as usize);
        }
    }
}
