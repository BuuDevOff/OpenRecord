//! Recordings written by the real fragmented MP4 writer of
//! `openrecord-muxing` (a dev-dependency), for unit tests.
//!
//! The packets are synthetic AV1: a temporal delimiter, a sequence header
//! OBU on keyframes, and one frame OBU whose payload varies in length so
//! that fragments differ. They do not decode; the walker never decodes.

use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{ContainerWriter, MuxSummary, VideoTrackConfig};
use openrecord_media_core::{ColorSpace, FrameRate};
use openrecord_muxing::Fmp4Writer;

/// An OBU with a size field: header byte, LEB128 size, payload.
pub(crate) fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![(kind << 3) | 0x02];
    let mut size = payload.len();
    loop {
        let byte = u8::try_from(size & 0x7F).unwrap();
        size >>= 7;
        if size == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out.extend_from_slice(payload);
    out
}

/// Frame `index` at 30 fps.
pub(crate) fn packet(index: i64, keyframe: bool) -> EncodedPacket {
    let mut data = vec![0x12, 0x00];
    if keyframe {
        data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
    }
    let len = 5 + usize::try_from(index % 7).unwrap() * 3;
    data.extend(obu(6, &vec![u8::try_from(index & 0x7F).unwrap(); len]));
    EncodedPacket {
        video_codec: Some(VideoCodec::Av1),
        framing: PacketFraming::Obu,
        data: Bytes::from(data),
        pts: FrameRate::FPS_30.pts(index),
        dts: FrameRate::FPS_30.pts(index),
        is_keyframe: keyframe,
    }
}

/// One AV1 track, 320×180 at 30 fps, timescale 30.
pub(crate) fn track() -> VideoTrackConfig {
    VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: 320,
        height: 180,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(Bytes::from_static(&[0x81, 0x00, 0x0C, 0x00])),
        color_space: ColorSpace::BT709_SDR,
    }
}

/// A finished recording and every checkpoint the writer reported.
pub(crate) struct Recorded {
    pub data: Vec<u8>,
    /// The init segment first, then each fragment.
    pub checkpoints: Vec<MuxSummary>,
}

/// Record `frames` frames with a keyframe every `gop`, in fragments of at
/// most `max_fragment`.
pub(crate) fn record(frames: i64, gop: i64, max_fragment: Duration) -> Recorded {
    fn seen(summary: MuxSummary, checkpoints: &mut Vec<MuxSummary>) {
        if summary.bytes_written > checkpoints.last().map_or(0, |last| last.bytes_written) {
            checkpoints.push(summary);
        }
    }
    let mut data = Vec::new();
    let mut checkpoints = Vec::new();
    let mut writer = Fmp4Writer::new(&mut data, track(), max_fragment).unwrap();
    for index in 0..frames {
        writer
            .write_packet(0, &packet(index, index % gop == 0))
            .unwrap();
        seen(writer.checkpoint().committed, &mut checkpoints);
    }
    let summary = writer.finish().unwrap();
    seen(summary, &mut checkpoints);
    drop(writer);
    assert_eq!(data.len() as u64, summary.bytes_written);
    Recorded { data, checkpoints }
}
