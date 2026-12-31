//! Media Foundation H.264, HEVC, VP8 and VP9 encoding through the encoder
//! port (ADR-0237, ADR-0324), on Microsoft's software encoder MFTs only.
//!
//! No hardware MFT is opened here: the hardware ones are listed and the
//! one the backend would choose is printed, from the enumeration's
//! attributes. Each stream the software MFT writes is decoded back by
//! the local ffmpeg and compared with its input picture by picture, and
//! ffprobe reads the pictures' types. Without the Microsoft encoder
//! (H.264 on every Windows 10 and 11; HEVC only with the HEVC Video
//! Extensions, VP8 and VP9 with the VP9 Video Extensions) or without ffmpeg and ffprobe on `PATH`, a test prints
//! `SKIPPED` and why.

#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::decoding::{DecodedVideo, VideoDecoding};
use openrecord_application::ports::encoding::{
    BackendId, BackendKind, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode,
    PacketFraming, QualityPreset, RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::delay_protection::slate::{
    on_sign, prepare_slate_video, BACKGROUND_LUMA, SIGN_LUMA,
};
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_encoding::media_foundation::{
    hardware_choice, software_choice, MediaFoundationBackend, MediaFoundationDecoding, MftEntry,
    MF_CODECS, MF_HARDWARE_BACKEND_ID, MF_SOFTWARE_BACKEND_ID, VENDOR_AMD, VENDOR_INTEL,
    VENDOR_NVIDIA,
};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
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

/// The MFTs of this system, or `None` (with `SKIPPED` printed) without
/// the Microsoft software encoder of `codec`.
fn software_present(test: &str, codec: VideoCodec) -> Option<Vec<MftEntry>> {
    let entries = MediaFoundationBackend::new()
        .inventory()
        .expect("Media Foundation lists its encoder MFTs");
    if software_choice(&entries, codec).is_none() {
        println!("SKIPPED {test}: no Microsoft software {codec:?} encoder MFT is registered");
        return None;
    }
    Some(entries)
}

/// Whether ffmpeg and ffprobe run; prints `SKIPPED` for `test` otherwise.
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
    println!("SKIPPED {test}: ffmpeg or ffprobe is not on PATH");
    false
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

fn open(config: VideoEncoderConfig) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
    block_on(
        MediaFoundationBackend::new()
            .open_video_encoder(&BackendId::new(MF_SOFTWARE_BACKEND_ID), config),
    )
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

/// The record the encoder gave before its first frame is the one the
/// first keyframe carries in band, and is still the record at the end.
fn assert_record_matches_first_keyframe(
    codec: VideoCodec,
    at_open: &[u8],
    encoder: &dyn VideoEncoder,
    first: &EncodedPacket,
) {
    assert_eq!(
        encoder.codec_config().as_deref(),
        Some(at_open),
        "the record does not change"
    );
    let in_band: Vec<Vec<u8>> = split_annex_b(&first.data)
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
        .collect();
    assert!(
        !in_band.is_empty(),
        "the first keyframe carries its parameter sets"
    );
    assert_eq!(record_parameter_sets(codec, at_open), in_band);
}

/// The frame index of a packet, from its presentation time.
fn index_of(packet: &EncodedPacket) -> u32 {
    assert_eq!(packet.pts.time_base_hz, 90_000, "the frames' own time base");
    u32::try_from((packet.pts.ticks - 180_000) / 3_000).expect("a frame index")
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("openrecord-mf-video-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// The packets in an IVF file, which keeps VP8 and VP9 frames apart.
fn ivf(codec: VideoCodec, packets: &[EncodedPacket]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"DKIF\0\0\x20\0");
    out.extend_from_slice(if codec == VideoCodec::Vp8 {
        b"VP80"
    } else {
        b"VP90"
    });
    out.extend_from_slice(&u16::try_from(WIDTH).unwrap().to_le_bytes());
    out.extend_from_slice(&u16::try_from(HEIGHT).unwrap().to_le_bytes());
    let count = u32::try_from(packets.len()).unwrap();
    for number in [FPS, 1, count, 0] {
        out.extend_from_slice(&number.to_le_bytes());
    }
    for packet in packets {
        out.extend_from_slice(&u32::try_from(packet.data.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&u64::from(index_of(packet)).to_le_bytes());
        out.extend_from_slice(&packet.data);
    }
    out
}

/// Decode an elementary stream with ffmpeg into NV12 pictures, in
/// presentation order.
fn decode(codec: VideoCodec, packets: &[EncodedPacket], name: &str) -> Vec<Vec<u8>> {
    let dir = scratch(name);
    let (format, extension) = match codec {
        VideoCodec::Hevc => ("hevc", "h265"),
        VideoCodec::Vp8 | VideoCodec::Vp9 => ("ivf", "ivf"),
        _ => ("h264", "h264"),
    };
    let stream = dir.join(format!("stream.{extension}"));
    let raw = dir.join("decoded.nv12");
    let bytes = if format == "ivf" {
        ivf(codec, packets)
    } else {
        packets
            .iter()
            .flat_map(|packet| packet.data.iter().copied())
            .collect()
    };
    std::fs::write(&stream, bytes).expect("write the stream");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", format, "-i"])
        .arg(&stream)
        .args([
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "nv12",
        ])
        .arg(&raw)
        .output()
        .expect("ffmpeg runs");
    assert!(
        output.status.success(),
        "ffmpeg failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let decoded = std::fs::read(&raw).expect("decoded pictures");
    let _ = std::fs::remove_dir_all(&dir);
    let size = (WIDTH * HEIGHT * 3 / 2) as usize;
    assert_eq!(decoded.len() % size, 0, "whole NV12 pictures");
    decoded.chunks_exact(size).map(<[u8]>::to_vec).collect()
}

/// ffprobe's picture types (`I`, `P`, `B`) of a stream, in presentation
/// order.
fn picture_types(codec: VideoCodec, packets: &[EncodedPacket], name: &str) -> Vec<String> {
    let dir = scratch(name);
    let stream = dir.join("stream.bin");
    let bytes: Vec<u8> = packets
        .iter()
        .flat_map(|packet| packet.data.iter().copied())
        .collect();
    std::fs::write(&stream, bytes).expect("write the stream");
    let format = if codec == VideoCodec::Hevc {
        "hevc"
    } else {
        "h264"
    };
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-f",
            format,
            "-show_entries",
            "frame=pict_type",
        ])
        .args(["-select_streams", "v:0", "-of", "csv=p=0"])
        .arg(&stream)
        .output()
        .expect("ffprobe runs");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().trim_end_matches(',').to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

/// ffprobe's byte position of the packet of each decoded picture, in
/// presentation order.
fn frame_positions(codec: VideoCodec, packets: &[EncodedPacket], name: &str) -> Vec<usize> {
    let dir = scratch(name);
    let stream = dir.join("stream.bin");
    let bytes: Vec<u8> = packets
        .iter()
        .flat_map(|packet| packet.data.iter().copied())
        .collect();
    std::fs::write(&stream, bytes).expect("write the stream");
    let format = if codec == VideoCodec::Hevc {
        "hevc"
    } else {
        "h264"
    };
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-f",
            format,
            "-show_entries",
            "frame=pkt_pos",
        ])
        .args(["-select_streams", "v:0", "-of", "csv=p=0"])
        .arg(&stream)
        .output()
        .expect("ffprobe runs");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "ffprobe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().trim_end_matches(','))
        .filter(|line| !line.is_empty())
        .map(|line| line.parse().expect("a byte position"))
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

/// Every decoded picture is the frame fed at its place, within `min_db`.
fn assert_pictures_match(decoded: &[Vec<u8>], count: u32, min_db: f64) -> f64 {
    assert_eq!(decoded.len(), count as usize, "one picture per frame");
    let mut worst = f64::INFINITY;
    for (index, picture_out) in decoded.iter().enumerate() {
        let index = u32::try_from(index).unwrap();
        let db = psnr(&picture(index, WIDTH), picture_out);
        // A neighbour's picture is further away: the order is right.
        if index + 1 < count {
            assert!(
                db > psnr(&picture(index + 1, WIDTH), picture_out),
                "picture {index} looks like the next frame"
            );
        }
        worst = worst.min(db);
    }
    assert!(worst >= min_db, "worst PSNR {worst:.2} dB < {min_db} dB");
    worst
}

fn total_bytes(packets: &[EncodedPacket]) -> usize {
    packets.iter().map(|packet| packet.data.len()).sum()
}

/// Kilobits per second of `packets`, `count` frames at [`FPS`].
fn kbps(packets: &[EncodedPacket], count: u32) -> f64 {
    let bits = f64::from(u32::try_from(total_bytes(packets)).unwrap()) * 8.0;
    bits * f64::from(FPS) / f64::from(count) / 1_000.0
}

// ---------------------------------------------------------------- tests

#[test]
fn the_hardware_mfts_that_would_be_chosen_are_reported_without_opening_them() {
    let backend = MediaFoundationBackend::new();
    let entries = backend.inventory().expect("list the encoder MFTs");
    for entry in &entries {
        println!(
            "MFT {:?}: {} ({}{}, vendor {}, CLSID {:032x})",
            entry.codec,
            if entry.name.is_empty() {
                "unnamed"
            } else {
                &entry.name
            },
            if entry.hardware {
                "hardware"
            } else {
                "software"
            },
            if entry.asynchronous {
                ", asynchronous"
            } else {
                ""
            },
            entry
                .vendor_id
                .map_or_else(|| "none".to_owned(), |id| format!("{id:04X}")),
            entry.clsid,
        );
    }
    for codec in MF_CODECS {
        match hardware_choice(&entries, codec, None) {
            Some(entry) => println!("{codec:?} would run on hardware MFT {}", entry.name),
            None => println!("{codec:?}: no hardware MFT is registered"),
        }
        for vendor in [VENDOR_NVIDIA, VENDOR_AMD[0], VENDOR_INTEL] {
            if let Some(entry) = hardware_choice(&entries, codec, Some(vendor)) {
                println!(
                    "{codec:?} on a {vendor:04X} adapter would run on {}",
                    entry.name
                );
                let listed = entries.iter().any(|other| {
                    other.hardware && other.codec == codec && other.vendor_id == Some(vendor)
                });
                assert_eq!(
                    entry.vendor_id == Some(vendor),
                    listed,
                    "the adapter's vendor wins"
                );
            }
        }
        match backend.choice(&entries, codec) {
            Some((id, entry)) => {
                println!("{codec:?} is negotiated to {id} ({})", entry.name);
                assert_eq!(
                    id.as_str() == MF_HARDWARE_BACKEND_ID,
                    entry.hardware,
                    "a hardware MFT is offered by the hardware backend"
                );
                if !entry.hardware {
                    assert!(entry.is_microsoft_software());
                }
            }
            None => println!("{codec:?}: no Media Foundation encoder"),
        }
    }
    for entry in entries.iter().filter(|entry| entry.hardware) {
        assert!(entry.asynchronous, "hardware MFTs are asynchronous");
    }
}

#[test]
fn capability_negotiation_lists_media_foundation_beside_rav1e() {
    let backend = MediaFoundationBackend::new();
    let entries = backend.inventory().expect("list the encoder MFTs");
    let ports: Vec<Box<dyn EncodingPort>> = vec![Box::new(backend), Box::new(Rav1eBackend)];
    let mut described = Vec::new();
    for port in &ports {
        described.extend(block_on(port.describe_backends()).expect("describe"));
    }
    for descriptor in &described {
        println!(
            "{}: {} {:?} {:?}",
            descriptor.id,
            descriptor.display_name,
            descriptor.kind,
            descriptor.supported_video_codecs
        );
    }
    let ids: Vec<&str> = described.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        ids.last(),
        Some(&RAV1E_BACKEND_ID),
        "rav1e is still offered"
    );
    let has_hardware = entries.iter().any(|entry| entry.hardware);
    assert_eq!(ids.contains(&MF_HARDWARE_BACKEND_ID), has_hardware);
    if has_hardware {
        assert_eq!(ids[0], MF_HARDWARE_BACKEND_ID, "hardware MFTs come first");
        assert_ne!(described[0].kind, BackendKind::Software);
    }
    if software_choice(&entries, VideoCodec::H264).is_some() {
        let software = described
            .iter()
            .find(|d| d.id.as_str() == MF_SOFTWARE_BACKEND_ID)
            .expect("the Microsoft H.264 encoder is offered");
        assert!(software.supports_video_codec(VideoCodec::H264));
        assert_eq!(software.kind, BackendKind::Software);
        assert!(software.supports_b_frames);
    } else {
        println!("SKIPPED software part: no Microsoft H.264 encoder MFT");
    }
}

#[test]
fn h264_at_a_constant_bitrate_decodes_back_to_its_frames() {
    let test = "h264_at_a_constant_bitrate_decodes_back_to_its_frames";
    if software_present(test, VideoCodec::H264).is_none() || !tools_present(test) {
        return;
    }
    let count = 3 * FPS;
    let mut spent = Vec::new();
    for target_kbps in [400, 1_600] {
        let mut encoder = open(config(
            VideoCodec::H264,
            RateControlMode::ConstantBitrate {
                bitrate_kbps: target_kbps,
                buffer_ms: 1_000,
            },
        ))
        .expect("open the software H.264 encoder");
        let record = encoder.codec_config().expect("an avcC record at open");
        // Rows padded past the width: the encoder packs them.
        let packets = encode(encoder.as_mut(), count, WIDTH + 64, &[]);
        assert_eq!(packets.len(), count as usize, "one packet per frame");
        assert_record_matches_first_keyframe(
            VideoCodec::H264,
            &record,
            encoder.as_ref(),
            &packets[0],
        );

        assert_eq!(record[0], 1, "configurationVersion");
        assert_eq!(record[1], 100, "High profile");
        assert_eq!(record[4] & 3, 3, "4-byte NAL unit lengths");

        for (position, packet) in packets.iter().enumerate() {
            let index = index_of(packet);
            assert_eq!(index as usize, position, "no reordering without B-frames");
            assert_eq!(packet.dts, packet.pts);
            assert_eq!(packet.video_codec, Some(VideoCodec::H264));
            assert_eq!(
                packet.is_keyframe,
                index.is_multiple_of(FPS),
                "frame {index}"
            );
            let units = split_annex_b(&packet.data).expect("Annex B");
            let idr = units
                .iter()
                .any(|unit| h264_nal_type(unit) == h264_nal::IDR);
            assert_eq!(idr, packet.is_keyframe, "frame {index}: IDR flag");
            if packet.is_keyframe {
                let sps = units
                    .iter()
                    .find(|unit| h264_nal_type(unit) == h264_nal::SPS)
                    .expect("an SPS before each IDR");
                assert_eq!(parse_avc_sps(sps).unwrap().profile_idc, 100);
            }
        }

        let kbps = kbps(&packets, count);
        let decoded = decode(VideoCodec::H264, &packets, "cbr");
        let worst = assert_pictures_match(&decoded, count, 24.0);
        println!(
            "H.264 CBR {target_kbps} kbit/s: {kbps:.0} kbit/s spent, {count} pictures, worst PSNR {worst:.2} dB"
        );
        spent.push((target_kbps, kbps));
    }
    for &(target, kbps) in &spent {
        assert!(
            (0.8..=1.2).contains(&(kbps / f64::from(target))),
            "{kbps:.0} kbit/s for a {target} kbit/s target"
        );
    }
}

/// The range ffprobe reads in the H.264 stream itself: `pc` when full.
fn stream_range(packets: &[EncodedPacket], name: &str) -> String {
    let dir = scratch(name);
    let stream = dir.join("stream.h264");
    let bytes: Vec<u8> = packets
        .iter()
        .flat_map(|packet| packet.data.iter().copied())
        .collect();
    std::fs::write(&stream, bytes).expect("write the stream");
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-f", "h264", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=color_range"])
        .args(["-of", "csv=p=0"])
        .arg(&stream)
        .output()
        .expect("ffprobe runs");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// The full range a canvas chooses is written in the stream, where a
/// platform reads it: a stream has no container that says it. Microsoft's
/// encoder leaves the matrix out, which only files say then.
#[test]
fn h264_says_the_range_it_was_given() {
    const NAME: &str = "h264_says_the_range_it_was_given";
    if software_present(NAME, VideoCodec::H264).is_none() || !tools_present(NAME) {
        return;
    }
    for (matrix, range) in [
        (MatrixCoefficients::Bt709, ColorRange::Limited),
        (MatrixCoefficients::Bt709, ColorRange::Full),
        (MatrixCoefficients::Bt601, ColorRange::Limited),
        (MatrixCoefficients::Bt601, ColorRange::Full),
    ] {
        let mut asked = config(
            VideoCodec::H264,
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 1_000,
                buffer_ms: 1_000,
            },
        );
        asked.color_space = ColorSpace {
            matrix,
            range,
            ..ColorSpace::BT709_SDR
        };
        let mut encoder = open(asked).expect("the encoder takes the colour");
        let packets = encode(encoder.as_mut(), 5, WIDTH, &[]);
        assert_eq!(
            stream_range(&packets, "range") == "pc",
            range == ColorRange::Full,
            "{matrix:?} {range:?}"
        );
    }
}

#[test]
fn h264_b_frames_reorder_and_decode_in_presentation_order() {
    let test = "h264_b_frames_reorder_and_decode_in_presentation_order";
    if software_present(test, VideoCodec::H264).is_none() || !tools_present(test) {
        return;
    }
    let count = 2 * FPS;
    let mut settings = config(
        VideoCodec::H264,
        RateControlMode::VariableBitrate {
            average_kbps: 1_000,
            max_kbps: 2_000,
        },
    );
    settings.latency = LatencyMode::Balanced;
    settings.gop.max_b_frames = 2;
    let mut encoder = open(settings).expect("open with B-frames");
    let packets = encode(encoder.as_mut(), count, WIDTH, &[]);
    assert_eq!(packets.len(), count as usize);

    let reordered = packets
        .iter()
        .enumerate()
        .filter(|(position, packet)| index_of(packet) as usize != *position)
        .count();
    assert!(reordered > 0, "B-frames come out in decode order");
    let mut previous = i64::MIN;
    for packet in &packets {
        assert!(packet.dts.ticks <= packet.pts.ticks, "decoded before shown");
        assert!(packet.dts.ticks > previous, "decoding times increase");
        previous = packet.dts.ticks;
    }
    let types = picture_types(VideoCodec::H264, &packets, "b-types");
    let b_pictures = types.iter().filter(|kind| kind.as_str() == "B").count();
    println!("H.264 with 2 B-frames: {reordered} packets reordered, {b_pictures} B pictures");
    assert!(b_pictures > 0, "ffprobe finds B pictures: {types:?}");

    let decoded = decode(VideoCodec::H264, &packets, "b-frames");
    let worst = assert_pictures_match(&decoded, count, 28.0);
    println!("H.264 B-frames: worst PSNR {worst:.2} dB");
}

/// Asked for no B-frames, the encoder makes none in any latency mode. Those
/// it adds of its own are shown before their decoding time, which the
/// timestamp guards of the recordings and streams refuse, with every
/// picture after them up to the next keyframe.
#[test]
fn h264_makes_no_b_frames_of_its_own_in_any_latency_mode() {
    let test = "h264_makes_no_b_frames_of_its_own_in_any_latency_mode";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    for latency in [
        LatencyMode::ZeroLatency,
        LatencyMode::LowLatency,
        LatencyMode::Balanced,
        LatencyMode::HighQuality,
    ] {
        let mut settings = config(
            VideoCodec::H264,
            RateControlMode::ConstantBitrate {
                bitrate_kbps: 1_000,
                buffer_ms: 1_000,
            },
        );
        settings.latency = latency;
        let mut encoder = open(settings).expect("open without B-frames");
        let packets = encode(encoder.as_mut(), 2 * FPS, WIDTH, &[]);
        assert_eq!(packets.len(), 2 * FPS as usize, "{latency:?}");
        let early = packets
            .iter()
            .filter(|packet| packet.pts.ticks < packet.dts.ticks)
            .count();
        assert_eq!(
            early, 0,
            "{latency:?}: packets shown before they are decoded"
        );
        for (place, packet) in packets.iter().enumerate() {
            assert_eq!(index_of(packet) as usize, place, "{latency:?}: in order");
        }
    }
}

/// The encode loop skips frames and captures jitter: with B-frames every
/// packet still finds the frame it holds.
#[test]
fn h264_b_frames_keep_their_frames_through_skips_and_jitter() {
    let test = "h264_b_frames_keep_their_frames_through_skips_and_jitter";
    if software_present(test, VideoCodec::H264).is_none() || !tools_present(test) {
        return;
    }
    let mut settings = config(
        VideoCodec::H264,
        RateControlMode::ConstantQuality { quality: 20 },
    );
    settings.latency = LatencyMode::HighQuality;
    settings.gop.max_b_frames = 2;
    let mut encoder = open(settings).expect("open with B-frames");
    let fed: Vec<u32> = (0..60)
        .filter(|index| ![10, 11, 25, 40, 41, 42].contains(index))
        .collect();
    // Up to 4 ms early or late, at 90 kHz.
    let jitter = |index: u32| (i64::from(index % 5) - 2) * 180;
    let mut packets = Vec::new();
    for &index in &fed {
        let at = frame(index, WIDTH).with_pts(Timestamp::new(
            180_000 + i64::from(index) * 3_000 + jitter(index),
            90_000,
        ));
        encoder.feed(&at).expect("feed a frame");
        encoder.drain(&mut packets).expect("drain");
    }
    encoder.flush(&mut packets).expect("flush");
    assert_eq!(packets.len(), fed.len());

    let mut shown: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
    shown.sort_unstable();
    let expected: Vec<i64> = fed
        .iter()
        .map(|&index| 180_000 + i64::from(index) * 3_000 + jitter(index))
        .collect();
    assert_eq!(shown, expected, "every packet holds its own frame's time");
    let mut previous = i64::MIN;
    for packet in &packets {
        assert!(packet.dts.ticks <= packet.pts.ticks, "decoded before shown");
        assert!(packet.dts.ticks > previous, "decoding times increase");
        previous = packet.dts.ticks;
    }
    let decoded = decode(VideoCodec::H264, &packets, "b-skips");
    assert_eq!(decoded.len(), fed.len());
    for (picture_out, &index) in decoded.iter().zip(&fed) {
        let db = psnr(&picture(index, WIDTH), picture_out);
        assert!(db >= 28.0, "frame {index}: {db:.2} dB");
    }
    // ffprobe lists the decoded pictures in presentation order with the
    // byte position of the packet each came from: the packet there holds
    // the time of the frame shown at that place.
    let mut starts = Vec::with_capacity(packets.len());
    let mut offset = 0;
    for packet in &packets {
        starts.push(offset);
        offset += packet.data.len();
    }
    let positions = frame_positions(VideoCodec::H264, &packets, "b-skips-positions");
    assert_eq!(positions.len(), fed.len());
    for (shown_at, position) in positions.iter().enumerate() {
        let packet = starts
            .iter()
            .position(|start| start == position)
            .unwrap_or_else(|| {
                panic!("picture {shown_at} from byte {position}, no packet starts there")
            });
        assert_eq!(
            packets[packet].pts.ticks, expected[shown_at],
            "picture {shown_at} comes from packet {packet}"
        );
    }
}

#[test]
fn h264_keyframes_come_on_request_and_with_every_frame_at_interval_zero() {
    let test = "h264_keyframes_come_on_request_and_with_every_frame_at_interval_zero";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    let mut settings = config(
        VideoCodec::H264,
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 800,
            buffer_ms: 1_000,
        },
    );
    settings.gop.keyframe_interval_frames = 300;
    let mut encoder = open(settings.clone()).expect("open");
    let packets = encode(encoder.as_mut(), 40, WIDTH, &[13, 27]);
    let keyframes: Vec<u32> = packets
        .iter()
        .filter(|packet| packet.is_keyframe)
        .map(index_of)
        .collect();
    assert_eq!(keyframes, vec![0, 13, 27]);

    settings.gop.keyframe_interval_frames = 0;
    let mut all_intra = open(settings).expect("open");
    let packets = encode(all_intra.as_mut(), 10, WIDTH, &[]);
    assert!(packets.iter().all(|packet| packet.is_keyframe));
}

#[test]
fn h264_quality_and_qp_change_the_stream_size_and_decode() {
    let test = "h264_quality_and_qp_change_the_stream_size_and_decode";
    if software_present(test, VideoCodec::H264).is_none() || !tools_present(test) {
        return;
    }
    let count = FPS;
    let mut sizes = Vec::new();
    for (name, rate_control) in [
        (
            "quality 12",
            RateControlMode::ConstantQuality { quality: 12 },
        ),
        (
            "quality 40",
            RateControlMode::ConstantQuality { quality: 40 },
        ),
        ("QP 16", RateControlMode::ConstantQuantization { qp: 16 }),
        ("QP 40", RateControlMode::ConstantQuantization { qp: 40 }),
    ] {
        let mut encoder =
            open(config(VideoCodec::H264, rate_control)).expect("open a quality mode");
        let packets = encode(encoder.as_mut(), count, WIDTH, &[]);
        let decoded = decode(VideoCodec::H264, &packets, "quality");
        let worst = assert_pictures_match(&decoded, count, 20.0);
        let bytes = total_bytes(&packets);
        println!("H.264 {name}: {bytes} bytes, worst PSNR {worst:.2} dB");
        sizes.push((bytes, worst));
    }
    assert!(
        sizes[0].0 > sizes[1].0,
        "better quality spends more: {sizes:?}"
    );
    assert!(sizes[0].1 > sizes[1].1, "and looks better: {sizes:?}");
    assert!(sizes[2].0 > sizes[3].0, "a lower QP spends more: {sizes:?}");
    assert!(sizes[2].1 > sizes[3].1, "and looks better: {sizes:?}");
}

#[test]
fn hevc_on_the_microsoft_software_encoder_decodes_back() {
    let test = "hevc_on_the_microsoft_software_encoder_decodes_back";
    if software_present(test, VideoCodec::Hevc).is_none() || !tools_present(test) {
        return;
    }
    let count = 2 * FPS;
    let target_kbps = 800;
    let mut encoder = open(config(
        VideoCodec::Hevc,
        RateControlMode::ConstantBitrate {
            bitrate_kbps: target_kbps,
            buffer_ms: 1_000,
        },
    ))
    .expect("open the software HEVC encoder");
    let record = encoder.codec_config().expect("an hvcC record at open");
    let packets = encode(encoder.as_mut(), count, WIDTH, &[45]);
    assert_eq!(packets.len(), count as usize);
    assert_record_matches_first_keyframe(VideoCodec::Hevc, &record, encoder.as_ref(), &packets[0]);
    assert_eq!(record[0], 1, "configurationVersion");
    assert_eq!(record[1] & 0x1F, 1, "Main profile");
    for (position, packet) in packets.iter().enumerate() {
        let index = index_of(packet);
        assert_eq!(index as usize, position);
        assert_eq!(packet.video_codec, Some(VideoCodec::Hevc));
        let keyframe = index.is_multiple_of(FPS) || index == 45;
        assert_eq!(packet.is_keyframe, keyframe, "frame {index}");
        let units = split_annex_b(&packet.data).expect("Annex B");
        if keyframe {
            assert!(units
                .iter()
                .any(|unit| hevc_nal_type(unit) == hevc_nal::VPS));
        }
    }
    let kbps = kbps(&packets, count);
    let decoded = decode(VideoCodec::Hevc, &packets, "hevc");
    let worst = assert_pictures_match(&decoded, count, 28.0);
    println!("HEVC CBR {target_kbps} kbit/s: {kbps:.0} kbit/s spent, worst PSNR {worst:.2} dB");
    assert!(
        (0.8..=1.2).contains(&(kbps / f64::from(target_kbps))),
        "{kbps:.0} kbit/s for a {target_kbps} kbit/s target"
    );

    // B-frames, when this encoder takes them.
    let mut settings = config(
        VideoCodec::Hevc,
        RateControlMode::ConstantQuality { quality: 26 },
    );
    settings.latency = LatencyMode::Balanced;
    settings.gop.max_b_frames = 2;
    match open(settings) {
        Ok(mut encoder) => {
            let packets = encode(encoder.as_mut(), count, WIDTH, &[]);
            let reordered = packets
                .iter()
                .enumerate()
                .filter(|(position, packet)| index_of(packet) as usize != *position)
                .count();
            let decoded = decode(VideoCodec::Hevc, &packets, "hevc-b");
            let worst = assert_pictures_match(&decoded, count, 28.0);
            println!(
                "HEVC with 2 B-frames: {reordered} packets reordered, worst PSNR {worst:.2} dB"
            );
        }
        Err(error) => {
            assert!(
                matches!(error, EncoderError::UnsupportedConfig(_)),
                "a refusal names the setting: {error}"
            );
            println!("HEVC B-frames refused: {error}");
        }
    }
}

#[test]
fn frames_the_session_cannot_read_and_configs_it_cannot_honour_are_refused() {
    let test = "frames_the_session_cannot_read_and_configs_it_cannot_honour_are_refused";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    let cbr = RateControlMode::ConstantBitrate {
        bitrate_kbps: 800,
        buffer_ms: 1_000,
    };
    let refused =
        open(config(VideoCodec::Av1, cbr)).expect_err("AV1 is not a Media Foundation codec here");
    assert!(
        matches!(refused, EncoderError::UnsupportedConfig(_)),
        "{refused}"
    );
    let mut odd = config(VideoCodec::H264, cbr);
    odd.width = 321;
    assert!(matches!(open(odd), Err(EncoderError::UnsupportedConfig(_))));
    let wrong_port = block_on(MediaFoundationBackend::new().open_video_encoder(
        &BackendId::new("software.other"),
        config(VideoCodec::H264, cbr),
    ));
    assert!(wrong_port.is_err());

    let mut encoder = open(config(VideoCodec::H264, cbr)).expect("open");
    let mut small = frame(0, WIDTH);
    if let VideoFrame::Cpu { width, .. } = &mut small {
        *width = WIDTH / 2;
    }
    assert!(matches!(
        encoder.feed(&small),
        Err(EncoderError::InvalidFrame(_))
    ));
    let short = VideoFrame::Cpu {
        format: PixelFormat::Nv12,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(vec![0_u8; 16]),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(0, 90_000),
    };
    assert!(matches!(
        encoder.feed(&short),
        Err(EncoderError::InvalidFrame(_))
    ));
    encoder
        .feed(&frame(0, WIDTH))
        .expect("a good frame still goes in");
    let mut packets = Vec::new();
    encoder.flush(&mut packets).expect("flush");
    assert_eq!(packets.len(), 1);
    assert!(matches!(
        encoder.feed(&frame(1, WIDTH)),
        Err(EncoderError::InvalidFrame(_))
    ));
}

/// The emergency slate of Instant Delay (TASK.md 17.6c, ADR-0301) on the
/// Microsoft software H.264 encoder: the same `avcC` as a live session with
/// the same settings, and a decoder that got the live session's headers
/// decodes the slate spliced after live pictures.
#[test]
fn the_slate_of_an_h264_stream_plays_on_the_live_streams_headers() {
    let test = "the_slate_of_an_h264_stream_plays_on_the_live_streams_headers";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    let config = config(
        VideoCodec::H264,
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_500,
            buffer_ms: 1_000,
        },
    );
    let mut live = open(config.clone()).expect("the live session opens");
    let live_packets = encode(live.as_mut(), FPS, WIDTH, &[]);
    let mut second = open(config).expect("a second session opens beside it");
    let slate = prepare_slate_video(second.as_mut()).expect("the slate encodes");
    assert_eq!(slate.packets().len(), FPS as usize);
    assert!(slate.packets()[0].is_keyframe);
    assert_eq!(slate.codec_config(), live.codec_config().as_ref());
    assert!(slate.codec_config().is_some());

    if !tools_present(test) {
        return;
    }
    let spliced: Vec<_> = live_packets
        .iter()
        .chain(slate.packets())
        .cloned()
        .collect();
    let decoded = decode(VideoCodec::H264, &spliced, "slate");
    assert_eq!(decoded.len(), 2 * FPS as usize);
    for (index, picture) in decoded[FPS as usize..].iter().enumerate() {
        for (x, y) in [(10, 10), (WIDTH / 2, HEIGHT / 2), (WIDTH - 10, 200)] {
            assert!(!on_sign(WIDTH, HEIGHT, x, y));
            let luma = picture[(y * WIDTH + x) as usize];
            assert!(
                luma.abs_diff(BACKGROUND_LUMA) <= 6,
                "slate picture {index} has luma {luma} at {x},{y}"
            );
        }
        let sign = picture[(HEIGHT / 2 * WIDTH + WIDTH / 2 - HEIGHT / 16) as usize];
        assert!(
            sign.abs_diff(SIGN_LUMA) <= 12,
            "slate picture {index} has luma {sign} on its sign"
        );
    }
}

#[test]
fn stored_h264_decodes_to_its_pictures_at_their_own_times() {
    let test = "stored_h264_decodes_to_its_pictures_at_their_own_times";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    let config = config(
        VideoCodec::H264,
        RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_500,
            buffer_ms: 1_000,
        },
    );
    let mut live = open(config).expect("the live session opens");
    let packets = encode(live.as_mut(), 3 * FPS, WIDTH, &[]);
    // From the second keyframe on, as a catch-up starts.
    let stored = &packets[FPS as usize..];
    assert!(stored[0].is_keyframe);
    let mut decoder = MediaFoundationDecoding
        .open(&DecodedVideo {
            codec: VideoCodec::H264,
            width: WIDTH,
            height: HEIGHT,
            frame_rate: FrameRate { num: FPS, den: 1 },
            color_space: ColorSpace::BT709_SDR,
            codec_config: live.codec_config(),
        })
        .expect("the decoder opens");
    let mut pictures = Vec::new();
    for packet in stored {
        decoder.feed(packet).expect("a stored packet decodes");
        decoder.drain(&mut pictures).expect("drain");
    }
    decoder.flush(&mut pictures).expect("flush");
    assert_eq!(pictures.len(), stored.len());
    for (picture, packet) in pictures.iter().zip(stored) {
        assert_eq!(picture.pts(), packet.pts);
        assert_eq!(picture.size(), (WIDTH, HEIGHT));
        assert_eq!(picture.format(), PixelFormat::Nv12);
    }
    let VideoFrame::Cpu { data, .. } = &pictures[0] else {
        panic!("a CPU picture")
    };
    let db = psnr(data, &self::picture(FPS, WIDTH));
    assert!(db > 25.0, "{db:.1} dB");
}

/// Whether a VP8 or VP9 frame says it is a keyframe: the first bit of a
/// VP8 frame tag (RFC 6386, section 9.1), the frame type of a VP9
/// uncompressed header at profile 0 (section 6.2 of its specification).
fn is_vpx_keyframe(codec: VideoCodec, frame: &[u8]) -> bool {
    if codec == VideoCodec::Vp8 {
        return frame[0] & 1 == 0;
    }
    assert_eq!(frame[0] >> 4, 0b1000, "a VP9 frame marker at profile 0");
    frame[0] & 0b1100 == 0
}

#[test]
fn vp8_and_vp9_on_the_microsoft_software_encoder_decode_back() {
    let test = "vp8_and_vp9_on_the_microsoft_software_encoder_decode_back";
    for codec in [VideoCodec::Vp8, VideoCodec::Vp9] {
        if software_present(test, codec).is_none() || !tools_present(test) {
            return;
        }
        let count = 2 * FPS;
        let mut spent = Vec::new();
        for target_kbps in [600, 2_400] {
            let rate = RateControlMode::ConstantBitrate {
                bitrate_kbps: target_kbps,
                buffer_ms: 1_000,
            };
            let mut encoder = open(config(codec, rate)).expect("open the software encoder");
            assert_eq!(encoder.codec_config(), None, "{codec:?} needs no record");
            let packets = encode(encoder.as_mut(), count, WIDTH + 64, &[45]);
            assert_eq!(packets.len(), count as usize, "one packet per frame");
            for (position, packet) in packets.iter().enumerate() {
                let index = index_of(packet);
                assert_eq!(index as usize, position);
                assert_eq!(packet.dts, packet.pts);
                assert_eq!(packet.video_codec, Some(codec));
                assert_eq!(packet.framing, PacketFraming::Raw);
                assert_eq!(
                    is_vpx_keyframe(codec, &packet.data),
                    packet.is_keyframe,
                    "{codec:?} frame {index}: the flag says what the frame is"
                );
                if index.is_multiple_of(FPS) || index == 45 {
                    assert!(packet.is_keyframe, "{codec:?} frame {index}");
                }
            }
            let kbps = kbps(&packets, count);
            let decoded = decode(codec, &packets, "vpx");
            let worst = assert_pictures_match(&decoded, count, 24.0);
            println!("{codec:?} CBR {target_kbps} kbit/s: {kbps:.0} kbit/s spent, worst PSNR {worst:.2} dB");
            spent.push((target_kbps, kbps));
        }
        for &(target, kbps) in &spent {
            assert!(
                // Two seconds with three keyframes: libvpx spends the first
                // ones ahead of its buffer.
                (0.6..=1.5).contains(&(kbps / f64::from(target))),
                "{codec:?}: {kbps:.0} kbit/s for a {target} kbit/s target"
            );
        }
    }
}

#[test]
fn vp8_and_vp9_quality_changes_the_stream_size_and_b_frames_are_refused() {
    let test = "vp8_and_vp9_quality_changes_the_stream_size_and_b_frames_are_refused";
    for codec in [VideoCodec::Vp8, VideoCodec::Vp9] {
        if software_present(test, codec).is_none() || !tools_present(test) {
            return;
        }
        let mut sizes = Vec::new();
        for (name, rate_control) in [
            (
                "quality 12",
                RateControlMode::ConstantQuality { quality: 12 },
            ),
            (
                "quality 40",
                RateControlMode::ConstantQuality { quality: 40 },
            ),
            ("QP 16", RateControlMode::ConstantQuantization { qp: 16 }),
            ("QP 40", RateControlMode::ConstantQuantization { qp: 40 }),
        ] {
            let mut encoder = open(config(codec, rate_control)).expect("open a quality mode");
            let packets = encode(encoder.as_mut(), FPS, WIDTH, &[]);
            let decoded = decode(codec, &packets, "vpx-quality");
            let worst = assert_pictures_match(&decoded, FPS, 20.0);
            let bytes = total_bytes(&packets);
            println!("{codec:?} {name}: {bytes} bytes, worst PSNR {worst:.2} dB");
            sizes.push((bytes, worst));
        }
        assert!(sizes[0].0 > sizes[1].0, "{codec:?}: {sizes:?}");
        assert!(sizes[0].1 > sizes[1].1, "{codec:?}: {sizes:?}");
        assert!(sizes[2].0 > sizes[3].0, "{codec:?}: {sizes:?}");
        assert!(sizes[2].1 > sizes[3].1, "{codec:?}: {sizes:?}");

        let mut settings = config(codec, RateControlMode::ConstantQuality { quality: 26 });
        settings.latency = LatencyMode::Balanced;
        settings.gop.max_b_frames = 1;
        let refused = open(settings).expect_err("no B-frames");
        assert!(refused.to_string().contains("no B-frames"), "{refused}");
    }
}

const fn cbr(bitrate_kbps: u32) -> RateControlMode {
    RateControlMode::ConstantBitrate {
        bitrate_kbps,
        buffer_ms: 1_000,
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

/// A stream's bitrate moves while it runs, the bits follow and the record
/// stays: on the H.264 encoder itself, with no keyframe, through a second
/// session for the others.
#[test]
fn a_running_encoder_takes_another_bitrate() {
    let test = "a_running_encoder_takes_another_bitrate";
    for codec in MF_CODECS {
        if software_present(test, codec).is_none() || !tools_present(test) {
            continue;
        }
        let mut settings = config(codec, cbr(400));
        settings.gop.keyframe_interval_frames = 300;
        let mut encoder = open(settings).expect("open");
        let record = encoder.codec_config();
        let mut packets = feed(encoder.as_mut(), 0..60);
        encoder.switch_rate(cbr(1_600), false).expect("switch");
        assert_eq!(encoder.config().rate_control, cbr(1_600));
        packets.extend(feed(encoder.as_mut(), 60..120));
        encoder.flush(&mut packets).expect("flush");
        assert_eq!(packets.len(), 120, "{codec:?}: no frame lost");
        assert_eq!(encoder.codec_config(), record);
        assert_eq!(
            packets[60].is_keyframe,
            codec != VideoCodec::H264,
            "{codec:?}"
        );
        let (before, after) = packets.split_at(60);
        let (slow, fast) = (kbps(before, 60), kbps(&after[15..], 45));
        println!("{codec:?} from 400 to 1600 kbit/s: {slow:.0}, then {fast:.0} kbit/s");
        assert!(fast > 2.0 * slow, "{codec:?}: {slow:.0}, then {fast:.0}");
        let decoded = decode(codec, &packets, "bitrate-switch");
        assert_pictures_match(&decoded, 120, 22.0);

        let refused = encoder.switch_rate(cbr(800), false);
        assert!(refused.is_err(), "a flushed encoder switches no more");
    }
}

/// Record's constant quality becomes a stream's constant bitrate and back
/// (ADR-0090): each switch starts on a keyframe, loses no frame, and the
/// file and the stream keep the record they opened with.
#[test]
fn a_running_encoder_takes_another_kind_of_rate_control() {
    let test = "a_running_encoder_takes_another_kind_of_rate_control";
    let quality = RateControlMode::ConstantQuality { quality: 23 };
    for codec in MF_CODECS {
        if software_present(test, codec).is_none() || !tools_present(test) {
            continue;
        }
        let mut settings = config(codec, quality);
        settings.gop.keyframe_interval_frames = 300;
        let mut encoder = open(settings).expect("open");
        let record = encoder.codec_config();
        let mut packets = feed(encoder.as_mut(), 0..20);
        encoder.switch_rate(cbr(800), false).expect("to a bitrate");
        assert_eq!(encoder.config().rate_control, cbr(800));
        packets.extend(feed(encoder.as_mut(), 20..40));
        encoder.switch_rate(quality, true).expect("and back");
        packets.extend(feed(encoder.as_mut(), 40..60));
        encoder.flush(&mut packets).expect("flush");
        let shown: Vec<u32> = packets.iter().map(index_of).collect();
        assert_eq!(
            shown,
            (0..60).collect::<Vec<_>>(),
            "{codec:?}: every frame once"
        );
        let keyframes: Vec<u32> = packets
            .iter()
            .filter(|packet| packet.is_keyframe)
            .map(index_of)
            .collect();
        assert_eq!(keyframes, vec![0, 20, 40], "{codec:?}");
        assert_eq!(encoder.codec_config(), record, "{codec:?}");
        let decoded = decode(codec, &packets, "kind-switch");
        assert_pictures_match(&decoded, 60, 22.0);
    }
}

/// The two rates of the app at its own size write the same parameter
/// sets, so its files stay valid when a stream joins a recording.
#[test]
fn the_apps_rates_share_their_parameter_sets_at_every_canvas_size() {
    let test = "the_apps_rates_share_their_parameter_sets_at_every_canvas_size";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    for (width, height, fps) in [
        (1_280, 720, 30),
        (1_920, 1_080, 30),
        (1_920, 1_080, 60),
        (1_080, 1_920, 60),
        (2_560, 1_440, 60),
        (1_440, 2_560, 60),
        (3_840, 2_160, 60),
        (2_160, 3_840, 30),
    ] {
        let mut settings = config(
            VideoCodec::H264,
            RateControlMode::ConstantQuality { quality: 23 },
        );
        (settings.width, settings.height) = (width, height);
        settings.frame_rate = FrameRate { num: fps, den: 1 };
        let mut encoder = open(settings).expect("open");
        for kbps in [2_500, 6_000] {
            encoder
                .switch_rate(cbr(kbps), false)
                .unwrap_or_else(|error| panic!("{width}x{height}, {fps} fps, {kbps}: {error}"));
        }
    }
}

#[test]
fn a_trial_tells_whether_a_config_encodes() {
    let test = "a_trial_tells_whether_a_config_encodes";
    if software_present(test, VideoCodec::H264).is_none() {
        return;
    }
    let backend = MediaFoundationBackend::new();
    let software = BackendId::new(MF_SOFTWARE_BACKEND_ID);
    let mut full_hd = config(
        VideoCodec::H264,
        RateControlMode::ConstantQuality { quality: 23 },
    );
    (full_hd.width, full_hd.height) = (1_920, 1_080);
    backend
        .trial(&software, full_hd.clone(), cbr(6_000))
        .expect("1080p");
    // A switch it cannot make fails the trial too.
    assert!(backend.trial(&software, full_hd.clone(), cbr(0)).is_err());
    full_hd.width = 8_192;
    assert!(backend.trial(&software, full_hd, cbr(6_000)).is_err());
    let other = BackendId::new("software.other");
    let small = config(VideoCodec::H264, cbr(800));
    assert!(backend.trial(&other, small.clone(), cbr(900)).is_err());

    // It says how far the encoder came.
    let stopped = |id: &BackendId, config: VideoEncoderConfig, then| {
        backend.tried(id, config, then).unwrap_err().0
    };
    assert_eq!(
        stopped(&other, small.clone(), cbr(900)),
        CardRefusal::NotListed
    );
    assert_eq!(
        stopped(&software, small.clone(), cbr(0)),
        CardRefusal::RateChange
    );
    let mut wide = small;
    wide.width = 8_192;
    assert_eq!(stopped(&software, wide, cbr(900)), CardRefusal::Settings);
}

/// The threads the user gives Microsoft's encoder (ADR-0345), up to the
/// 16 it takes: every count gives every picture.
#[test]
fn h264_on_any_number_of_threads_decodes_back_to_its_frames() {
    let test = "h264_on_any_number_of_threads_decodes_back_to_its_frames";
    if software_present(test, VideoCodec::H264).is_none() || !tools_present(test) {
        return;
    }
    let count = FPS;
    for threads in [1, 3, 16, 64] {
        let backend =
            MediaFoundationBackend::new().with_software_threads(std::num::NonZeroU8::new(threads));
        let mut encoder = block_on(backend.open_video_encoder(
            &BackendId::new(MF_SOFTWARE_BACKEND_ID),
            config(
                VideoCodec::H264,
                RateControlMode::ConstantBitrate {
                    bitrate_kbps: 1_600,
                    buffer_ms: 1_000,
                },
            ),
        ))
        .expect("the software encoder opens");
        let packets = encode(encoder.as_mut(), count, WIDTH, &[]);
        assert_eq!(packets.len(), count as usize, "{threads} threads");
        let decoded = decode(VideoCodec::H264, &packets, &format!("threads-{threads}"));
        assert_pictures_match(&decoded, count, 24.0);
    }
}
