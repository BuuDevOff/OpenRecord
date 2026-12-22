//! The transport stream, read back packet by packet.

use bytes::Bytes;
use openrecord_application::ports::encoding::{AudioCodec, PacketFraming};
use openrecord_application::ports::streaming::{AudioTrackInfo, NalFraming, VideoTrackInfo};
use openrecord_media_core::FrameRate;

use super::*;

const AVCC: [u8; 17] = [
    1, 0x42, 0xC0, 0x1E, 0xFF, 0xE1, 0, 4, 0x67, 0x42, 0xC0, 0x1E, 1, 0, 2, 0x68, 0xCE,
];

fn layout(codec: VideoCodec, audio: usize) -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec,
            width: 64,
            height: 64,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: None,
            decoder_config: Bytes::from_static(&AVCC),
            nal_framing: NalFraming::LengthPrefixed,
        },
        audio: vec![
            AudioTrackInfo {
                codec: AudioCodec::Aac,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 160,
                decoder_config: Bytes::from_static(&[0x11, 0x90]),
            };
            audio
        ],
    }
}

fn video(dts_ms: i64, pts_ms: i64, keyframe: bool, size: usize) -> StreamPacket {
    let mut data = u32::try_from(size).unwrap().to_be_bytes().to_vec();
    data.push(if keyframe { 0x65 } else { 0x41 });
    data.resize(4 + size, 0xAB);
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: data.into(),
        pts: Timestamp::new(pts_ms, 1_000),
        dts: Timestamp::new(dts_ms, 1_000),
        is_keyframe: keyframe,
    })
}

fn audio(track: u8, ms: i64, size: usize) -> StreamPacket {
    StreamPacket::audio(
        track,
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: vec![0x21; size].into(),
            pts: Timestamp::new(ms, 1_000),
            dts: Timestamp::new(ms, 1_000),
            is_keyframe: true,
        },
    )
}

/// A transport packet taken apart.
struct Parsed {
    pid: u16,
    start: bool,
    continuity: u8,
    random_access: bool,
    clock: Option<u64>,
    payload: Vec<u8>,
}

fn parse(stream: &[u8]) -> Vec<Parsed> {
    assert_eq!(stream.len() % TS_PACKET, 0);
    stream
        .chunks(TS_PACKET)
        .map(|packet| {
            assert_eq!(packet[0], 0x47);
            let mut at = 4;
            let (mut random_access, mut clock) = (false, None);
            if packet[3] & 0x20 != 0 {
                let len = usize::from(packet[4]);
                let field = &packet[5..5 + len];
                if let Some(flags) = field.first() {
                    random_access = flags & 0x40 != 0;
                    if flags & 0x10 != 0 {
                        let mut value = [0; 8];
                        value[2..].copy_from_slice(&field[1..7]);
                        clock = Some(u64::from_be_bytes(value) >> 15);
                    }
                }
                at = 5 + len;
            }
            Parsed {
                pid: u16::from_be_bytes([packet[1] & 0x1F, packet[2]]),
                start: packet[1] & 0x40 != 0,
                continuity: packet[3] & 0x0F,
                random_access,
                clock,
                payload: packet[at..].to_vec(),
            }
        })
        .collect()
}

fn stamp(bytes: &[u8]) -> u64 {
    let part = |at: usize| u64::from(bytes[at]);
    ((part(0) >> 1 & 7) << 30)
        | (part(1) << 22)
        | ((part(2) >> 1) << 15)
        | (part(3) << 7)
        | (part(4) >> 1)
}

#[test]
fn the_crc_is_the_one_of_mpeg_2() {
    // The check value of CRC-32/MPEG-2 in the CRC catalogue.
    assert_eq!(crc32(b"123456789"), 0x0376_E6E7);
}

#[test]
fn nothing_is_written_before_the_first_keyframe() {
    let mut muxer = TsMuxer::new(&layout(VideoCodec::H264, 1), 1).unwrap();
    let mut out = Vec::new();
    muxer.write(&audio(0, 0, 10), &mut out).unwrap();
    muxer.write(&video(0, 0, false, 10), &mut out).unwrap();
    assert_eq!(out, []);
    muxer.write(&video(33, 33, true, 10), &mut out).unwrap();
    let packets = parse(&out);
    let pids: Vec<u16> = packets.iter().map(|packet| packet.pid).collect();
    assert_eq!(pids, [PAT_PID, PMT_PID, VIDEO_PID]);
    // Each section checks out: its CRC over itself is zero.
    for packet in &packets[..2] {
        let payload = &packet.payload;
        let len = usize::from(u16::from_be_bytes([payload[2] & 0x0F, payload[3]]));
        assert_eq!(crc32(&payload[1..4 + len]), 0);
    }
    assert!(packets[2].random_access);
    assert_eq!(packets[2].clock, Some(wrapped(START - PCR_LEAD)));
}

#[test]
fn every_size_of_picture_fills_whole_packets_and_comes_back() {
    // Every length around the size of one and of two packets, where the
    // stuffing takes each of its shapes.
    for size in 1..420 {
        let mut muxer = TsMuxer::new(&layout(VideoCodec::H264, 0), 0).unwrap();
        let mut out = Vec::new();
        muxer.write(&video(0, 0, true, 5), &mut out).unwrap();
        out.clear();
        muxer.write(&video(40, 120, false, size), &mut out).unwrap();
        let mut pes = Vec::new();
        for (index, packet) in parse(&out).iter().enumerate() {
            assert_eq!(packet.pid, VIDEO_PID);
            assert_eq!(packet.start, index == 0);
            assert_eq!(usize::from(packet.continuity), (index + 1) % 16);
            assert!(!packet.random_access);
            pes.extend_from_slice(&packet.payload);
        }
        assert_eq!(pes[..4], [0, 0, 1, STREAM_ID_VIDEO]);
        assert_eq!(stamp(&pes[9..]), wrapped(START + 120 * 90));
        assert_eq!(stamp(&pes[14..]), wrapped(START + 40 * 90));
        // The delimiter, a start code and the unit.
        assert_eq!(pes[19..25], [0, 0, 0, 1, 0x09, 0xF0]);
        assert_eq!(pes.len(), 19 + 6 + 4 + size, "{size} bytes");
        assert_eq!(pes[29], 0x41);
    }
}

#[test]
fn audio_frames_get_an_adts_header() {
    let mut muxer = TsMuxer::new(&layout(VideoCodec::H264, 2), 1).unwrap();
    let mut out = Vec::new();
    muxer.write(&video(0, 0, true, 5), &mut out).unwrap();
    out.clear();
    muxer.write(&audio(0, 21, 100), &mut out).unwrap();
    // The second track is not carried.
    muxer.write(&audio(1, 21, 100), &mut out).unwrap();
    let packets = parse(&out);
    assert_eq!(packets.len(), 1);
    let pes = &packets[0].payload;
    assert_eq!(packets[0].pid, VIDEO_PID + 1);
    assert_eq!(pes[..4], [0, 0, 1, STREAM_ID_AUDIO]);
    assert_eq!(u16::from_be_bytes([pes[4], pes[5]]), 3 + 5 + 7 + 100);
    // AAC-LC, 48 kHz (index 3), stereo, 107 bytes.
    assert_eq!(pes[14..21], [0xFF, 0xF1, 0x4C, 0x80, 0x0D, 0x7F, 0xFC]);
    assert_eq!(pes[21..], [0x21; 100]);
}

#[test]
fn the_tables_come_back_with_keyframes_and_with_time() {
    let mut muxer = TsMuxer::new(&layout(VideoCodec::H264, 0), 0).unwrap();
    let mut tables = Vec::new();
    for frame in 0..40 {
        let mut out = Vec::new();
        let at = frame * 50;
        muxer
            .write(&video(at, at, frame % 25 == 0, 5), &mut out)
            .unwrap();
        if parse(&out)[0].pid == PAT_PID {
            tables.push(frame);
        }
    }
    assert_eq!(tables, [0, 10, 20, 25, 35]);
}

#[test]
fn what_the_stream_cannot_hold_is_refused() {
    for codec in [VideoCodec::Av1, VideoCodec::Vp8, VideoCodec::Vp9] {
        assert_eq!(
            TsMuxer::new(&layout(codec, 0), 0).unwrap_err(),
            TsError::Unsupported
        );
    }
    // An explicit sample rate, a channel layout of its own, too short.
    for (config, error) in [
        ([0x17, 0x80].as_slice(), TsError::Unsupported),
        (&[0x11, 0x80], TsError::Unsupported),
        (&[0x11], TsError::Invalid),
    ] {
        assert_eq!(Adts::from_config(config).unwrap_err(), error);
    }
    let mut muxer = TsMuxer::new(&layout(VideoCodec::H264, 1), 1).unwrap();
    let mut out = Vec::new();
    muxer.write(&video(0, 0, true, 5), &mut out).unwrap();
    // ADTS counts 13 bits of length.
    assert_eq!(
        muxer.write(&audio(0, 0, 8_185), &mut out),
        Err(TsError::Invalid)
    );
}

/// Go Live compares what a stream uploads with the user's upload before it
/// starts: what this protocol adds must be in that figure.
#[test]
fn the_upload_estimate_covers_what_the_transport_stream_adds() {
    use openrecord_application::services::live::upload::overhead_percent;
    use openrecord_domain::stream::Protocol;

    // Two seconds of 4500 kbit/s at 50 frames per second, and AAC at 160.
    let mut muxer = TsMuxer::new(&layout(VideoCodec::H264, 1), 1).unwrap();
    let packets = (0..100)
        .map(|index| video(index * 20, index * 20, index % 100 == 0, 11_250))
        .chain((0..94).map(|index| audio(0, index * 1_024 / 48, 427)));
    let (mut media, mut sent) = (0, 0);
    let mut out = Vec::new();
    for packet in packets {
        media += packet.packet.data.len();
        out.clear();
        muxer.write(&packet, &mut out).unwrap();
        // Seven transport packets to a datagram: 16 bytes of SRT, 8 of
        // UDP and 20 of IP around them.
        sent += out.len() + out.len().div_ceil(7 * TS_PACKET) * 44;
    }
    let added = (sent - media) * 1_000 / media;
    let counted = usize::try_from(overhead_percent(Protocol::Srt)).unwrap() * 10;
    assert!(
        (counted - 30..=counted).contains(&added),
        "{added} in a thousand added, {counted} counted"
    );
}
