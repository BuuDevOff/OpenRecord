//! The audio tracks of a fragmented MP4, classic MP4 or QuickTime file,
//! for the stem export: what each one is and where its packets lie.
//!
//! Reads the top-level boxes through seeks, the `moov` and every `moof`
//! whole (never the `mdat`): sample tables of a classic file (`stts`,
//! `stsz`, `stsc`, `stco` or `co64`), track fragments of a fragmented one
//! (`tfhd`, `tfdt`, `trun`, with `trex` defaults). A track's start on the
//! movie's timeline comes from its edit list (leading empty edits, then
//! the media time of the first edit) and the decoding time of its first
//! sample. A fragment whose decoding time is later than the end of the
//! one before leaves a gap, kept as silence.
//!
//! The sound descriptions read are the MP4 `AudioSampleEntry` and the
//! QuickTime ones of version 1 and 2 that the classic writer makes
//! (ADR-0070), as the `mp4a` entry holds them; the AAC
//! `AudioSpecificConfig` comes from its `esds`. Other entries are named by
//! their type and refused by the decoders.

use std::io::{self, Read, Seek, SeekFrom};

use openrecord_application::ports::remux::stems::{StemCodec, StemError};

use super::{rescale, AudioTrack, Gap, Packet};

/// Largest `moov` read.
const MAX_MOVIE_BOX: u64 = 64 << 20;
/// Largest `moof` read.
const MAX_FRAGMENT_BOX: u64 = 16 << 20;
/// A fragment late by more than one second over this (10 ms) leaves a
/// gap; less is a rounded time.
const GAPS_PER_SECOND: u64 = 100;

/// A box inside a buffer: its type and its payload.
struct Child<'a> {
    kind: [u8; 4],
    payload: &'a [u8],
}

fn malformed() -> StemError {
    StemError::NotFinished
}

fn u16_at(data: &[u8], at: usize) -> Result<u16, StemError> {
    data.get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(malformed)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, StemError> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(malformed)
}

fn u64_at(data: &[u8], at: usize) -> Result<u64, StemError> {
    data.get(at..at + 8)
        .and_then(|b| b.try_into().ok())
        .map(u64::from_be_bytes)
        .ok_or_else(malformed)
}

/// The boxes of `data`, in order.
fn children(data: &[u8]) -> Result<Vec<Child<'_>>, StemError> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let size = u32_at(data, at)?;
        let kind: [u8; 4] = data
            .get(at + 4..at + 8)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(malformed)?;
        let (size, header) = match size {
            0 => ((data.len() - at) as u64, 8),
            1 => (u64_at(data, at + 8)?, 16),
            size => (u64::from(size), 8),
        };
        let size = usize::try_from(size).map_err(|_| malformed())?;
        let end = at.checked_add(size).ok_or_else(malformed)?;
        if size < header || end > data.len() {
            return Err(malformed());
        }
        found.push(Child {
            kind,
            payload: &data[at + header..end],
        });
        at = end;
    }
    Ok(found)
}

fn child(data: &[u8], kind: [u8; 4]) -> Result<Option<&[u8]>, StemError> {
    Ok(children(data)?
        .into_iter()
        .find(|found| found.kind == kind)
        .map(|found| found.payload))
}

fn need(data: &[u8], kind: [u8; 4]) -> Result<&[u8], StemError> {
    child(data, kind)?.ok_or(StemError::SourceUnsupported)
}

/// One `trak` as read from the `moov`.
struct Trak {
    id: u32,
    timescale: u32,
    /// Movie ticks of leading empty edits.
    empty_edits: u64,
    /// Track ticks where presentation starts in the media.
    media_time: i64,
    /// Decoding time of the first sample, in track ticks.
    first_dts: Option<u64>,
    /// `trex` defaults: duration, size.
    default_duration: u32,
    default_size: u32,
    track: AudioTrack,
    /// Track ticks from the first sample to the end of the last one read:
    /// every sample's, and the gaps between fragments.
    ticks: u64,
    /// Each gap: the packet after it and the ticks it lies between.
    gaps: Vec<(usize, u64, u64)>,
    /// Ticks the packet before lasts.
    packet_ticks: Option<u32>,
}

impl Trak {
    /// Count `packets` more packets from `first` on, each said to last
    /// `duration` ticks. One that lasts over a second longer than the one
    /// before it is followed by time the track leaves out: its duration
    /// reaches to the next packet.
    fn last(&mut self, first: usize, packets: u32, duration: u32) {
        if let Some(own) = self.packet_ticks {
            if self.timescale > 0 && duration.saturating_sub(own) > self.timescale {
                for index in 0..packets as usize {
                    let from = self.ticks.saturating_add(u64::from(own));
                    self.ticks = self.ticks.saturating_add(u64::from(duration));
                    self.gaps.push((first + index + 1, from, self.ticks));
                }
                return;
            }
        }
        self.packet_ticks = Some(duration);
        self.ticks = self
            .ticks
            .saturating_add(u64::from(packets) * u64::from(duration));
    }
}

/// A descriptor header in an `esds` (ISO/IEC 14496-1 §8.3.3): its tag,
/// where its body starts and its length.
fn descriptor(data: &[u8], at: usize) -> Result<(u8, usize, usize), StemError> {
    let tag = *data.get(at).ok_or_else(malformed)?;
    let mut size = 0_usize;
    let mut pos = at + 1;
    for _ in 0..4 {
        let byte = *data.get(pos).ok_or_else(malformed)?;
        size = (size << 7) | usize::from(byte & 0x7F);
        pos += 1;
        if byte & 0x80 == 0 {
            return Ok((tag, pos, size));
        }
    }
    Err(malformed())
}

/// The `DecoderSpecificInfo` of an `esds` payload (version and flags
/// first): the AAC `AudioSpecificConfig`.
fn esds_config(esds: &[u8]) -> Result<Vec<u8>, StemError> {
    let unsupported = || StemError::SourceUnsupported;
    let (tag, body, _) = descriptor(esds, 4)?;
    if tag != 0x03 {
        return Err(unsupported());
    }
    let flags = *esds.get(body + 2).ok_or_else(malformed)?;
    let mut at = body + 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*esds.get(at).ok_or_else(malformed)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let (tag, config, _) = descriptor(esds, at)?;
    if tag != 0x04 {
        return Err(unsupported());
    }
    let (tag, info, len) = descriptor(esds, config + 13)?;
    if tag != 0x05 {
        return Err(unsupported());
    }
    esds.get(info..info + len)
        .map(<[u8]>::to_vec)
        .ok_or_else(malformed)
}

/// The codec, channels and rate of the first sample description of
/// `stsd`.
fn sample_entry(stsd: &[u8]) -> Result<(StemCodec, u16, u32), StemError> {
    let entries = children(stsd.get(8..).ok_or_else(malformed)?)?;
    let entry = entries.first().ok_or(StemError::SourceUnsupported)?;
    let body = entry.payload;
    let version = u16_at(body, 8)?;
    let mut channels = u16_at(body, 16)?;
    let mut rate = u32_at(body, 24)? >> 16;
    let rest = match version {
        0 => 28,
        1 => 44,
        2 => {
            let bits = u64_at(body, 32)?;
            let exact = f64::from_bits(bits);
            if !(1.0..=f64::from(u32::MAX)).contains(&exact) {
                return Err(StemError::SourceUnsupported);
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                rate = exact.round() as u32;
            }
            channels =
                u16::try_from(u32_at(body, 40)?).map_err(|_| StemError::SourceUnsupported)?;
            64
        }
        _ => return Err(StemError::SourceUnsupported),
    };
    let codec = match &entry.kind {
        b"mp4a" => {
            let boxes = body.get(rest..).ok_or_else(malformed)?;
            let esds = match child(boxes, *b"esds")? {
                Some(esds) => esds,
                None => need(need(boxes, *b"wave")?, *b"esds")?,
            };
            StemCodec::Aac {
                config: esds_config(esds)?,
            }
        }
        b"fLaC" => StemCodec::Flac,
        b"Opus" => StemCodec::Opus,
        other => StemCodec::Other(String::from_utf8_lossy(other).trim().to_owned()),
    };
    Ok((codec, channels, rate))
}

/// The track's label: the `udta`/`name` box FFmpeg and the writers here
/// keep a title in, else the handler name.
fn label(trak: &[u8], hdlr: &[u8]) -> Result<String, StemError> {
    if let Some(udta) = child(trak, *b"udta")? {
        if let Some(name) = child(udta, *b"name")? {
            let name = String::from_utf8_lossy(name);
            let name = name.trim_end_matches('\0').trim();
            if !name.is_empty() {
                return Ok(name.to_owned());
            }
        }
    }
    let raw = hdlr.get(24..).unwrap_or_default();
    let name = if hdlr.get(4..8) == Some(b"mhlr") {
        // QuickTime: a Pascal string.
        let len = usize::from(*raw.first().unwrap_or(&0));
        raw.get(1..=len).unwrap_or_default()
    } else {
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        &raw[..end]
    };
    Ok(String::from_utf8_lossy(name).trim().to_owned())
}

/// The edit list: movie ticks of the leading empty edits and the media
/// time of the first edit that is not empty (0 without one).
fn edits(trak: &[u8]) -> Result<(u64, i64), StemError> {
    let Some(edts) = child(trak, *b"edts")? else {
        return Ok((0, 0));
    };
    let Some(elst) = child(edts, *b"elst")? else {
        return Ok((0, 0));
    };
    let long = *elst.first().ok_or_else(malformed)? == 1;
    let mut empty = 0_u64;
    for index in 0..u32_at(elst, 4)? as usize {
        let (duration, media_time) = if long {
            let at = 8 + index * 20;
            (u64_at(elst, at)?, u64_at(elst, at + 8)?.cast_signed())
        } else {
            let at = 8 + index * 12;
            (
                u64::from(u32_at(elst, at)?),
                i64::from(u32_at(elst, at + 4)?.cast_signed()),
            )
        };
        if media_time == -1 {
            empty = empty.saturating_add(duration);
        } else {
            return Ok((empty, media_time));
        }
    }
    Ok((empty, 0))
}

/// Take `count` packets of `size` bytes each, a size the file gives once
/// for all of them, out of `bytes_left`: the bytes of the file no such
/// packet was given yet. A count costs four bytes to write whatever it
/// is, so one the file cannot hold is refused before a packet is kept.
fn take_packets(bytes_left: &mut u64, count: u32, size: u32) -> Result<(), StemError> {
    if size == 0 && count > 0 {
        return Err(malformed());
    }
    *bytes_left = bytes_left
        .checked_sub(u64::from(count) * u64::from(size))
        .ok_or_else(malformed)?;
    Ok(())
}

/// The packets of a classic file's sample tables, and their ticks.
fn sample_tables(stbl: &[u8], track: &mut Trak, bytes_left: &mut u64) -> Result<(), StemError> {
    let stsz = need(stbl, *b"stsz")?;
    let constant = u32_at(stsz, 4)?;
    let samples = u32_at(stsz, 8)?;
    let count = samples as usize;
    if count == 0 {
        return Ok(());
    }
    if constant != 0 {
        take_packets(bytes_left, samples, constant)?;
    } else if (stsz.len() - 12) / 4 < count {
        return Err(malformed());
    }
    let size_of = |index: usize| -> Result<u32, StemError> {
        if constant == 0 {
            u32_at(stsz, 12 + index * 4)
        } else {
            Ok(constant)
        }
    };
    let stts = need(stbl, *b"stts")?;
    let mut covered = 0_u64;
    for run in 0..u32_at(stts, 4)? as usize {
        let samples = u32_at(stts, 8 + run * 8)?;
        let delta = u32_at(stts, 12 + run * 8)?;
        let first = usize::try_from(covered).map_err(|_| malformed())?;
        covered += u64::from(samples);
        // Before the packets are listed: a table of made-up counts must
        // not list as many gaps.
        if covered > count as u64 {
            return Err(malformed());
        }
        track.last(first, samples, delta);
    }
    if covered != count as u64 {
        return Err(malformed());
    }
    let offsets: Vec<u64> = if let Some(co64) = child(stbl, *b"co64")? {
        (0..u32_at(co64, 4)? as usize)
            .map(|i| u64_at(co64, 8 + i * 8))
            .collect::<Result<_, _>>()?
    } else {
        let stco = need(stbl, *b"stco")?;
        (0..u32_at(stco, 4)? as usize)
            .map(|i| u32_at(stco, 8 + i * 4).map(u64::from))
            .collect::<Result<_, _>>()?
    };
    let chunk_table = need(stbl, *b"stsc")?;
    let runs: Vec<(u32, u32)> = (0..u32_at(chunk_table, 4)? as usize)
        .map(|i| {
            Ok((
                u32_at(chunk_table, 8 + i * 12)?,
                u32_at(chunk_table, 12 + i * 12)?,
            ))
        })
        .collect::<Result<_, StemError>>()?;
    let packets = &mut track.track.packets;
    packets.reserve(count);
    for (chunk, &offset) in offsets.iter().enumerate() {
        let number = u32::try_from(chunk + 1).map_err(|_| malformed())?;
        let per_chunk = runs
            .iter()
            .rev()
            .find(|(first, _)| *first <= number)
            .ok_or_else(malformed)?
            .1;
        let mut at = offset;
        for _ in 0..per_chunk {
            if packets.len() == count {
                return Err(malformed());
            }
            let size = size_of(packets.len())?;
            packets.push(Packet { offset: at, size });
            at = at.checked_add(u64::from(size)).ok_or_else(malformed)?;
        }
    }
    if packets.len() != count {
        return Err(malformed());
    }
    track.first_dts = Some(0);
    Ok(())
}

/// The packets of one `traf`, which starts at `moof_at` in the file.
fn track_fragment(
    moof_at: u64,
    traf: &[u8],
    tracks: &mut [Trak],
    bytes_left: &mut u64,
) -> Result<(), StemError> {
    let tfhd = need(traf, *b"tfhd")?;
    let flags = u32_at(tfhd, 0)? & 0x00FF_FFFF;
    let id = u32_at(tfhd, 4)?;
    let Some(track) = tracks.iter_mut().find(|track| track.id == id) else {
        // Not an audio track.
        return Ok(());
    };
    let mut at = 8;
    let mut base = moof_at;
    if flags & 0x1 != 0 {
        base = u64_at(tfhd, at)?;
        at += 8;
    }
    if flags & 0x2 != 0 {
        at += 4;
    }
    let mut default_duration = track.default_duration;
    if flags & 0x8 != 0 {
        default_duration = u32_at(tfhd, at)?;
        at += 4;
    }
    let mut default_size = track.default_size;
    if flags & 0x10 != 0 {
        default_size = u32_at(tfhd, at)?;
    }
    if let Some(tfdt) = child(traf, *b"tfdt")? {
        let time = if tfdt.first() == Some(&1) {
            u64_at(tfdt, 4)?
        } else {
            u64::from(u32_at(tfdt, 4)?)
        };
        let first = *track.first_dts.get_or_insert(time);
        let at = time.saturating_sub(first);
        let late = at.saturating_sub(track.ticks);
        if late.saturating_mul(GAPS_PER_SECOND) > u64::from(track.timescale) {
            let after = track.track.packets.len();
            track.gaps.push((after, track.ticks, at));
            track.ticks = at;
        }
    } else {
        track.first_dts.get_or_insert(track.ticks);
    }
    for run in children(traf)? {
        if &run.kind != b"trun" {
            continue;
        }
        let trun = run.payload;
        let run_flags = u32_at(trun, 0)? & 0x00FF_FFFF;
        let count = u32_at(trun, 4)?;
        if run_flags & 0x200 == 0 {
            take_packets(bytes_left, count, default_size)?;
        }
        let mut pos = 8;
        let mut data_at = base;
        if run_flags & 0x1 != 0 {
            let offset = i64::from(u32_at(trun, pos)?.cast_signed());
            data_at = base.checked_add_signed(offset).ok_or_else(malformed)?;
            pos += 4;
        }
        if run_flags & 0x4 != 0 {
            pos += 4;
        }
        for _ in 0..count {
            let duration = if run_flags & 0x100 != 0 {
                pos += 4;
                u32_at(trun, pos - 4)?
            } else {
                default_duration
            };
            let size = if run_flags & 0x200 != 0 {
                pos += 4;
                u32_at(trun, pos - 4)?
            } else {
                default_size
            };
            if run_flags & 0x400 != 0 {
                pos += 4;
            }
            if run_flags & 0x800 != 0 {
                pos += 4;
            }
            track.track.packets.push(Packet {
                offset: data_at,
                size,
            });
            data_at = data_at.checked_add(u64::from(size)).ok_or_else(malformed)?;
            let index = track.track.packets.len() - 1;
            track.last(index, 1, duration);
        }
    }
    Ok(())
}

/// The audio `trak`s of a `moov`, with their `trex` defaults.
fn movie(moov: &[u8], bytes_left: &mut u64) -> Result<(u32, Vec<Trak>), StemError> {
    let header = need(moov, *b"mvhd")?;
    let movie_scale = u32_at(header, if header.first() == Some(&1) { 20 } else { 12 })?;
    let mut tracks = Vec::new();
    for found in children(moov)? {
        if &found.kind != b"trak" {
            continue;
        }
        let trak_box = found.payload;
        let tkhd = need(trak_box, *b"tkhd")?;
        let id = u32_at(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 })?;
        let mdia = need(trak_box, *b"mdia")?;
        let hdlr = need(mdia, *b"hdlr")?;
        if hdlr.get(8..12) != Some(b"soun") {
            continue;
        }
        let media_header = need(mdia, *b"mdhd")?;
        let timescale = u32_at(
            media_header,
            if media_header.first() == Some(&1) {
                20
            } else {
                12
            },
        )?;
        let stbl = need(need(mdia, *b"minf")?, *b"stbl")?;
        let (codec, channels, sample_rate) = sample_entry(need(stbl, *b"stsd")?)?;
        let (empty_edits, media_time) = edits(trak_box)?;
        let mut track = Trak {
            id,
            timescale,
            empty_edits,
            media_time,
            first_dts: None,
            default_duration: 0,
            default_size: 0,
            track: AudioTrack {
                label: label(trak_box, hdlr)?,
                codec,
                sample_rate,
                channels,
                packets: Vec::new(),
                gaps: Vec::new(),
                media_frames: 0,
                start: 0,
            },
            ticks: 0,
            gaps: Vec::new(),
            packet_ticks: None,
        };
        sample_tables(stbl, &mut track, bytes_left)?;
        tracks.push(track);
    }
    if let Some(mvex) = child(moov, *b"mvex")? {
        for found in children(mvex)? {
            if &found.kind != b"trex" {
                continue;
            }
            let id = u32_at(found.payload, 4)?;
            if let Some(track) = tracks.iter_mut().find(|track| track.id == id) {
                track.default_duration = u32_at(found.payload, 12)?;
                track.default_size = u32_at(found.payload, 16)?;
            }
        }
    }
    Ok((movie_scale, tracks))
}

fn read_error(error: &io::Error) -> StemError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        StemError::NotFinished
    } else {
        StemError::Unreadable
    }
}

/// Read `len` bytes at `at`.
fn read_at<R: Read + Seek>(input: &mut R, at: u64, len: u64) -> Result<Vec<u8>, StemError> {
    input
        .seek(SeekFrom::Start(at))
        .map_err(|error| read_error(&error))?;
    let len = usize::try_from(len).map_err(|_| StemError::SourceUnsupported)?;
    let mut data = vec![0; len];
    input
        .read_exact(&mut data)
        .map_err(|error| read_error(&error))?;
    Ok(data)
}

/// The audio tracks of the MP4 or QuickTime file `input`, `file_len`
/// bytes long.
pub(super) fn audio_tracks<R: Read + Seek>(
    input: &mut R,
    file_len: u64,
) -> Result<Vec<AudioTrack>, StemError> {
    let mut at = 0_u64;
    let mut found: Option<(u32, Vec<Trak>)> = None;
    let mut first = true;
    let mut bytes_left = file_len;
    while at < file_len {
        if file_len - at < 8 {
            return Err(StemError::NotFinished);
        }
        let header = read_at(input, at, 8)?;
        let kind: [u8; 4] = header[4..8].try_into().map_err(|_| malformed())?;
        if first
            && !matches!(
                &kind,
                b"ftyp" | b"moov" | b"styp" | b"free" | b"skip" | b"wide"
            )
        {
            return Err(StemError::SourceUnsupported);
        }
        first = false;
        let (size, header_len) = match u32_at(&header, 0)? {
            0 => (file_len - at, 8),
            1 => (u64_at(&read_at(input, at + 8, 8)?, 0)?, 16),
            size => (u64::from(size), 8),
        };
        if size < header_len {
            return Err(malformed());
        }
        let end = at.checked_add(size).ok_or_else(malformed)?;
        if end > file_len {
            return Err(StemError::NotFinished);
        }
        match &kind {
            b"moov" => {
                if size > MAX_MOVIE_BOX {
                    return Err(StemError::SourceUnsupported);
                }
                // The tracks of an earlier one are not kept.
                bytes_left = file_len;
                let moov = read_at(input, at + header_len, size - header_len)?;
                found = Some(movie(&moov, &mut bytes_left)?);
            }
            b"moof" => {
                if size > MAX_FRAGMENT_BOX {
                    return Err(StemError::SourceUnsupported);
                }
                let Some((_, tracks)) = found.as_mut() else {
                    return Err(StemError::SourceUnsupported);
                };
                let moof = read_at(input, at + header_len, size - header_len)?;
                for traf in children(&moof)? {
                    if &traf.kind == b"traf" {
                        track_fragment(at, traf.payload, tracks, &mut bytes_left)?;
                    }
                }
            }
            _ => {}
        }
        at = end;
    }
    let (movie_scale, tracks) = found.ok_or(StemError::SourceUnsupported)?;
    tracks
        .into_iter()
        .map(|trak| {
            let Trak {
                timescale,
                empty_edits,
                media_time,
                first_dts,
                mut track,
                ticks,
                gaps,
                ..
            } = trak;
            if timescale == 0 || movie_scale == 0 || track.sample_rate == 0 {
                return Err(StemError::SourceUnsupported);
            }
            for packet in &track.packets {
                if packet.offset.saturating_add(u64::from(packet.size)) > file_len {
                    return Err(StemError::NotFinished);
                }
            }
            let rate = i128::from(track.sample_rate);
            let frames = |ticks: u64| {
                u64::try_from(rescale(i128::from(ticks), i128::from(timescale), rate)).unwrap_or(0)
            };
            track.media_frames = frames(ticks);
            track.gaps = gaps
                .into_iter()
                .map(|(packet, from, to)| Gap {
                    packet,
                    from: frames(from),
                    to: frames(to),
                })
                .collect();
            let first = i128::from(first_dts.unwrap_or(0)) - i128::from(media_time);
            let start = rescale(i128::from(empty_edits), i128::from(movie_scale), rate)
                + rescale(first, i128::from(timescale), rate);
            track.start = i64::try_from(start).map_err(|_| StemError::SourceUnsupported)?;
            Ok(track)
        })
        .collect()
}
