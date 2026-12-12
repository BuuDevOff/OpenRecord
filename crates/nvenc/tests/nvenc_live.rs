//! NVENC on this machine's GPU (ADR-0018).
//!
//! `smoke` is the gate for the hand-written FFI: every structure handed to
//! the driver is followed by 256 bytes of `0xA5`, and any call that changes
//! them fails. It also checks values the declared layout must read back
//! sensibly: codec, profile and preset GUIDs, NV12 input, size limits,
//! the preset's GOP and rate control, and the bitstream of a few encoded
//! pictures. Machines without an NVIDIA GPU or driver skip it.

#![cfg(windows)]

use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode,
    VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_gpu::d3d11::{
    AdapterPreference, D3d11Device, TexturePool, TexturePoolConfig, NVIDIA_VENDOR_ID,
};
use openrecord_media_core::{ColorSpace, FrameRate, GpuTextureHandle, PixelFormat, VideoFrame};
use openrecord_nvenc::bitstream::{self, h264_nal, hevc_nal};
use openrecord_nvenc::config::Codec;
use openrecord_nvenc::{NvencBackend, Probe, BUFFER_FORMAT_NV12, NVENC_BACKEND_ID};

/// The canary pattern written after each structure.
const CANARY: u8 = 0xA5;

/// The NVIDIA device and a backend with canaries, or `None` (and a
/// SKIPPED line) when this machine has no NVENC.
fn backend() -> Option<(Arc<D3d11Device>, NvencBackend, Probe)> {
    let device = match D3d11Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID)) {
        Ok(device) => device,
        Err(error) => {
            println!("SKIPPED: no NVIDIA adapter: {error}");
            return None;
        }
    };
    let backend = NvencBackend::with_guard_fill(Arc::clone(&device), CANARY);
    match backend.probe() {
        Ok(probe) => Some((device, backend, probe)),
        Err(error) if error.to_string().contains("NVENC is not available") => {
            println!("SKIPPED: {error}");
            None
        }
        Err(error) => panic!("probing NVENC failed: {error}"),
    }
}

fn config(codec: VideoCodec, width: u32, height: u32, b_frames: u8) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec,
        input_pixel_format: PixelFormat::Nv12,
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 1_000,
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

fn frame(handle: &GpuTextureHandle, width: u32, height: u32, index: i64) -> VideoFrame {
    VideoFrame::Gpu {
        format: PixelFormat::Nv12,
        width,
        height,
        handle: handle.clone(),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

fn nal_types(codec: VideoCodec, packet: &EncodedPacket) -> Vec<u8> {
    bitstream::split_annex_b(&packet.data)
        .expect("Annex B packet")
        .into_iter()
        .map(|unit| match codec {
            VideoCodec::Hevc => bitstream::hevc_nal_type(unit),
            _ => bitstream::h264_nal_type(unit),
        })
        .collect()
}

/// Encode `count` pictures alternating between two textures, submitting
/// picture 3 twice in a row (the second time while the first is still
/// mapped, which takes the copy path), then flush.
fn encode(
    device: &Arc<D3d11Device>,
    backend: &NvencBackend,
    codec: VideoCodec,
    b_frames: u8,
    count: i64,
) -> (Box<dyn VideoEncoder + Send>, Vec<EncodedPacket>) {
    let (width, height) = (256, 144);
    let mut encoder = block_on(backend.open_video_encoder(
        &BackendId::new(NVENC_BACKEND_ID),
        config(codec, width, height, b_frames),
    ))
    .unwrap_or_else(|error| panic!("opening {codec:?} with {b_frames} B-frames: {error}"));
    let pool = TexturePool::new(
        Arc::clone(device),
        TexturePoolConfig::nv12_render_target(2, 2),
    )
    .unwrap();
    let textures = [
        pool.acquire(width, height).unwrap().into_handle(),
        pool.acquire(width, height).unwrap().into_handle(),
    ];
    let mut packets = Vec::new();
    let mut index = 0;
    while index < count {
        let texture = &textures[usize::try_from(index % 2).unwrap()];
        encoder.feed(&frame(texture, width, height, index)).unwrap();
        if index == 3 {
            // Same texture again, before draining.
            index += 1;
            encoder.feed(&frame(texture, width, height, index)).unwrap();
        }
        encoder.drain(&mut packets).unwrap();
        index += 1;
    }
    encoder.flush(&mut packets).unwrap();
    (encoder, packets)
}

fn check_stream(codec: VideoCodec, b_frames: u8, count: i64, packets: &[EncodedPacket]) {
    assert_eq!(
        packets.len(),
        usize::try_from(count).unwrap(),
        "one packet per picture"
    );
    let first = nal_types(codec, &packets[0]);
    println!("{codec:?} first packet NAL types: {first:?}");
    let (parameter_sets, idr): (&[u8], fn(u8) -> bool) = match codec {
        VideoCodec::Hevc => (&[hevc_nal::VPS, hevc_nal::SPS, hevc_nal::PPS], |nal| {
            (16..=21).contains(&nal)
        }),
        _ => (&[h264_nal::SPS, h264_nal::PPS], |nal| nal == h264_nal::IDR),
    };
    for set in parameter_sets {
        assert!(first.contains(set), "parameter set {set} in {first:?}");
    }
    assert!(first.iter().any(|nal| idr(*nal)), "IDR slice in {first:?}");
    assert!(packets[0].is_keyframe, "the first packet is an IDR picture");
    let mut presented: Vec<i64> = packets.iter().map(|packet| packet.pts.ticks).collect();
    let mut last_dts = i64::MIN;
    for packet in packets {
        assert!(packet.dts.ticks <= packet.pts.ticks, "{packet:?}");
        assert!(packet.dts.ticks > last_dts, "dts increases: {packet:?}");
        last_dts = packet.dts.ticks;
        assert_eq!(packet.video_codec, Some(codec));
    }
    let in_order = presented.windows(2).all(|pair| pair[0] < pair[1]);
    if b_frames == 0 {
        assert!(in_order, "without B-frames packets come in display order");
    }
    presented.sort_unstable();
    let expected: Vec<i64> = (0..count)
        .map(|index| FrameRate::FPS_30.pts(index).ticks)
        .collect();
    assert_eq!(presented, expected, "every picture exactly once");
}

#[test]
fn smoke() {
    let Some((device, backend, probe)) = backend() else {
        return;
    };
    println!("{probe:#?}");
    assert!(probe.max_api_version.major >= 13, "{probe:?}");
    for codec in [Codec::H264, Codec::Hevc] {
        let found = probe
            .codecs
            .iter()
            .find(|found| found.codec == codec)
            .unwrap_or_else(|| panic!("{codec:?} is listed by every NVENC GPU since Maxwell"));
        assert!(found.profile_listed, "{codec:?} profile GUID: {found:?}");
        assert_eq!(found.presets_listed, 7, "P1 to P7 GUIDs: {found:?}");
        assert!(
            found.input_formats.contains(&BUFFER_FORMAT_NV12),
            "NV12 input: {found:?}"
        );
        let caps = found.caps;
        assert!((1..=512).contains(&caps.min_width), "{caps:?}");
        assert!((1..=512).contains(&caps.min_height), "{caps:?}");
        assert!((2048..=16384).contains(&caps.max_width), "{caps:?}");
        assert!((2048..=16384).contains(&caps.max_height), "{caps:?}");
        assert!(caps.max_b_frames <= 16, "{caps:?}");
        assert!((1..=16).contains(&found.encoder_engines), "{found:?}");
        let preset = found.preset_p4_low_latency;
        assert!(preset.gop_length > 0, "{preset:?}");
        assert!((1..=8).contains(&preset.frame_interval_p), "{preset:?}");
        assert!(preset.rate_control_mode <= 2, "{preset:?}");
        assert!(preset.idr_period > 0, "{preset:?}");
        assert!(preset.vui_video_format <= 5, "{preset:?}");
    }
    let described = block_on(backend.describe_backends()).unwrap();
    assert_eq!(described.len(), 1, "{described:?}");

    let (h264, packets) = encode(&device, &backend, VideoCodec::H264, 0, 12);
    check_stream(VideoCodec::H264, 0, 12, &packets);
    let record = h264.codec_config().expect("avcC");
    assert_eq!(record[0], 1, "avcC version");
    assert_eq!(record[1], 100, "High profile");
    drop(h264);

    let hevc_b_frames = probe
        .codecs
        .iter()
        .find(|found| found.codec == Codec::Hevc)
        .map_or(0, |found| {
            u8::try_from(found.caps.max_b_frames.min(2)).unwrap()
        });
    let (hevc, packets) = encode(&device, &backend, VideoCodec::Hevc, hevc_b_frames, 12);
    check_stream(VideoCodec::Hevc, hevc_b_frames, 12, &packets);
    let record = hevc.codec_config().expect("hvcC");
    assert_eq!(record[0], 1, "hvcC version");
    assert_eq!(record[1] & 0x1F, 1, "Main profile");
    println!("H.264 and HEVC ({hevc_b_frames} B-frames) encoded through canary-guarded structures");
}
