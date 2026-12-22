//! FLV tag bodies carried by RTMP audio, video and data messages.
//!
//! Constants and layouts follow FFmpeg's `libavformat/flv.h` and
//! `libavformat/flvenc.c`:
//!
//! - **AVC (legacy tag).** One byte of frame type (key 1, inter 2) in the
//!   high nibble and codec id 7, so `0x17` or `0x27`; the AVCPacketType
//!   (0 sequence header with an `avcC`, 1 NAL units); a signed 24-bit
//!   composition time `pts - dts` in milliseconds.
//! - **AAC (legacy tag).** `0xAF` (codec 10, the 44 kHz, 16-bit and
//!   stereo flags FFmpeg always writes for AAC), then the AACPacketType
//!   (0 `AudioSpecificConfig`, 1 raw frame).
//! - **Enhanced RTMP (HEVC `hvc1`, AV1 `av01`).** `0x80 | frame type << 4
//!   | packet type`, then the FourCC. SequenceStart (0) carries the `hvcC`
//!   or `av1C`; HEVC CodedFrames (1) carry a composition time and
//!   CodedFramesX (3), used when `pts == dts`, none; AV1 always uses
//!   CodedFrames without a composition time.
//! - **Enhanced RTMP multitrack audio (ADR-0181).** Audio tracks after the
//!   first: `0x95` (SoundFormat 9, ExHeader, and AudioPacketType 5,
//!   Multitrack), then the AvMultitrackType OneTrack (0) in the high
//!   nibble and the AudioPacketType in the low one (0 SequenceStart with
//!   the `AudioSpecificConfig`, 1 CodedFrames with one raw frame), the
//!   FourCC `mp4a` and the track id (the track's index in the layout).
//!   The first track stays in the legacy tag, as FFmpeg 9.1's FLV muxer
//!   writes it.
//! - **Metadata.** `@setDataFrame`, `onMetaData` and an ECMA array, as
//!   FFmpeg's RTMP client sends it; `videocodecid` is the FourCC as a
//!   number for enhanced codecs.

use crate::amf0;

/// Video frame types (high nibble of the first byte).
const FRAME_KEY: u8 = 1;
const FRAME_INTER: u8 = 2;

/// Legacy codec id of AVC.
const CODEC_AVC: u8 = 7;

/// Legacy codec id of AAC (high nibble), with the sample rate, size and
/// channel flags FFmpeg writes for AAC.
pub(crate) const AAC_FLAGS: u8 = 0xAF;

/// Legacy codec id of AAC, for `audiocodecid`.
const AAC_CODEC_ID: f64 = 10.0;

/// SoundFormat ExHeader (9) in the high nibble with AudioPacketType
/// Multitrack (5): an Enhanced RTMP multitrack audio header.
const AUDIO_EX_MULTITRACK: u8 = 9 << 4 | 5;

/// AvMultitrackType OneTrack, in the high nibble of the second byte.
const MULTITRACK_ONE_TRACK: u8 = 0;

/// Enhanced RTMP audio packet types, in the low nibble of the second
/// byte of a multitrack header.
const AUDIO_PACKET_SEQUENCE_START: u8 = 0;
const AUDIO_PACKET_CODED_FRAMES: u8 = 1;

/// FourCC of AAC in Enhanced RTMP audio.
const AAC_FOURCC: [u8; 4] = *b"mp4a";

/// Marks an Enhanced RTMP video header.
const EX_HEADER: u8 = 0x80;

/// Enhanced RTMP video packet types.
const PACKET_SEQUENCE_START: u8 = 0;
const PACKET_CODED_FRAMES: u8 = 1;
const PACKET_CODED_FRAMES_X: u8 = 3;

/// Video codecs sent with Enhanced RTMP headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FourCc {
    Hevc,
    Av1,
}

impl FourCc {
    pub(crate) const fn bytes(self) -> [u8; 4] {
        match self {
            Self::Hevc => *b"hvc1",
            Self::Av1 => *b"av01",
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Hevc => "hvc1",
            Self::Av1 => "av01",
        }
    }

    /// The FourCC read as a big-endian number, the `videocodecid` of an
    /// enhanced stream.
    pub(crate) fn codec_id(self) -> f64 {
        f64::from(u32::from_be_bytes(self.bytes()))
    }
}

/// A signed 24-bit big-endian value, clamped to its range.
fn write_si24(out: &mut Vec<u8>, value: i32) {
    let clamped = value.clamp(-0x80_0000, 0x7F_FFFF);
    out.extend_from_slice(&clamped.to_be_bytes()[1..]);
}

fn frame_type(keyframe: bool) -> u8 {
    if keyframe {
        FRAME_KEY
    } else {
        FRAME_INTER
    }
}

/// AVC sequence header: `0x17 0x00`, composition time 0, then the `avcC`.
pub(crate) fn avc_sequence_header(out: &mut Vec<u8>, avcc: &[u8]) {
    out.extend_from_slice(&[FRAME_KEY << 4 | CODEC_AVC, 0, 0, 0, 0]);
    out.extend_from_slice(avcc);
}

/// Header of AVC NAL units; length-prefixed NAL units follow.
pub(crate) fn avc_nalu_header(out: &mut Vec<u8>, keyframe: bool, composition_ms: i32) {
    out.push(frame_type(keyframe) << 4 | CODEC_AVC);
    out.push(1);
    write_si24(out, composition_ms);
}

/// AAC sequence header: `0xAF 0x00`, then the `AudioSpecificConfig`.
pub(crate) fn aac_sequence_header(out: &mut Vec<u8>, config: &[u8]) {
    out.extend_from_slice(&[AAC_FLAGS, 0]);
    out.extend_from_slice(config);
}

/// Header of a raw AAC frame; the frame follows.
pub(crate) fn aac_raw_header(out: &mut Vec<u8>) {
    out.extend_from_slice(&[AAC_FLAGS, 1]);
}

/// One multitrack audio header: the packet type and the track id.
fn aac_multitrack_header(out: &mut Vec<u8>, packet_type: u8, track_id: u8) {
    out.extend_from_slice(&[AUDIO_EX_MULTITRACK, MULTITRACK_ONE_TRACK << 4 | packet_type]);
    out.extend_from_slice(&AAC_FOURCC);
    out.push(track_id);
}

/// Enhanced RTMP multitrack SequenceStart of AAC track `track_id`, then
/// its `AudioSpecificConfig`.
pub(crate) fn aac_multitrack_sequence_start(out: &mut Vec<u8>, track_id: u8, config: &[u8]) {
    aac_multitrack_header(out, AUDIO_PACKET_SEQUENCE_START, track_id);
    out.extend_from_slice(config);
}

/// Header of one raw frame of AAC track `track_id` in an Enhanced RTMP
/// multitrack CodedFrames packet; the frame follows.
pub(crate) fn aac_multitrack_frame_header(out: &mut Vec<u8>, track_id: u8) {
    aac_multitrack_header(out, AUDIO_PACKET_CODED_FRAMES, track_id);
}

/// Enhanced RTMP SequenceStart with the decoder configuration record.
pub(crate) fn ex_sequence_start(out: &mut Vec<u8>, fourcc: FourCc, config: &[u8]) {
    out.push(EX_HEADER | FRAME_KEY << 4 | PACKET_SEQUENCE_START);
    out.extend_from_slice(&fourcc.bytes());
    out.extend_from_slice(config);
}

/// Header of Enhanced RTMP coded frames; the frame data follows.
///
/// HEVC with a composition time uses CodedFrames and a signed 24-bit
/// time, HEVC without one CodedFramesX; AV1 always uses CodedFrames
/// without a time field.
pub(crate) fn ex_coded_frames_header(
    out: &mut Vec<u8>,
    fourcc: FourCc,
    keyframe: bool,
    composition_ms: i32,
) {
    let frame = frame_type(keyframe) << 4;
    match fourcc {
        FourCc::Hevc if composition_ms != 0 => {
            out.push(EX_HEADER | frame | PACKET_CODED_FRAMES);
            out.extend_from_slice(&fourcc.bytes());
            write_si24(out, composition_ms);
        }
        FourCc::Hevc => {
            out.push(EX_HEADER | frame | PACKET_CODED_FRAMES_X);
            out.extend_from_slice(&fourcc.bytes());
        }
        FourCc::Av1 => {
            out.push(EX_HEADER | frame | PACKET_CODED_FRAMES);
            out.extend_from_slice(&fourcc.bytes());
        }
    }
}

/// What `onMetaData` describes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Metadata<'a> {
    pub width: u32,
    pub height: u32,
    pub frame_rate: f64,
    pub video_kbps: Option<u32>,
    /// 7 for AVC, the FourCC number for enhanced codecs.
    pub video_codec_id: f64,
    pub audio: Option<AudioMetadata>,
    pub encoder: &'a str,
}

/// The audio part of `onMetaData` (AAC only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AudioMetadata {
    pub kbps: u32,
    pub sample_rate: u32,
    pub stereo: bool,
}

/// The legacy `videocodecid` of AVC.
pub(crate) const AVC_CODEC_ID: f64 = 7.0;

/// `@setDataFrame("onMetaData", {...})` for a data message.
pub(crate) fn set_data_frame(out: &mut Vec<u8>, metadata: &Metadata<'_>) {
    amf0::write_string(out, "@setDataFrame");
    amf0::write_string(out, "onMetaData");
    let count = 5
        + u32::from(metadata.video_kbps.is_some())
        + if metadata.audio.is_some() { 5 } else { 0 }
        + 1;
    amf0::write_ecma_array_start(out, count);
    let number = |out: &mut Vec<u8>, name: &str, value: f64| {
        amf0::write_property_name(out, name);
        amf0::write_number(out, value);
    };
    number(out, "duration", 0.0);
    number(out, "width", f64::from(metadata.width));
    number(out, "height", f64::from(metadata.height));
    if let Some(kbps) = metadata.video_kbps {
        number(out, "videodatarate", f64::from(kbps));
    }
    number(out, "framerate", metadata.frame_rate);
    number(out, "videocodecid", metadata.video_codec_id);
    if let Some(audio) = metadata.audio {
        number(out, "audiodatarate", f64::from(audio.kbps));
        number(out, "audiosamplerate", f64::from(audio.sample_rate));
        number(out, "audiosamplesize", 16.0);
        amf0::write_property_name(out, "stereo");
        amf0::write_bool(out, audio.stereo);
        number(out, "audiocodecid", AAC_CODEC_ID);
    }
    amf0::write_property_name(out, "encoder");
    amf0::write_string(out, metadata.encoder);
    amf0::write_object_end(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::amf0::{Decoder, Value};

    #[test]
    fn avc_sequence_header_and_nal_units() {
        let mut out = Vec::new();
        avc_sequence_header(&mut out, &[1, 0x42, 0xC0, 0x1E]);
        assert_eq!(out, [0x17, 0x00, 0, 0, 0, 1, 0x42, 0xC0, 0x1E]);

        out.clear();
        avc_nalu_header(&mut out, true, 0);
        assert_eq!(out, [0x17, 0x01, 0, 0, 0]);
        out.clear();
        avc_nalu_header(&mut out, false, 66);
        assert_eq!(out, [0x27, 0x01, 0x00, 0x00, 0x42]);
        out.clear();
        avc_nalu_header(&mut out, false, -33);
        assert_eq!(out, [0x27, 0x01, 0xFF, 0xFF, 0xDF]);
        out.clear();
        avc_nalu_header(&mut out, false, i32::MAX);
        assert_eq!(out, [0x27, 0x01, 0x7F, 0xFF, 0xFF]);
        out.clear();
        avc_nalu_header(&mut out, false, i32::MIN);
        assert_eq!(out, [0x27, 0x01, 0x80, 0x00, 0x00]);
    }

    #[test]
    fn aac_headers() {
        let mut out = Vec::new();
        aac_sequence_header(&mut out, &[0x11, 0x88]);
        assert_eq!(out, [0xAF, 0x00, 0x11, 0x88]);
        out.clear();
        aac_raw_header(&mut out);
        assert_eq!(out, [0xAF, 0x01]);
    }

    #[test]
    fn multitrack_aac_headers_match_ffmpeg() {
        // The bytes FFmpeg 9.1's FLV muxer wrote for the second AAC track
        // of a file (ADR-0181): `95 00 'mp4a' 01 12 08` and
        // `95 01 'mp4a' 01` before the frame.
        let mut out = Vec::new();
        aac_multitrack_sequence_start(&mut out, 1, &[0x12, 0x08]);
        assert_eq!(out, [0x95, 0x00, b'm', b'p', b'4', b'a', 1, 0x12, 0x08]);
        out.clear();
        aac_multitrack_frame_header(&mut out, 1);
        assert_eq!(out, [0x95, 0x01, b'm', b'p', b'4', b'a', 1]);
        out.clear();
        aac_multitrack_frame_header(&mut out, 255);
        assert_eq!(out, [0x95, 0x01, b'm', b'p', b'4', b'a', 255]);
    }

    #[test]
    fn hevc_enhanced_headers() {
        let mut out = Vec::new();
        ex_sequence_start(&mut out, FourCc::Hevc, &[1, 2]);
        assert_eq!(out, [0x90, b'h', b'v', b'c', b'1', 1, 2]);

        out.clear();
        ex_coded_frames_header(&mut out, FourCc::Hevc, true, 0);
        assert_eq!(out, [0x93, b'h', b'v', b'c', b'1']);
        out.clear();
        ex_coded_frames_header(&mut out, FourCc::Hevc, false, 0);
        assert_eq!(out, [0xA3, b'h', b'v', b'c', b'1']);
        out.clear();
        ex_coded_frames_header(&mut out, FourCc::Hevc, true, 33);
        assert_eq!(out, [0x91, b'h', b'v', b'c', b'1', 0, 0, 33]);
        out.clear();
        ex_coded_frames_header(&mut out, FourCc::Hevc, false, -1);
        assert_eq!(out, [0xA1, b'h', b'v', b'c', b'1', 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn av1_enhanced_headers_never_carry_a_composition_time() {
        let mut out = Vec::new();
        ex_sequence_start(&mut out, FourCc::Av1, &[0x81, 0, 0x0C, 0]);
        assert_eq!(out, [0x90, b'a', b'v', b'0', b'1', 0x81, 0, 0x0C, 0]);
        out.clear();
        ex_coded_frames_header(&mut out, FourCc::Av1, true, 40);
        assert_eq!(out, [0x91, b'a', b'v', b'0', b'1']);
        out.clear();
        ex_coded_frames_header(&mut out, FourCc::Av1, false, 0);
        assert_eq!(out, [0xA1, b'a', b'v', b'0', b'1']);
    }

    #[test]
    fn fourcc_codec_ids_are_the_big_endian_numbers() {
        assert_eq!(FourCc::Hevc.codec_id(), f64::from(0x6876_6331_u32));
        assert_eq!(FourCc::Av1.codec_id(), f64::from(0x6176_3031_u32));
        assert_eq!(FourCc::Hevc.as_str(), "hvc1");
    }

    fn names(value: &Value) -> Vec<&str> {
        match value {
            Value::EcmaArray(properties) => properties.iter().map(|(k, _)| k.as_str()).collect(),
            _ => panic!("not an ECMA array"),
        }
    }

    #[test]
    fn metadata_with_audio_lists_every_property() {
        let mut out = Vec::new();
        set_data_frame(
            &mut out,
            &Metadata {
                width: 64,
                height: 48,
                frame_rate: 30.0,
                video_kbps: Some(2_500),
                video_codec_id: AVC_CODEC_ID,
                audio: Some(AudioMetadata {
                    kbps: 128,
                    sample_rate: 48_000,
                    stereo: false,
                }),
                encoder: "OpenRecord 0.0.0",
            },
        );
        // The ECMA array header: marker and a count of 12 properties.
        let header_at = 3 + 13 + 3 + 10;
        assert_eq!(&out[header_at..header_at + 5], &[0x08, 0, 0, 0, 12]);
        assert_eq!(&out[out.len() - 3..], &[0, 0, 9]);
        let values = Decoder::new(&out).read_all().unwrap();
        assert_eq!(values[0].as_str(), Some("@setDataFrame"));
        assert_eq!(values[1].as_str(), Some("onMetaData"));
        assert_eq!(
            names(&values[2]),
            [
                "duration",
                "width",
                "height",
                "videodatarate",
                "framerate",
                "videocodecid",
                "audiodatarate",
                "audiosamplerate",
                "audiosamplesize",
                "stereo",
                "audiocodecid",
                "encoder"
            ]
        );
        let get = |name| values[2].property(name).and_then(Value::as_number);
        assert_eq!(get("width"), Some(64.0));
        assert_eq!(get("videocodecid"), Some(7.0));
        assert_eq!(get("audiocodecid"), Some(10.0));
        assert_eq!(get("audiosamplerate"), Some(48_000.0));
        assert_eq!(values[2].property("stereo"), Some(&Value::Boolean(false)));
    }

    #[test]
    fn metadata_of_an_enhanced_video_only_stream() {
        let mut out = Vec::new();
        set_data_frame(
            &mut out,
            &Metadata {
                width: 160,
                height: 90,
                frame_rate: 30.0,
                video_kbps: None,
                video_codec_id: FourCc::Av1.codec_id(),
                audio: None,
                encoder: "OpenRecord 0.0.0",
            },
        );
        let values = Decoder::new(&out).read_all().unwrap();
        assert_eq!(
            names(&values[2]),
            [
                "duration",
                "width",
                "height",
                "framerate",
                "videocodecid",
                "encoder"
            ]
        );
        assert_eq!(
            values[2]
                .property("videocodecid")
                .and_then(Value::as_number),
            Some(f64::from(u32::from_be_bytes(*b"av01")))
        );
        let header_at = 3 + 13 + 3 + 10;
        assert_eq!(&out[header_at..header_at + 5], &[0x08, 0, 0, 0, 6]);
    }
}
