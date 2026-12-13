//! The `avcC` and `hvcC` records the NVENC backend builds from parameter
//! sets (`openrecord_nvenc::bitstream`) are the records the fragmented MP4
//! muxer accepts, and packets carrying the same parameter sets in band are
//! stored (ADR-0018). Packets converted to 4-byte NAL unit lengths by the
//! NVENC readout give the same file as their Annex B form (ADR-0051).
//!
//! The parameter sets are written here bit by bit, with emulation
//! prevention, so the two crates are checked against each other rather
//! than against bytes typed twice. No encoder and no GPU are involved:
//! this runs on every platform. Real encoder output is decoded by
//! `nvenc_clips_live` (Media Foundation, on an NVIDIA machine) and by
//! `hw_codec_fixtures` (ffprobe, on the committed clips).

use std::time::Duration;

use bytes::{Bytes, BytesMut};
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{ContainerWriter, VideoTrackConfig};
use openrecord_media_core::{ColorSpace, FrameRate};
use openrecord_muxing::{scan_fragmented_mp4, Fmp4Writer};
use openrecord_nvenc::bitstream::{
    annex_b_to_length_prefixed, avc_decoder_configuration, hevc_decoder_configuration,
    length_prefixed_bound, parse_avc_sps, parse_hevc_sps,
};

/// Writes bits most significant first, with Exp-Golomb codes.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    len: usize,
}

impl Bits {
    fn put(&mut self, count: u32, value: u32) -> &mut Self {
        for shift in (0..count).rev() {
            if self.len.is_multiple_of(8) {
                self.bytes.push(0);
            }
            let bit = u8::try_from((value >> shift) & 1).unwrap();
            *self.bytes.last_mut().unwrap() |= bit << (7 - self.len % 8);
            self.len += 1;
        }
        self
    }

    fn ue(&mut self, value: u32) -> &mut Self {
        let coded = u64::from(value) + 1;
        let length = 64 - coded.leading_zeros();
        self.put(length - 1, 0);
        self.put(length, u32::try_from(coded).unwrap())
    }

    /// The NAL unit: `header`, then the RBSP with its stop bit and
    /// emulation prevention bytes.
    fn nal(&mut self, header: &[u8]) -> Vec<u8> {
        self.put(1, 1);
        while !self.len.is_multiple_of(8) {
            self.put(1, 0);
        }
        let mut out = header.to_vec();
        let mut zeros = 0;
        for &byte in &self.bytes {
            if zeros >= 2 && byte <= 3 {
                out.push(3);
                zeros = 0;
            }
            out.push(byte);
            zeros = if byte == 0 { zeros + 1 } else { 0 };
        }
        out
    }
}

/// H.264 High profile level 3.1 SPS: 4:2:0, 8-bit (only the fields the
/// record needs, then one more).
fn h264_sps() -> Vec<u8> {
    Bits::default()
        .put(8, 100)
        .put(8, 0)
        .put(8, 31)
        .ue(0)
        .ue(1)
        .ue(0)
        .ue(0)
        .ue(0)
        .nal(&[0x67])
}

/// HEVC Main profile level 3 SPS for 256x144, 4:2:0, 8-bit. Its
/// profile_tier_level holds runs of zero bytes, so the NAL unit carries
/// emulation prevention bytes.
fn hevc_sps() -> Vec<u8> {
    Bits::default()
        .put(4, 0)
        .put(3, 0)
        .put(1, 1)
        .put(8, 0x01)
        .put(32, 0x6000_0000)
        .put(32, 0x9000_0000)
        .put(16, 0)
        .put(8, 90)
        .ue(0)
        .ue(1)
        .ue(256)
        .ue(144)
        .put(1, 0)
        .ue(0)
        .ue(0)
        .nal(&[0x42, 0x01])
}

fn annex_b(units: &[&[u8]]) -> Bytes {
    let mut out = Vec::new();
    for unit in units {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
    Bytes::from(out)
}

/// `units` as the NVENC readout stores them: converted from Annex B to
/// 4-byte lengths.
fn length_prefixed(units: &[&[u8]]) -> Bytes {
    let data = annex_b(units);
    let mut out = BytesMut::with_capacity(length_prefixed_bound(data.len()));
    annex_b_to_length_prefixed(&data, &mut out).unwrap();
    out.freeze()
}

/// Write three access units (a keyframe with in-band parameter sets, then
/// two others), framed both ways, and return the file. Both framings must
/// give the same bytes.
fn mux(codec: VideoCodec, record: &[u8], keyframe: &[&[u8]], other: &[&[u8]]) -> Vec<u8> {
    let annex_b_file = mux_framed(codec, record, keyframe, other, PacketFraming::AnnexB);
    let length_prefixed_file = mux_framed(
        codec,
        record,
        keyframe,
        other,
        PacketFraming::LengthPrefixed4,
    );
    assert_eq!(annex_b_file, length_prefixed_file, "{codec:?}");
    annex_b_file
}

fn mux_framed(
    codec: VideoCodec,
    record: &[u8],
    keyframe: &[&[u8]],
    other: &[&[u8]],
    framing: PacketFraming,
) -> Vec<u8> {
    let track = VideoTrackConfig {
        codec,
        width: 256,
        height: 144,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(Bytes::copy_from_slice(record)),
        color_space: ColorSpace::BT709_SDR,
    };
    let mut out = Vec::new();
    let mut writer = Fmp4Writer::new(&mut out, track, Duration::from_secs(2)).unwrap();
    for index in 0..3 {
        let units = if index == 0 { keyframe } else { other };
        let pts = FrameRate::FPS_30.pts(index);
        writer
            .write_packet(
                0,
                &EncodedPacket {
                    video_codec: Some(codec),
                    framing,
                    data: if framing == PacketFraming::AnnexB {
                        annex_b(units)
                    } else {
                        length_prefixed(units)
                    },
                    pts,
                    dts: pts,
                    is_keyframe: index == 0,
                },
            )
            .unwrap();
    }
    writer.finish().unwrap();
    drop(writer);
    out
}

#[test]
fn h264_records_from_the_encoder_side_are_accepted_by_the_muxer() {
    let sps = h264_sps();
    let pps = [0x68, 0xEE, 0x3C, 0x80];
    let parsed = parse_avc_sps(&sps).unwrap();
    assert_eq!((parsed.profile_idc, parsed.level_idc), (100, 31));

    let record = avc_decoder_configuration(&annex_b(&[&sps, &pps])).unwrap();
    let out = mux(
        VideoCodec::H264,
        &record,
        &[&[0x09, 0x10], &sps, &pps, &[0x65, 0x88, 0x84, 0x21]],
        &[&[0x09, 0x30], &[0x41, 0x9A, 0x02]],
    );
    let scan = scan_fragmented_mp4(&out).unwrap();
    assert_eq!(scan.readable_len, out.len() as u64);
    assert_eq!((scan.fragments, scan.samples), (1, 3));
}

#[test]
fn hevc_records_from_the_encoder_side_are_accepted_by_the_muxer() {
    let vps = [0x40, 0x01, 0x0C, 0x01, 0xFF, 0xFF, 0x01, 0x60];
    let sps = hevc_sps();
    let pps = [0x44, 0x01, 0xC1, 0x72, 0xB4, 0x62, 0x40];
    assert!(
        sps.windows(3).any(|window| window == [0, 0, 3]),
        "the SPS exercises emulation prevention"
    );
    let parsed = parse_hevc_sps(&sps).unwrap();
    assert_eq!((parsed.width, parsed.height), (256, 144));
    assert_eq!((parsed.profile_idc(), parsed.level_idc()), (1, 90));

    let record = hevc_decoder_configuration(&annex_b(&[&vps, &sps, &pps])).unwrap();
    assert_eq!(
        &record[1..13],
        &[0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 90],
        "the record holds the profile_tier_level without emulation prevention"
    );
    let out = mux(
        VideoCodec::Hevc,
        &record,
        &[
            &[0x46, 0x01, 0x10],
            &vps,
            &sps,
            &pps,
            &[0x26, 0x01, 0xAF, 0x09],
        ],
        &[&[0x46, 0x01, 0x30], &[0x02, 0x01, 0xD0, 0x05]],
    );
    let scan = scan_fragmented_mp4(&out).unwrap();
    assert_eq!(scan.readable_len, out.len() as u64);
    assert_eq!((scan.fragments, scan.samples), (1, 3));
}
