//! A small MPEG transport stream muxer for SRT (ADR-0312).
//!
//! One program (ISO/IEC 13818-1): a PAT, a PMT, H.264 or HEVC video as
//! Annex B access units with a delimiter, and AAC audio with ADTS
//! headers. The video carries the clock reference. The tables are
//! repeated before every keyframe and at least every half second, so a
//! receiver can join at any keyframe.
//!
//! The identifiers are those FFmpeg's muxer uses by default
//! (`libavformat/mpegtsenc.c`): PMT on 0x1000, elementary streams from
//! 0x100.

use openrecord_application::ports::encoding::{EncodedPacket, VideoCodec};
use openrecord_application::ports::streaming::{StreamLayout, StreamPacket, Track};
use openrecord_media_core::Timestamp;

use crate::annex_b::AnnexB;
use crate::nal::NalCodec;

/// Bytes of one transport packet.
pub(crate) const TS_PACKET: usize = 188;

/// Ticks of the 90 kHz clock per second.
const TICKS: i64 = 90_000;
/// Where the first keyframe is placed: later than zero, so audio that
/// belongs a little before it still has a valid time.
const START: i64 = TICKS;
/// How far the clock reference runs behind the video's decoding time.
const PCR_LEAD: i64 = TICKS / 10;
/// Longest time between two repetitions of the tables.
const PSI_INTERVAL: i64 = TICKS / 2;

const PAT_PID: u16 = 0;
const PMT_PID: u16 = 0x1000;
const VIDEO_PID: u16 = 0x100;
const PROGRAM: u16 = 1;

const STREAM_TYPE_AAC_ADTS: u8 = 0x0F;
const STREAM_TYPE_H264: u8 = 0x1B;
const STREAM_TYPE_HEVC: u8 = 0x24;

const STREAM_ID_VIDEO: u8 = 0xE0;
const STREAM_ID_AUDIO: u8 = 0xC0;

/// Why a layout or a packet cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TsError {
    /// The codec, or its configuration, has no place in the stream.
    Unsupported,
    /// The packet or its configuration record is malformed.
    Invalid,
}

/// The fixed fields of the ADTS header of one AAC track (ISO/IEC
/// 13818-7, 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Adts {
    /// `profile_ObjectType`: the audio object type less one.
    profile: u8,
    frequency_index: u8,
    channel_configuration: u8,
}

const ADTS_HEADER: usize = 7;

impl Adts {
    /// From an `AudioSpecificConfig` (ISO/IEC 14496-3, 1.6.2.1). ADTS
    /// names the rate and the channels by index only, so an explicit rate
    /// or a channel layout of its own is refused.
    fn from_config(config: &[u8]) -> Result<Self, TsError> {
        let [first, second, ..] = *config else {
            return Err(TsError::Invalid);
        };
        let object_type = first >> 3;
        let frequency_index = ((first & 7) << 1) | (second >> 7);
        let channel_configuration = (second >> 3) & 0x0F;
        if !(1..=4).contains(&object_type)
            || frequency_index > 12
            || !(1..=7).contains(&channel_configuration)
        {
            return Err(TsError::Unsupported);
        }
        Ok(Self {
            profile: object_type - 1,
            frequency_index,
            channel_configuration,
        })
    }

    /// The header of a frame of `len` bytes.
    fn header(self, len: usize) -> Result<[u8; ADTS_HEADER], TsError> {
        let total = u16::try_from(len + ADTS_HEADER)
            .ok()
            .filter(|total| *total < 1 << 13)
            .ok_or(TsError::Invalid)?;
        let [high, low] = total.to_be_bytes();
        Ok([
            0xFF,
            0xF1, // MPEG-4, layer 0, no CRC
            (self.profile << 6) | (self.frequency_index << 2) | (self.channel_configuration >> 2),
            ((self.channel_configuration & 3) << 6) | (high >> 3),
            (high << 5) | (low >> 3),
            (low << 5) | 0x1F, // buffer fullness: variable rate
            0xFC,
        ])
    }
}

/// One elementary stream's place in the transport stream.
#[derive(Debug, Clone, Copy)]
struct Pid {
    pid: u16,
    continuity: u8,
}

impl Pid {
    fn next(&mut self) -> u8 {
        let current = self.continuity;
        self.continuity = (current + 1) & 0x0F;
        current
    }
}

/// Writes the packets of a stream as transport packets.
#[derive(Debug)]
pub(crate) struct TsMuxer {
    video_type: u8,
    annex_b: AnnexB,
    audio: Vec<Adts>,
    pat: Pid,
    pmt: Pid,
    video_pid: Pid,
    audio_pids: Vec<Pid>,
    /// Decoding time of the first keyframe, in ticks.
    base: Option<i64>,
    /// When the tables were last written.
    tables_at: i64,
    unit: Vec<u8>,
    pes: Vec<u8>,
}

fn ticks(timestamp: Timestamp) -> Result<i64, TsError> {
    timestamp
        .rescale(90_000)
        .map(|scaled| scaled.ticks)
        .map_err(|_| TsError::Invalid)
}

/// A PTS, DTS or PCR base: 33 bits that wrap.
fn wrapped(ticks: i64) -> u64 {
    u64::try_from(ticks.rem_euclid(1 << 33)).unwrap_or(0)
}

impl TsMuxer {
    /// For the video of `layout` and its first `audio_tracks` audio
    /// tracks.
    pub(crate) fn new(layout: &StreamLayout, audio_tracks: usize) -> Result<Self, TsError> {
        let (codec, video_type) = match layout.video.codec {
            VideoCodec::H264 => (NalCodec::H264, STREAM_TYPE_H264),
            VideoCodec::Hevc => (NalCodec::Hevc, STREAM_TYPE_HEVC),
            VideoCodec::Av1 | VideoCodec::Vp8 | VideoCodec::Vp9 => {
                return Err(TsError::Unsupported)
            }
        };
        let annex_b =
            AnnexB::new(codec, &layout.video.decoder_config, true).map_err(|_| TsError::Invalid)?;
        let audio = layout
            .audio
            .iter()
            .take(audio_tracks)
            .map(|track| Adts::from_config(&track.decoder_config))
            .collect::<Result<Vec<_>, _>>()?;
        let pid = |pid| Pid { pid, continuity: 0 };
        let audio_pids = (VIDEO_PID + 1..).take(audio.len()).map(pid).collect();
        Ok(Self {
            video_type,
            annex_b,
            audio,
            pat: pid(PAT_PID),
            pmt: pid(PMT_PID),
            video_pid: pid(VIDEO_PID),
            audio_pids,
            base: None,
            tables_at: 0,
            unit: Vec::new(),
            pes: Vec::new(),
        })
    }

    /// Append `packet` to `out` as whole transport packets. Packets
    /// before the first video keyframe, and tracks that are not carried,
    /// add nothing.
    pub(crate) fn write(
        &mut self,
        packet: &StreamPacket,
        out: &mut Vec<u8>,
    ) -> Result<(), TsError> {
        let dts = ticks(packet.packet.dts)?;
        let base = match self.base {
            Some(base) => base,
            None if packet.is_video_keyframe() => *self.base.insert(dts),
            None => return Ok(()),
        };
        let dts = dts - base + START;
        let pts = ticks(packet.packet.pts)? - base + START;
        match packet.track {
            Track::Video => self.write_video(&packet.packet, pts, dts, out),
            Track::Audio(track) => self.write_audio(usize::from(track), &packet.packet, pts, out),
        }
    }

    fn write_video(
        &mut self,
        packet: &EncodedPacket,
        pts: i64,
        dts: i64,
        out: &mut Vec<u8>,
    ) -> Result<(), TsError> {
        self.unit.clear();
        self.annex_b
            .write(
                packet.framing,
                &packet.data,
                packet.is_keyframe,
                &mut self.unit,
            )
            .map_err(|_| TsError::Invalid)?;
        if packet.is_keyframe || dts - self.tables_at >= PSI_INTERVAL {
            self.write_tables(out);
            self.tables_at = dts;
        }
        // A video PES may leave its length open (2.4.3.7).
        pes_header(&mut self.pes, STREAM_ID_VIDEO, 0, pts, dts);
        self.pes.extend_from_slice(&self.unit);
        write_pes(
            &mut self.video_pid,
            &self.pes,
            Some(dts - PCR_LEAD),
            packet.is_keyframe,
            out,
        );
        Ok(())
    }

    fn write_audio(
        &mut self,
        track: usize,
        packet: &EncodedPacket,
        pts: i64,
        out: &mut Vec<u8>,
    ) -> Result<(), TsError> {
        let (Some(adts), Some(pid)) = (self.audio.get(track), self.audio_pids.get_mut(track))
        else {
            return Ok(());
        };
        // Older than the stream's start: no receiver could place it.
        if pts < 0 {
            return Ok(());
        }
        let header = adts.header(packet.data.len())?;
        let id = STREAM_ID_AUDIO + u8::try_from(track).unwrap_or(0) % 32;
        let len = ADTS_HEADER + packet.data.len();
        pes_header(&mut self.pes, id, len, pts, pts);
        self.pes.extend_from_slice(&header);
        self.pes.extend_from_slice(&packet.data);
        write_pes(pid, &self.pes, None, true, out);
        Ok(())
    }

    /// The PAT and the PMT, one transport packet each.
    fn write_tables(&mut self, out: &mut Vec<u8>) {
        let mut body = Vec::with_capacity(TS_PACKET);
        body.extend_from_slice(&PROGRAM.to_be_bytes());
        body.extend_from_slice(&(0xE000 | PMT_PID).to_be_bytes());
        write_section(&mut self.pat, 0, &body, out);

        body.clear();
        body.extend_from_slice(&(0xE000 | VIDEO_PID).to_be_bytes());
        body.extend_from_slice(&[0xF0, 0]); // no program descriptors
        let mut stream = |kind: u8, pid: u16| {
            body.push(kind);
            body.extend_from_slice(&(0xE000 | pid).to_be_bytes());
            body.extend_from_slice(&[0xF0, 0]);
        };
        stream(self.video_type, VIDEO_PID);
        for pid in &self.audio_pids {
            stream(STREAM_TYPE_AAC_ADTS, pid.pid);
        }
        write_section(&mut self.pmt, 2, &body, out);
    }
}

/// A PES header (2.4.3.6) in place of `pes`, for `len` bytes of payload;
/// 0 leaves the length open.
fn pes_header(pes: &mut Vec<u8>, stream_id: u8, len: usize, pts: i64, dts: i64) {
    let both = pts != dts;
    let (stamps, flags) = if both { (10, 0xC0) } else { (5, 0x80) };
    let length = match len {
        0 => 0,
        len => u16::try_from(3 + usize::from(stamps) + len).unwrap_or(0),
    };
    pes.clear();
    pes.extend_from_slice(&[0, 0, 1, stream_id]);
    pes.extend_from_slice(&length.to_be_bytes());
    // Data aligned: the payload starts with an access unit.
    pes.extend_from_slice(&[0x84, flags, stamps]);
    if both {
        pes_stamp(pes, 3, wrapped(pts));
        pes_stamp(pes, 1, wrapped(dts));
    } else {
        pes_stamp(pes, 2, wrapped(pts));
    }
}

/// A 33-bit time in the 5 bytes of a PES header.
fn pes_stamp(pes: &mut Vec<u8>, prefix: u8, stamp: u64) {
    let byte = |shift: u32| u8::try_from((stamp >> shift) & 0xFF).unwrap_or(0);
    pes.extend_from_slice(&[
        (prefix << 4) | ((byte(30) & 7) << 1) | 1,
        byte(22),
        (byte(15) << 1) | 1,
        byte(7),
        (byte(0) << 1) | 1,
    ]);
}

/// Split `pes` into transport packets of `pid`. The first one says
/// whether a decoder can start there (`random_access`) and carries the
/// clock reference, if any; the last one is stuffed to its full size.
fn write_pes(
    pid: &mut Pid,
    pes: &[u8],
    clock: Option<i64>,
    random_access: bool,
    out: &mut Vec<u8>,
) {
    let mut field = Vec::with_capacity(8);
    if random_access || clock.is_some() {
        field.push((u8::from(random_access) << 6) | (u8::from(clock.is_some()) << 4));
    }
    if let Some(clock) = clock {
        // 33 bits of base, 6 reserved, 9 of extension (always 0).
        let value = (wrapped(clock) << 15) | (0x3F << 9);
        field.extend_from_slice(&value.to_be_bytes()[2..]);
    }
    let mut rest = pes;
    let mut start = true;
    while !rest.is_empty() {
        let mut adaptation = !field.is_empty();
        let used = if adaptation { 1 + field.len() } else { 0 };
        let room = TS_PACKET - 4 - used;
        let mut stuffing = room.saturating_sub(rest.len());
        if stuffing > 0 && !adaptation {
            // The length byte takes the first place, the flags the next.
            adaptation = true;
            stuffing -= 1;
            if stuffing > 0 {
                field.push(0);
                stuffing -= 1;
            }
        }
        out.push(0x47);
        out.extend_from_slice(&(pid.pid | (u16::from(start) << 14)).to_be_bytes());
        out.push(if adaptation { 0x30 } else { 0x10 } | pid.next());
        if adaptation {
            out.push(u8::try_from(field.len() + stuffing).unwrap_or(0));
            out.extend_from_slice(&field);
            out.resize(out.len() + stuffing, 0xFF);
        }
        let (payload, after) = rest.split_at(room.min(rest.len()));
        out.extend_from_slice(payload);
        rest = after;
        field.clear();
        start = false;
    }
}

/// One table section (2.4.4) in a transport packet of its own. `body`
/// always fits: it lists one program or a handful of streams.
fn write_section(pid: &mut Pid, table: u8, body: &[u8], out: &mut Vec<u8>) {
    let mut section = Vec::with_capacity(body.len() + 12);
    section.push(table);
    // 5 bytes of header after the length, the body, the CRC.
    let length = u16::try_from(5 + body.len() + 4).unwrap_or(0);
    section.extend_from_slice(&(0xB000 | length).to_be_bytes());
    section.extend_from_slice(&PROGRAM.to_be_bytes());
    section.extend_from_slice(&[0xC1, 0, 0]); // version 0, current, 1 of 1
    section.extend_from_slice(body);
    let crc = crc32(&section);
    section.extend_from_slice(&crc.to_be_bytes());

    let start = out.len();
    out.push(0x47);
    out.extend_from_slice(&(pid.pid | 0x4000).to_be_bytes());
    out.push(0x10 | pid.next());
    out.push(0); // the section starts right after this byte
    out.extend_from_slice(&section);
    out.resize(start + TS_PACKET, 0xFF);
}

/// The CRC of ISO/IEC 13818-1, annex A.
fn crc32(data: &[u8]) -> u32 {
    data.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ (u32::from(*byte) << 24), |crc, _| {
            if crc & 0x8000_0000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x04C1_1DB7
            }
        })
    })
}

#[cfg(test)]
mod tests;
