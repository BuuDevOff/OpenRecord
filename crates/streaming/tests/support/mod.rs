//! Shared helpers of the streaming integration tests.

#![allow(dead_code)]

// `aac.rs`, `ffmpeg.rs` and `h264.rs` in this directory are not declared
// here: only `receiver_e2e.rs` uses them, through `#[path]`, so their unit
// tests run once instead of once per test binary.
pub mod certs;
pub mod fake_rtmp;

use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::streaming::{
    AudioTrackInfo, NalFraming, StreamLayout, StreamPacket, VideoTrackInfo,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, Timestamp};
use openrecord_streaming::{RtmpConfig, TlsTrust};
use socket2::{Domain, Socket, Type};

/// The stream key of every test; it must never appear in logs, errors or
/// `Debug` output.
pub const KEY: &str = "sk_TEST_SECRET_123";

/// An `avcC` with one SPS and one PPS and 4-byte lengths.
pub const AVCC: &[u8] = &[
    0x01, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0x00, 0x04, 0x67, 0x42, 0xC0, 0x1E, 0x01, 0x00, 0x02, 0x68,
    0xCE,
];

/// The same `avcC` declaring 2-byte lengths, as an Annex B encoder
/// might report it.
pub const AVCC_TWO_BYTE_LENGTHS: &[u8] = &[
    0x01, 0x42, 0xC0, 0x1E, 0xFD, 0xE1, 0x00, 0x04, 0x67, 0x42, 0xC0, 0x1E, 0x01, 0x00, 0x02, 0x68,
    0xCE,
];

/// AAC-LC, 48 kHz, stereo.
pub const AUDIO_SPECIFIC_CONFIG: &[u8] = &[0x11, 0x90];

/// A loopback port that refuses connections while the returned socket
/// lives. On Linux and Windows the socket stays bound without listening,
/// so no other socket can be given the port. macOS does not refuse a
/// connection to a bound socket that does not listen: the attempt times
/// out. There the port is released and the returned socket is unbound,
/// so another server of the same test binary could in principle be given
/// the port.
pub fn closed_port() -> (Socket, u16) {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    socket
        .bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
        .unwrap();
    let port = socket.local_addr().unwrap().as_socket().unwrap().port();
    if cfg!(target_os = "macos") {
        drop(socket);
        return (Socket::new(Domain::IPV4, Type::STREAM, None).unwrap(), port);
    }
    (socket, port)
}

pub fn target(protocol: Protocol, url: &str, key: Option<&str>) -> PublishTarget {
    PublishTarget {
        destination: DestinationId::from_raw(7),
        platform: PlatformId::custom(),
        protocol,
        server_url: url.to_owned(),
        stream_key: key.map(Secret::new),
        srt_passphrase: None,
    }
}

/// 1280x720 at 30 fps, H.264 in Annex B, with one AAC track or none.
pub fn h264_layout(audio: bool) -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: 1280,
            height: 720,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: Some(4500),
            decoder_config: Bytes::from_static(AVCC_TWO_BYTE_LENGTHS),
            nal_framing: NalFraming::AnnexB,
        },
        audio: if audio {
            vec![AudioTrackInfo {
                codec: AudioCodec::Aac,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 160,
                decoder_config: Bytes::from_static(AUDIO_SPECIFIC_CONFIG),
            }]
        } else {
            Vec::new()
        },
    }
}

/// An HEVC layout with a minimal 23-byte `hvcC` (no arrays).
pub fn hevc_layout() -> StreamLayout {
    let mut hvcc = vec![0_u8; 23];
    hvcc[0] = 1;
    hvcc[21] = 0x0F; // lengthSizeMinusOne = 3
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::Hevc,
            width: 1920,
            height: 1080,
            frame_rate: FrameRate::FPS_60,
            bitrate_kbps: None,
            decoder_config: Bytes::from(hvcc),
            nal_framing: NalFraming::AnnexB,
        },
        audio: Vec::new(),
    }
}

/// An AV1 layout whose `av1C` has no `configOBUs`, as rav1e reports it.
pub fn av1_layout() -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::Av1,
            width: 160,
            height: 90,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: Some(500),
            decoder_config: Bytes::from_static(AV1C),
            nal_framing: NalFraming::LengthPrefixed,
        },
        audio: Vec::new(),
    }
}

/// A 4-byte `av1C`: marker and version, profile and level, flags.
pub const AV1C: &[u8] = &[0x81, 0x00, 0x0C, 0x00];

/// An AV1 OBU with a size field.
pub fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
    out.extend_from_slice(payload);
    out
}

pub fn av1(dts_ms: i64, keyframe: bool, data: Vec<u8>) -> StreamPacket {
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: millis(dts_ms),
        dts: millis(dts_ms),
        is_keyframe: keyframe,
    })
}

fn millis(ms: i64) -> Timestamp {
    Timestamp::new(ms, 1_000)
}

/// One Annex B access unit: an access unit delimiter, then one slice NAL
/// unit of `size` bytes (type 5 for keyframes, 1 otherwise).
pub fn annex_b_frame(keyframe: bool, size: usize, fill: u8) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 1, 0x09, 0xF0];
    data.extend_from_slice(&[0, 0, 0, 1, if keyframe { 0x65 } else { 0x41 }]);
    data.extend(std::iter::repeat_n(fill, size.saturating_sub(1)));
    data
}

/// [`annex_b_frame`] as an encoder that writes 4-byte lengths hands it
/// out: the delimiter, then the slice, each behind its length.
pub fn length_prefixed_frame(keyframe: bool, size: usize, fill: u8) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 2, 0x09, 0xF0];
    data.extend_from_slice(&u32::try_from(size).unwrap().to_be_bytes());
    data.push(if keyframe { 0x65 } else { 0x41 });
    data.extend(std::iter::repeat_n(fill, size.saturating_sub(1)));
    data
}

/// The FLV body the client must send for [`annex_b_frame`]: the AUD is
/// dropped and the slice gets a 4-byte length.
pub fn expected_avc_body(keyframe: bool, composition_ms: i32, size: usize, fill: u8) -> Vec<u8> {
    let mut body = vec![if keyframe { 0x17 } else { 0x27 }, 1];
    body.extend_from_slice(&composition_ms.to_be_bytes()[1..]);
    body.extend_from_slice(&u32::try_from(size).unwrap().to_be_bytes());
    body.push(if keyframe { 0x65 } else { 0x41 });
    body.extend(std::iter::repeat_n(fill, size.saturating_sub(1)));
    body
}

pub fn video(dts_ms: i64, pts_ms: i64, keyframe: bool, data: Vec<u8>) -> StreamPacket {
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(data),
        pts: millis(pts_ms),
        dts: millis(dts_ms),
        is_keyframe: keyframe,
    })
}

/// [`video`] for data from [`length_prefixed_frame`].
pub fn length_prefixed_video(
    dts_ms: i64,
    pts_ms: i64,
    keyframe: bool,
    data: Vec<u8>,
) -> StreamPacket {
    let mut packet = video(dts_ms, pts_ms, keyframe, data);
    packet.packet.framing = PacketFraming::LengthPrefixed4;
    packet
}

pub fn hevc(dts_ms: i64, keyframe: bool, data: Vec<u8>) -> StreamPacket {
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::Hevc),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(data),
        pts: millis(dts_ms),
        dts: millis(dts_ms),
        is_keyframe: keyframe,
    })
}

pub fn audio(track: u8, ms: i64, data: Vec<u8>) -> StreamPacket {
    StreamPacket::audio(
        track,
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(data),
            pts: millis(ms),
            dts: millis(ms),
            is_keyframe: true,
        },
    )
}

/// Short timeouts, so failing tests fail fast.
pub fn config(trust: TlsTrust) -> RtmpConfig {
    RtmpConfig {
        connect_timeout: Duration::from_secs(3),
        setup_timeout: Duration::from_secs(5),
        stall_timeout: Duration::from_secs(5),
        close_timeout: Duration::from_secs(2),
        trust,
        ..RtmpConfig::default()
    }
}
