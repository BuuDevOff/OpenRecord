//! NVENC on this machine's GPU (ADR-0018), the same tests on Windows and
//! Linux (ADR-0401).
//!
//! `smoke` is the gate for the hand-written FFI: every structure handed to
//! the driver is followed by 256 bytes of `0xA5`, and any call that changes
//! them fails. It also checks values the declared layout must read back
//! sensibly: codec, profile and preset GUIDs, NV12 input, size limits,
//! the preset's GOP and rate control, and the bitstream of a few encoded
//! pictures. Machines without an NVIDIA GPU or driver skip it.

#![cfg(any(windows, target_os = "linux"))]

use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    BackendId, EncodedPacket, EncodingPort, GopConfig, LatencyMode, PacketFraming, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};
use openrecord_nvenc::bitstream::{self, h264_nal, hevc_nal};
use openrecord_nvenc::config::Codec;
use openrecord_nvenc::{NvencBackend, Probe, BUFFER_FORMAT_NV12, NVENC_BACKEND_ID};

/// The canary pattern written after each structure.
const CANARY: u8 = 0xA5;

#[cfg(target_os = "linux")]
mod system {
    //! Frames in CPU memory, on the first card CUDA lists.

    use super::{Arc, ColorSpace, FrameRate, PixelFormat, VideoFrame};

    pub use openrecord_nvenc::cuda::CudaDevice as Device;

    pub fn device() -> Result<Arc<Device>, String> {
        Device::create(None).map_err(|error| error.to_string())
    }

    /// Two blank pictures.
    pub struct Pictures {
        data: [Arc<[u8]>; 2],
        size: (u32, u32),
    }

    impl Pictures {
        pub fn new(_device: &Arc<Device>, width: u32, height: u32) -> Self {
            let blank: Arc<[u8]> = vec![0; (width * height * 3 / 2) as usize].into();
            Self {
                data: [Arc::clone(&blank), blank],
                size: (width, height),
            }
        }

        /// Picture `which` as frame `index`.
        pub fn frame(&self, which: i64, index: i64) -> VideoFrame {
            VideoFrame::Cpu {
                format: PixelFormat::Nv12,
                width: self.size.0,
                height: self.size.1,
                stride: self.size.0,
                data: Arc::clone(&self.data[usize::try_from(which % 2).unwrap()]),
                color_space: ColorSpace::BT709_SDR,
                pts: FrameRate::FPS_30.pts(index),
            }
        }
    }
}

#[cfg(windows)]
mod system {
    //! Direct3D 11 textures, on the first NVIDIA adapter.

    use openrecord_gpu::d3d11::{
        AdapterPreference, TexturePool, TexturePoolConfig, NVIDIA_VENDOR_ID,
    };
    use openrecord_media_core::GpuTextureHandle;

    use super::{Arc, ColorSpace, FrameRate, PixelFormat, VideoFrame};

    pub use openrecord_gpu::d3d11::D3d11Device as Device;

    pub fn device() -> Result<Arc<Device>, String> {
        Device::create(AdapterPreference::Vendor(NVIDIA_VENDOR_ID))
            .map_err(|error| error.to_string())
    }

    /// Two blank pictures.
    pub struct Pictures {
        textures: [GpuTextureHandle; 2],
        size: (u32, u32),
    }

    impl Pictures {
        pub fn new(device: &Arc<Device>, width: u32, height: u32) -> Self {
            let pool = TexturePool::new(
                Arc::clone(device),
                TexturePoolConfig::nv12_render_target(2, 2),
            )
            .unwrap();
            let texture = || pool.acquire(width, height).unwrap().into_handle();
            Self {
                textures: [texture(), texture()],
                size: (width, height),
            }
        }

        /// Picture `which` as frame `index`.
        pub fn frame(&self, which: i64, index: i64) -> VideoFrame {
            VideoFrame::Gpu {
                format: PixelFormat::Nv12,
                width: self.size.0,
                height: self.size.1,
                handle: self.textures[usize::try_from(which % 2).unwrap()].clone(),
                color_space: ColorSpace::BT709_SDR,
                pts: FrameRate::FPS_30.pts(index),
            }
        }
    }
}

use system::{Device, Pictures};

/// The NVIDIA device and a backend with canaries, or `None` (and a
/// SKIPPED line) when this machine has no NVENC.
fn backend() -> Option<(Arc<Device>, NvencBackend, Probe)> {
    let device = match system::device() {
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

fn nal_types(codec: VideoCodec, packet: &EncodedPacket) -> Vec<u8> {
    assert_eq!(packet.framing, PacketFraming::LengthPrefixed4);
    bitstream::split_length_prefixed(&packet.data)
        .expect("length-prefixed packet")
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
    device: &Arc<Device>,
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
    let pictures = Pictures::new(device, width, height);
    let mut packets = Vec::new();
    let mut index = 0;
    while index < count {
        let which = index;
        encoder.feed(&pictures.frame(which, index)).unwrap();
        if index == 3 {
            // Same texture again, before draining.
            index += 1;
            encoder.feed(&pictures.frame(which, index)).unwrap();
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
    } else {
        assert!(
            !in_order,
            "with {b_frames} B-frames some packets come out of display order: {presented:?}"
        );
    }
    let sps_type = match codec {
        VideoCodec::Hevc => hevc_nal::SPS,
        _ => h264_nal::SPS,
    };
    let sps = bitstream::split_length_prefixed(&packets[0].data)
        .unwrap()
        .into_iter()
        .find(|unit| match codec {
            VideoCodec::Hevc => bitstream::hevc_nal_type(unit) == sps_type,
            _ => bitstream::h264_nal_type(unit) == sps_type,
        })
        .expect("an SPS in the first packet");
    let colour = match codec {
        VideoCodec::Hevc => vui::hevc_colour(sps),
        _ => vui::h264_colour(sps),
    }
    .unwrap_or_else(|error| panic!("{codec:?} SPS: {error}"));
    println!("{codec:?} SPS colour signalling: {colour:?}");
    assert_eq!(
        colour,
        vui::Colour {
            full_range: false,
            primaries: 1,
            transfer: 1,
            matrix: 1,
        },
        "BT.709 limited range, as apply_vui writes it"
    );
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
        println!("{codec:?} caps {caps:?}; preset P4 low latency {preset:?}");
        assert!(preset.gop_length > 0, "{preset:?}");
        assert!((1..=8).contains(&preset.frame_interval_p), "{preset:?}");
        assert!(preset.rate_control_mode <= 2, "{preset:?}");
        assert!(preset.idr_period > 0, "{preset:?}");
        assert!(preset.vui_video_format <= 5, "{preset:?}");
        // Left unsaid by the drivers seen; 8 is what this backend encodes.
        assert!(
            preset.bit_depths == [0, 0] || preset.bit_depths == [8, 8],
            "{preset:?}"
        );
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

/// The OBU types of a packet in the low-overhead format, each OBU with its
/// size.
fn obu_types(data: &[u8]) -> Vec<u8> {
    let (mut at, mut types) = (0, Vec::new());
    while at < data.len() {
        let header = data[at];
        assert_eq!(header & 0x82, 0x02, "an OBU with its size at {at}");
        types.push((header >> 3) & 0x0F);
        at += 1 + usize::from(header & 0x04 != 0);
        let (mut size, mut shift) = (0, 0);
        loop {
            let byte = data[at];
            at += 1;
            size |= usize::from(byte & 0x7F) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        at += size;
    }
    assert_eq!(at, data.len(), "the OBUs fill the packet");
    types
}

/// AV1 (ADR-0360) on a GPU that encodes it, GeForce RTX 40 and later:
/// OBUs with their sizes, a sequence header with each key frame, one
/// packet for each picture in display order, the rate switched while it
/// runs. Everywhere else it says that it checked nothing.
#[test]
fn av1() {
    let Some((device, backend, probe)) = backend() else {
        return;
    };
    let found = probe.codecs.iter().find(|found| found.codec == Codec::Av1);
    let Some(found) = found else {
        assert!(!probe.av1_listed, "listed and not read: {probe:?}");
        println!("SKIPPED: {} does not encode AV1", probe.adapter);
        return;
    };
    println!("driver API {:?}, {}", probe.max_api_version, probe.adapter);
    println!("{found:#?}");
    assert!(found.usable(), "{found:?}");
    let (width, height) = (640, 360);
    let wanted = VideoEncoderConfig {
        rate_control: RateControlMode::ConstantQuality { quality: 23 },
        ..config(VideoCodec::Av1, width, height, 0)
    };
    let mut encoder =
        block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), wanted))
            .unwrap_or_else(|error| panic!("opening AV1: {error}"));
    let record = encoder.codec_config().expect("av1C");
    println!("av1C {record:02x?}");
    assert_eq!((record.len(), record[0]), (4, 0x81));
    let pictures = Pictures::new(&device, width, height);
    let mut packets = Vec::new();
    for index in 0..20 {
        if index == 10 {
            let bitrate = RateControlMode::ConstantBitrate {
                bitrate_kbps: 2_000,
                buffer_ms: 1_000,
            };
            encoder.switch_rate(bitrate, true).unwrap();
        }
        encoder.feed(&pictures.frame(0, index)).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    // The stream as NVENC made it, to read elsewhere, whatever is wrong
    // with it below.
    if let Some(path) = std::env::var_os("OPENRECORD_AV1_OUT") {
        let stream: Vec<u8> = packets.iter().flat_map(|p| p.data.to_vec()).collect();
        std::fs::write(path, stream).unwrap();
    }
    assert_eq!(packets.len(), 20, "one packet per picture");
    for (index, packet) in (0..).zip(&packets) {
        assert_eq!(packet.video_codec, Some(VideoCodec::Av1));
        assert_eq!(packet.framing, PacketFraming::Obu);
        assert_eq!(packet.pts.ticks, FrameRate::FPS_30.pts(index).ticks);
        assert_eq!(packet.dts, packet.pts);
        let types = obu_types(&packet.data);
        println!(
            "picture {index}: key {}, {} bytes, OBUs {types:?}",
            packet.is_keyframe,
            packet.data.len()
        );
        assert_eq!(packet.is_keyframe, index == 0 || index == 10, "{index}");
        // 1: sequence header; 6: frame; 3: frame header.
        assert_eq!(types.contains(&1), packet.is_keyframe, "{index}");
        assert!(types.contains(&6) || types.contains(&3), "{index}");
    }
    assert_eq!(
        bitstream::av1_decoder_configuration(&packets[0].data).unwrap()[..],
        record[..],
        "the record says what the stream says"
    );
    println!(
        "AV1 encoded by {} through canary-guarded structures",
        probe.adapter
    );
}

/// The colour fields of the VUI of an SPS (H.264 7.3.2.1.1 and E.1.1,
/// H.265 7.3.2.2 and E.2.1), read to check what the encoder signals. Only
/// the syntax up to `matrix_coefficients` is parsed.
mod vui {
    use openrecord_nvenc::bitstream::remove_emulation_prevention;

    /// `video_full_range_flag`, `colour_primaries`,
    /// `transfer_characteristics` and `matrix_coefficients`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Colour {
        pub full_range: bool,
        pub primaries: u32,
        pub transfer: u32,
        pub matrix: u32,
    }

    struct Bits {
        data: Vec<u8>,
        at: usize,
    }

    impl Bits {
        fn bit(&mut self) -> Result<u32, String> {
            let byte = self.data.get(self.at / 8).ok_or("SPS ends early")?;
            let bit = (byte >> (7 - self.at % 8)) & 1;
            self.at += 1;
            Ok(u32::from(bit))
        }

        fn bits(&mut self, count: u32) -> Result<u32, String> {
            (0..count).try_fold(0, |value, _| Ok((value << 1) | self.bit()?))
        }

        fn flag(&mut self) -> Result<bool, String> {
            Ok(self.bit()? == 1)
        }

        fn skip(&mut self, count: usize) {
            self.at += count;
        }

        fn ue(&mut self) -> Result<u32, String> {
            let mut zeros = 0;
            while self.bit()? == 0 {
                zeros += 1;
                if zeros > 31 {
                    return Err("Exp-Golomb code too long".into());
                }
            }
            Ok((1_u32 << zeros) - 1 + self.bits(zeros)?)
        }

        fn se(&mut self) -> Result<i64, String> {
            let code = i64::from(self.ue()?);
            Ok(if code % 2 == 1 {
                (code + 1) / 2
            } else {
                -(code / 2)
            })
        }
    }

    /// The VUI colour fields, from `vui_parameters_present_flag` on (the
    /// start is the same in both codecs).
    fn colour(bits: &mut Bits) -> Result<Colour, String> {
        if !bits.flag()? {
            return Err("no VUI".into());
        }
        if bits.flag()? {
            // aspect_ratio_idc, and the SAR when it is Extended_SAR.
            if bits.bits(8)? == 255 {
                bits.skip(32);
            }
        }
        if bits.flag()? {
            bits.skip(1); // overscan_appropriate_flag
        }
        if !bits.flag()? {
            return Err("no video_signal_type".into());
        }
        bits.skip(3); // video_format
        let full_range = bits.flag()?;
        if !bits.flag()? {
            return Err("no colour_description".into());
        }
        Ok(Colour {
            full_range,
            primaries: bits.bits(8)?,
            transfer: bits.bits(8)?,
            matrix: bits.bits(8)?,
        })
    }

    fn skip_scaling_list(bits: &mut Bits, size: usize) -> Result<(), String> {
        let (mut last, mut next) = (8_i64, 8_i64);
        for _ in 0..size {
            if next != 0 {
                next = (last + bits.se()? + 256) % 256;
            }
            if next != 0 {
                last = next;
            }
        }
        Ok(())
    }

    /// Colour fields of an H.264 SPS NAL unit (header included).
    pub fn h264_colour(unit: &[u8]) -> Result<Colour, String> {
        let mut bits = Bits {
            data: remove_emulation_prevention(&unit[1..]),
            at: 0,
        };
        let profile = bits.bits(8)?;
        bits.skip(16); // constraint flags, level_idc
        bits.ue()?; // seq_parameter_set_id
        if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
            let chroma_format = bits.ue()?;
            if chroma_format == 3 {
                bits.skip(1);
            }
            bits.ue()?;
            bits.ue()?;
            bits.skip(1); // qpprime_y_zero_transform_bypass_flag
            if bits.flag()? {
                for list in 0..if chroma_format == 3 { 12 } else { 8 } {
                    if bits.flag()? {
                        skip_scaling_list(&mut bits, if list < 6 { 16 } else { 64 })?;
                    }
                }
            }
        }
        bits.ue()?; // log2_max_frame_num_minus4
        match bits.ue()? {
            0 => {
                bits.ue()?;
            }
            1 => {
                bits.skip(1);
                bits.se()?;
                bits.se()?;
                for _ in 0..bits.ue()? {
                    bits.se()?;
                }
            }
            _ => {}
        }
        bits.ue()?; // max_num_ref_frames
        bits.skip(1); // gaps_in_frame_num_value_allowed_flag
        bits.ue()?;
        bits.ue()?;
        if !bits.flag()? {
            bits.skip(1); // mb_adaptive_frame_field_flag
        }
        bits.skip(1); // direct_8x8_inference_flag
        if bits.flag()? {
            for _ in 0..4 {
                bits.ue()?;
            }
        }
        colour(&mut bits)
    }

    /// Colour fields of an HEVC SPS NAL unit (header included).
    pub fn hevc_colour(unit: &[u8]) -> Result<Colour, String> {
        let mut bits = Bits {
            data: remove_emulation_prevention(&unit[2..]),
            at: 0,
        };
        bits.skip(4); // sps_video_parameter_set_id
        let sub_layers = bits.bits(3)?;
        bits.skip(1); // sps_temporal_id_nesting_flag
                      // profile_tier_level: 88 bits of general profile, the level, then
                      // the sub-layer flags and their profiles and levels.
        bits.skip(88 + 8);
        let mut present = Vec::new();
        for _ in 0..sub_layers {
            present.push((bits.flag()?, bits.flag()?));
        }
        if sub_layers > 0 {
            bits.skip(2 * (8 - sub_layers as usize));
        }
        for (profile, level) in present {
            if profile {
                bits.skip(88);
            }
            if level {
                bits.skip(8);
            }
        }
        bits.ue()?; // sps_seq_parameter_set_id
        if bits.ue()? == 3 {
            bits.skip(1);
        }
        bits.ue()?;
        bits.ue()?;
        if bits.flag()? {
            for _ in 0..4 {
                bits.ue()?;
            }
        }
        bits.ue()?;
        bits.ue()?;
        let log2_max_poc_lsb = bits.ue()? + 4;
        let all_sub_layers = bits.flag()?;
        for _ in if all_sub_layers { 0 } else { sub_layers }..=sub_layers {
            for _ in 0..3 {
                bits.ue()?;
            }
        }
        for _ in 0..6 {
            bits.ue()?; // coding and transform block sizes and depths
        }
        if bits.flag()? && bits.flag()? {
            return Err("sps_scaling_list_data is not parsed here".into());
        }
        bits.skip(2); // amp_enabled_flag, sample_adaptive_offset_enabled_flag
        if bits.flag()? {
            bits.skip(8);
            bits.ue()?;
            bits.ue()?;
            bits.skip(1);
        }
        // st_ref_pic_set(i) for every set, tracking NumDeltaPocs.
        let sets = bits.ue()?;
        let mut delta_pocs: Vec<u32> = Vec::new();
        for index in 0..sets {
            let predicted = index > 0 && bits.flag()?;
            if predicted {
                bits.skip(1); // delta_rps_sign
                bits.ue()?; // abs_delta_rps_minus1
                let reference = delta_pocs[index as usize - 1];
                let mut count = 0;
                for _ in 0..=reference {
                    let used = bits.flag()?;
                    let use_delta = used || bits.flag()?;
                    count += u32::from(use_delta);
                }
                delta_pocs.push(count);
            } else {
                let negative = bits.ue()?;
                let positive = bits.ue()?;
                for _ in 0..negative + positive {
                    bits.ue()?;
                    bits.skip(1);
                }
                delta_pocs.push(negative + positive);
            }
        }
        if bits.flag()? {
            for _ in 0..bits.ue()? {
                bits.skip(log2_max_poc_lsb as usize + 1);
            }
        }
        bits.skip(2); // sps_temporal_mvp_enabled_flag, strong_intra_smoothing
        colour(&mut bits)
    }
}

/// The packet presenting picture `index`.
fn packet_of(packets: &[EncodedPacket], index: i64) -> &EncodedPacket {
    let pts = FrameRate::FPS_30.pts(index);
    packets
        .iter()
        .find(|packet| packet.pts == pts)
        .unwrap_or_else(|| panic!("no packet for picture {index}"))
}

/// A session at constant quality switches to constant bitrate on the fly,
/// then back (ADR-0090), each switch starting an IDR, with the same codec
/// configuration record, the driver writing nothing past either
/// structure. The pictures are blank, so the bitrates are measured in
/// `tests/tests/nvenc_clips_live.rs` instead.
#[test]
fn the_rate_switches_while_the_session_runs() {
    let Some((device, backend, _probe)) = backend() else {
        return;
    };
    let (width, height) = (256, 144);
    let pictures = Pictures::new(&device, width, height);
    let quality = RateControlMode::ConstantQuality { quality: 23 };
    let bitrate = RateControlMode::ConstantBitrate {
        bitrate_kbps: 1_000,
        buffer_ms: 1_000,
    };
    for codec in [VideoCodec::H264, VideoCodec::Hevc] {
        let wanted = VideoEncoderConfig {
            rate_control: quality,
            ..config(codec, width, height, 0)
        };
        let mut encoder =
            match block_on(backend.open_video_encoder(&BackendId::new(NVENC_BACKEND_ID), wanted)) {
                Ok(encoder) => encoder,
                Err(error) if codec == VideoCodec::Hevc => {
                    println!("SKIPPED HEVC: {error}");
                    continue;
                }
                Err(error) => panic!("opening {codec:?} at constant quality: {error}"),
            };
        let config_record = encoder.codec_config();
        let mut packets = Vec::new();
        let mut feed = |encoder: &mut Box<dyn VideoEncoder + Send>, from: i64, to: i64| {
            for index in from..to {
                encoder.feed(&pictures.frame(index, index)).unwrap();
                encoder.drain(&mut packets).unwrap();
            }
        };
        feed(&mut encoder, 0, 10);
        encoder
            .switch_rate(bitrate, true)
            .unwrap_or_else(|error| panic!("{codec:?} to constant bitrate: {error}"));
        assert_eq!(encoder.config().rate_control, bitrate);
        feed(&mut encoder, 10, 20);
        encoder
            .switch_rate(quality, false)
            .unwrap_or_else(|error| panic!("{codec:?} back to constant quality: {error}"));
        assert_eq!(encoder.config().rate_control, quality);
        feed(&mut encoder, 20, 30);
        encoder.flush(&mut packets).unwrap();

        assert_eq!(packets.len(), 30, "{codec:?}: one packet per picture");
        assert!(packet_of(&packets, 0).is_keyframe);
        let switched = packet_of(&packets, 10);
        assert!(
            switched.is_keyframe,
            "{codec:?}: the switch asked for an IDR"
        );
        let idr = |nal: &u8| match codec {
            VideoCodec::Hevc => (16..=21).contains(nal),
            _ => *nal == h264_nal::IDR,
        };
        assert!(
            nal_types(codec, switched).iter().any(idr),
            "{codec:?}: IDR slice at the switch: {:?}",
            nal_types(codec, switched)
        );
        // The rate control's reset starts the next picture as an IDR too,
        // whether one was asked for or not (measured).
        let back = packet_of(&packets, 20);
        assert!(back.is_keyframe, "{codec:?}: the reset makes an IDR");
        assert!(
            !packet_of(&packets, 21).is_keyframe,
            "{codec:?}: and the GOP goes on from there"
        );
        // Only the rate changed: the record a container stores stays valid.
        assert_eq!(encoder.codec_config(), config_record);
        let keyframes: Vec<i64> = packets
            .iter()
            .filter(|packet| packet.is_keyframe)
            .map(|packet| packet.pts.ticks)
            .collect();
        println!(
            "{codec:?}: switched to {bitrate:?} and back; keyframes at {keyframes:?}; {} bytes in all",
            packets.iter().map(|packet| packet.data.len()).sum::<usize>()
        );
    }
}

/// An H.264 encoder of 1920×1080 held open after a few pictures, so that
/// the memory of the process can be read from outside
/// (`tools/memory/regions.py PID`): the driver commits each output buffer
/// whole, and the count of those regions is the count of buffers the
/// encoder asked for.
///
/// ```text
/// OPENRECORD_HOLD_SECONDS=30 cargo test -p openrecord-nvenc --test nvenc_live -- --ignored --nocapture an_open_encoder_is_held
/// ```
#[test]
#[ignore = "holds an NVENC encoder open for a reading from outside; run by hand"]
fn an_open_encoder_is_held_for_its_memory_to_be_read() {
    let Some((device, backend, _probe)) = backend() else {
        return;
    };
    let (width, height) = (1920, 1080);
    let mut encoder = block_on(backend.open_video_encoder(
        &BackendId::new(NVENC_BACKEND_ID),
        config(VideoCodec::H264, width, height, 0),
    ))
    .expect("an H.264 encoder");
    let pictures = Pictures::new(&device, width, height);
    let mut packets = Vec::new();
    for index in 0..30 {
        encoder.feed(&pictures.frame(index, index)).unwrap();
        encoder.drain(&mut packets).unwrap();
    }
    assert_eq!(packets.len(), 30, "a packet a picture, none held back");
    let seconds = std::env::var("OPENRECORD_HOLD_SECONDS")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .unwrap_or(0);
    println!(
        "process {} holds the encoder for {seconds} s",
        std::process::id()
    );
    std::thread::sleep(std::time::Duration::from_secs(seconds));
    encoder.flush(&mut packets).unwrap();
}

/// With B-frames the encoder holds pictures back, and each one held keeps
/// an output buffer: three hundred pictures with two B-frames, one of them
/// fed twice before a read, never find the encoder without a buffer, and
/// every one comes out.
#[test]
fn b_frames_never_run_out_of_output_buffers() {
    let Some((device, backend, _probe)) = backend() else {
        return;
    };
    let (_encoder, packets) = encode(&device, &backend, VideoCodec::H264, 2, 300);
    check_stream(VideoCodec::H264, 2, 300, &packets);
}
