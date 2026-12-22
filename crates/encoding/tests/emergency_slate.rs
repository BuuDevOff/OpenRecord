//! The emergency slate encoded by rav1e (`TASK.md` 17.6c, ADR-0224): the
//! clip is parsed back OBU by OBU (sequence header, frame size, frame
//! types), and its configuration is compared with a live session's that
//! encoded other pictures with the same settings: the `av1C` record and
//! the sequence header OBU must be the same bytes, so the slate can be
//! spliced into the live connection without new sequence headers.
//!
//! No AV1 decoder is in the workspace, so the pictures themselves are not
//! decoded; the slate picture is checked pixel by pixel in
//! `openrecord-application`.

use std::sync::Arc;

use openrecord_application::ports::encoding::{
    EncodedPacket, EncoderError, GopConfig, LatencyMode, PacketFraming, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::delay_protection::slate::{
    prepare_slate_video, slate_frames, SlateVideo,
};
use openrecord_encoding::Rav1eVideoEncoder;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, VideoFrame};

const WIDTH: u32 = 192;
const HEIGHT: u32 = 108;
const GOP: u32 = 30;

const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_FRAME_HEADER: u8 = 3;
const OBU_FRAME: u8 = 6;

fn config(format: PixelFormat, width: u32, height: u32) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: format,
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 40 },
        gop: GopConfig {
            keyframe_interval_frames: GOP,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    }
}

// ------------------------------------------------------------ OBU parsing

/// One OBU: its type and payload.
struct Obu<'a> {
    kind: u8,
    payload: &'a [u8],
}

fn leb128(data: &[u8]) -> (usize, usize) {
    let mut value = 0_usize;
    for (index, byte) in data.iter().enumerate().take(8) {
        value |= usize::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return (value, index + 1);
        }
    }
    panic!("a LEB128 value longer than 8 bytes");
}

/// The OBUs of a packet in the low-overhead format (AV1 § 5.2), each with
/// its size field.
fn obus(mut data: &[u8]) -> Vec<Obu<'_>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let header = data[0];
        assert_eq!(header & 0x80, 0, "forbidden bit");
        assert_ne!(header & 0x02, 0, "every OBU carries its size");
        let kind = (header >> 3) & 0x0f;
        let extension = usize::from(header & 0x04 != 0);
        let (size, length) = leb128(&data[1 + extension..]);
        let start = 1 + extension + length;
        out.push(Obu {
            kind,
            payload: &data[start..start + size],
        });
        data = &data[start + size..];
    }
    out
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, count: u32) -> u64 {
        let mut value = 0;
        for _ in 0..count {
            let bit = (self.data[self.at / 8] >> (7 - self.at % 8)) & 1;
            value = (value << 1) | u64::from(bit);
            self.at += 1;
        }
        value
    }

    fn flag(&mut self) -> bool {
        self.read(1) == 1
    }

    fn uvlc(&mut self) -> u64 {
        let mut zeros = 0;
        while !self.flag() {
            zeros += 1;
        }
        if zeros >= 32 {
            return u64::from(u32::MAX);
        }
        self.read(zeros) + (1 << zeros) - 1
    }
}

/// What the test reads of a sequence header (AV1 § 5.5).
#[derive(Debug, PartialEq, Eq)]
struct SequenceHeader {
    profile: u64,
    reduced_still_picture_header: bool,
    max_width: u64,
    max_height: u64,
}

fn sequence_header(payload: &[u8]) -> SequenceHeader {
    let mut bits = Bits {
        data: payload,
        at: 0,
    };
    let profile = bits.read(3);
    let _still_picture = bits.flag();
    let reduced = bits.flag();
    if reduced {
        bits.read(5);
    } else {
        let mut buffer_delay_bits = 0;
        let mut decoder_model = false;
        if bits.flag() {
            // timing_info
            bits.read(32);
            bits.read(32);
            if bits.flag() {
                bits.uvlc();
            }
            decoder_model = bits.flag();
            if decoder_model {
                #[allow(clippy::cast_possible_truncation)] // 5 bits
                let length = bits.read(5) as u32 + 1;
                buffer_delay_bits = length;
                bits.read(32);
                bits.read(5);
                bits.read(5);
            }
        }
        let initial_display_delay = bits.flag();
        let points = bits.read(5) + 1;
        for _ in 0..points {
            bits.read(12);
            if bits.read(5) > 7 {
                bits.read(1);
            }
            if decoder_model && bits.flag() {
                bits.read(buffer_delay_bits);
                bits.read(buffer_delay_bits);
                bits.read(1);
            }
            if initial_display_delay && bits.flag() {
                bits.read(4);
            }
        }
    }
    #[allow(clippy::cast_possible_truncation)] // 4 bits
    let width_bits = bits.read(4) as u32 + 1;
    #[allow(clippy::cast_possible_truncation)] // 4 bits
    let height_bits = bits.read(4) as u32 + 1;
    SequenceHeader {
        profile,
        reduced_still_picture_header: reduced,
        max_width: bits.read(width_bits) + 1,
        max_height: bits.read(height_bits) + 1,
    }
}

/// `frame_type` of a frame header (AV1 § 5.9.2): 0 for a key frame, or
/// `None` for a frame that only shows an earlier one.
fn frame_type(payload: &[u8], header: &SequenceHeader) -> Option<u64> {
    if header.reduced_still_picture_header {
        return Some(0);
    }
    let mut bits = Bits {
        data: payload,
        at: 0,
    };
    if bits.flag() {
        return None;
    }
    Some(bits.read(2))
}

/// The packet's sequence header OBU payload, if it has one.
fn sequence_obu(packet: &EncodedPacket) -> Option<Vec<u8>> {
    obus(&packet.data)
        .into_iter()
        .find(|obu| obu.kind == OBU_SEQUENCE_HEADER)
        .map(|obu| obu.payload.to_vec())
}

/// The frame type of the packet's frame OBU.
fn packet_frame_type(packet: &EncodedPacket, header: &SequenceHeader) -> Option<u64> {
    let obu = obus(&packet.data)
        .into_iter()
        .find(|obu| obu.kind == OBU_FRAME || obu.kind == OBU_FRAME_HEADER)
        .expect("a frame OBU");
    frame_type(obu.payload, header)
}

// ------------------------------------------------------------------ tests

fn slate(format: PixelFormat) -> SlateVideo {
    let mut encoder = Rav1eVideoEncoder::new(config(format, WIDTH, HEIGHT)).expect("rav1e opens");
    prepare_slate_video(&mut encoder).expect("the slate encodes")
}

/// A live session's packets: `frames` pictures of a moving gradient.
fn live(config: &VideoEncoderConfig, frames: u32) -> (Vec<EncodedPacket>, Option<bytes::Bytes>) {
    let mut encoder = Rav1eVideoEncoder::new(config.clone()).expect("rav1e opens");
    let (w, h) = (config.width as usize, config.height as usize);
    let mut packets = Vec::new();
    for index in 0..frames {
        let mut data = vec![128_u8; w * h * 3 / 2];
        for (at, pixel) in data[..w * h].iter_mut().enumerate() {
            #[allow(clippy::cast_possible_truncation)] // modulo 256
            let value = ((at % w + at / w) as u32 + index * 7) as u8;
            *pixel = value;
        }
        let frame = VideoFrame::Cpu {
            format: config.input_pixel_format,
            width: config.width,
            height: config.height,
            stride: config.width,
            data: Arc::from(data),
            color_space: config.color_space,
            pts: config.frame_rate.pts(i64::from(index)),
        };
        loop {
            match encoder.feed(&frame) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                Err(error) => panic!("encode failed: {error}"),
            }
        }
        encoder.drain(&mut packets).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    (packets, encoder.codec_config())
}

#[test]
fn the_rav1e_slate_parses_back_as_one_gop_starting_at_a_key_frame() {
    for format in [PixelFormat::I420, PixelFormat::Nv12] {
        let slate = slate(format);
        let packets = slate.packets();
        assert_eq!(packets.len(), slate_frames(slate.config()) as usize);
        assert_eq!(packets.len(), GOP as usize);
        let header_bytes = sequence_obu(&packets[0]).expect("a sequence header in the key frame");
        let header = sequence_header(&header_bytes);
        assert_eq!(header.profile, 0, "Main profile for 8-bit 4:2:0");
        assert_eq!((header.max_width, header.max_height), (192, 108));
        assert_eq!(packet_frame_type(&packets[0], &header), Some(0));
        assert!(packets[0].is_keyframe);
        for (index, packet) in (0_i64..).zip(packets) {
            assert_eq!(packet.video_codec, Some(VideoCodec::Av1));
            assert_eq!(packet.framing, PacketFraming::Obu);
            assert_eq!(packet.pts, FrameRate::FPS_30.pts(index));
            assert_eq!(packet.dts, packet.pts);
            if index > 0 {
                assert!(!packet.is_keyframe, "frame {index}");
                assert_ne!(packet_frame_type(packet, &header), Some(0), "frame {index}");
            }
        }
        // A still picture costs little once its key frame is sent.
        let key = packets[0].data.len();
        assert!(
            packets[1..].iter().all(|packet| packet.data.len() < key),
            "an inter frame as large as the {key}-byte key frame"
        );
    }
}

#[test]
fn the_rav1e_slate_has_the_live_sessions_configuration_bytes() {
    let slate = slate(PixelFormat::I420);
    let (live_packets, live_record) = live(&config(PixelFormat::I420, WIDTH, HEIGHT), 31);
    assert!(live_packets[0].is_keyframe);
    assert_eq!(slate.codec_config(), live_record.as_ref());
    assert_eq!(
        sequence_obu(&slate.packets()[0]),
        sequence_obu(&live_packets[0])
    );
    // The second live key frame repeats the same sequence header.
    assert!(live_packets[30].is_keyframe);
    assert_eq!(
        sequence_obu(&live_packets[30]),
        sequence_obu(&live_packets[0])
    );
    // Another size gives another sequence header: the comparison sees it.
    let (other, _) = live(&config(PixelFormat::I420, 128, 72), 1);
    let other = sequence_obu(&other[0]).unwrap();
    assert_ne!(Some(other.clone()), sequence_obu(&slate.packets()[0]));
    let other = sequence_header(&other);
    assert_eq!((other.max_width, other.max_height), (128, 72));
}
