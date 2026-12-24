//! The inline record header of the packet store (spec § 4.1) and its
//! CRC-32.
//!
//! Every record is a fixed [`HEADER_LEN`]-byte header, little endian,
//! followed by its payload:
//!
//! | Offset | Field | Type |
//! |---|---|---|
//! | 0 | magic `OR` | 2 bytes |
//! | 2 | kind: 1 packet, 2 gap | u8 |
//! | 3 | flags: bit 0 keyframe | u8 |
//! | 4 | track | u8 |
//! | 5 | video codec: 0 audio, 1 H.264, 2 HEVC, 3 AV1, 4 VP8, 5 VP9 | u8 |
//! | 6 | framing: 0 raw, 1 Annex B, 2 length-prefixed, 3 OBU | u8 |
//! | 7 | reserved, 0 | u8 |
//! | 8 | epoch | u32 |
//! | 12 | payload length | u32 |
//! | 16 | CRC-32 of bytes 0-15, 20-63 and the payload | u32 |
//! | 20 | pts time base | u32 |
//! | 24 | dts time base | u32 |
//! | 28 | packets dropped (gap records) | u32 |
//! | 32 | pts ticks | i64 |
//! | 40 | dts ticks | i64 |
//! | 48 | capture time, nanoseconds of the media clock | i64 |
//! | 56 | reserved, 0 | 8 bytes |

use openrecord_media_core::Timestamp;

use crate::ports::encoding::{PacketFraming, VideoCodec};

/// Bytes of a record header.
pub const HEADER_LEN: usize = 64;

const MAGIC: [u8; 2] = *b"OR";
const KIND_PACKET: u8 = 1;
const KIND_GAP: u8 = 2;
const FLAG_KEYFRAME: u8 = 1;

/// What a record holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Packet,
    Gap,
}

/// A decoded record header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    pub kind: Kind,
    pub keyframe: bool,
    pub track: u8,
    pub video_codec: Option<VideoCodec>,
    pub framing: PacketFraming,
    pub epoch: u32,
    pub length: u32,
    pub checksum: u32,
    pub pts: Timestamp,
    pub dts: Timestamp,
    pub dropped: u32,
    pub capture: i64,
}

impl Header {
    /// Bytes the record takes in the medium, header included.
    pub fn size(&self) -> u64 {
        HEADER_LEN as u64 + u64::from(self.length)
    }

    /// The header bytes, with the checksum field as it is.
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0_u8; HEADER_LEN];
        out[0..2].copy_from_slice(&MAGIC);
        out[2] = match self.kind {
            Kind::Packet => KIND_PACKET,
            Kind::Gap => KIND_GAP,
        };
        out[3] = if self.keyframe { FLAG_KEYFRAME } else { 0 };
        out[4] = self.track;
        out[5] = codec_code(self.video_codec);
        out[6] = framing_code(self.framing);
        out[8..12].copy_from_slice(&self.epoch.to_le_bytes());
        out[12..16].copy_from_slice(&self.length.to_le_bytes());
        out[16..20].copy_from_slice(&self.checksum.to_le_bytes());
        out[20..24].copy_from_slice(&self.pts.time_base_hz.to_le_bytes());
        out[24..28].copy_from_slice(&self.dts.time_base_hz.to_le_bytes());
        out[28..32].copy_from_slice(&self.dropped.to_le_bytes());
        out[32..40].copy_from_slice(&self.pts.ticks.to_le_bytes());
        out[40..48].copy_from_slice(&self.dts.ticks.to_le_bytes());
        out[48..56].copy_from_slice(&self.capture.to_le_bytes());
        out
    }

    /// The header in `bytes`, or `None` when its magic, kind or codes are
    /// not those of a record. The checksum is not checked here.
    pub fn decode(bytes: &[u8; HEADER_LEN]) -> Option<Self> {
        if bytes[0..2] != MAGIC || bytes[7] != 0 || bytes[3] & !FLAG_KEYFRAME != 0 {
            return None;
        }
        let kind = match bytes[2] {
            KIND_PACKET => Kind::Packet,
            KIND_GAP => Kind::Gap,
            _ => return None,
        };
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or([0; 4]));
        let i64_at = |at: usize| i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or([0; 8]));
        Some(Self {
            kind,
            keyframe: bytes[3] & FLAG_KEYFRAME != 0,
            track: bytes[4],
            video_codec: codec_of(bytes[5])?,
            framing: framing_of(bytes[6])?,
            epoch: u32_at(8),
            length: u32_at(12),
            checksum: u32_at(16),
            pts: Timestamp::new(i64_at(32), u32_at(20)),
            dts: Timestamp::new(i64_at(40), u32_at(24)),
            dropped: u32_at(28),
            capture: i64_at(48),
        })
    }
}

/// The checksum of a record: its header bytes without the checksum
/// field, then its payload.
pub(crate) fn checksum<P: AsRef<[u8]>>(header: &[u8; HEADER_LEN], payload: &[P]) -> u32 {
    payload
        .iter()
        .fold(
            Crc32::new().update(&header[..16]).update(&header[20..]),
            |crc, part| crc.update(part.as_ref()),
        )
        .finish()
}

fn codec_code(codec: Option<VideoCodec>) -> u8 {
    match codec {
        None => 0,
        Some(VideoCodec::H264) => 1,
        Some(VideoCodec::Hevc) => 2,
        Some(VideoCodec::Av1) => 3,
        Some(VideoCodec::Vp8) => 4,
        Some(VideoCodec::Vp9) => 5,
    }
}

/// `None` when `code` is no codec code; `Some(None)` for audio.
#[allow(clippy::option_option)]
fn codec_of(code: u8) -> Option<Option<VideoCodec>> {
    Some(match code {
        0 => None,
        1 => Some(VideoCodec::H264),
        2 => Some(VideoCodec::Hevc),
        3 => Some(VideoCodec::Av1),
        4 => Some(VideoCodec::Vp8),
        5 => Some(VideoCodec::Vp9),
        _ => return None,
    })
}

fn framing_code(framing: PacketFraming) -> u8 {
    match framing {
        PacketFraming::Raw => 0,
        PacketFraming::AnnexB => 1,
        PacketFraming::LengthPrefixed4 => 2,
        PacketFraming::Obu => 3,
    }
}

fn framing_of(code: u8) -> Option<PacketFraming> {
    Some(match code {
        0 => PacketFraming::Raw,
        1 => PacketFraming::AnnexB,
        2 => PacketFraming::LengthPrefixed4,
        3 => PacketFraming::Obu,
        _ => return None,
    })
}

/// CRC-32 (IEEE 802.3, reflected, as in zlib and PNG), sixteen bytes at a
/// time with one table for each, since every packet kept for a replay goes
/// through it. The workspace's `crc32fast` is not a dependency of this
/// crate (ADR-0089: no new dependency).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Crc32(u32);

/// `TABLES[n][byte]` is the checksum of `byte` followed by `n` zero bytes.
static TABLES: [[u32; 256]; 16] = {
    let mut tables = [[0_u32; 256]; 16];
    let mut index = 0;
    while index < 256 {
        #[allow(clippy::cast_possible_truncation)] // index < 256
        let mut crc = index as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        tables[0][index] = crc;
        index += 1;
    }
    let mut zeros = 1;
    while zeros < 16 {
        let mut index = 0;
        while index < 256 {
            let shorter = tables[zeros - 1][index];
            tables[zeros][index] = (shorter >> 8) ^ tables[0][(shorter & 0xFF) as usize];
            index += 1;
        }
        zeros += 1;
    }
    tables
};

impl Crc32 {
    pub(crate) const fn new() -> Self {
        Self(!0)
    }

    #[must_use]
    pub(crate) fn update(mut self, bytes: &[u8]) -> Self {
        let (blocks, rest) = bytes.as_chunks::<16>();
        for block in blocks {
            let mut mixed = *block;
            for (byte, crc) in mixed.iter_mut().zip(self.0.to_le_bytes()) {
                *byte ^= crc;
            }
            self.0 = mixed
                .iter()
                .zip(TABLES.iter().rev())
                .fold(0, |crc, (&byte, table)| crc ^ table[usize::from(byte)]);
        }
        for &byte in rest {
            let low = self.0.to_le_bytes()[0];
            self.0 = (self.0 >> 8) ^ TABLES[0][usize::from(low ^ byte)];
        }
        self
    }

    pub(crate) const fn finish(self) -> u32 {
        !self.0
    }
}
