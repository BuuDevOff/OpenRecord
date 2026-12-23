//! A small MP4 reader for tests: the tracks of `moov` and their samples,
//! from the sample tables of a classic MP4 or MOV file (`stts`, `ctts`,
//! `stss`, `stsc`, `stsz`, `stco` or `co64`) and from every `moof`/`mdat`
//! pair of a fragmented one, so a test can check a file the muxer wrote
//! without ffprobe.
//!
//! It reads what `openrecord-muxing` writes (ISO/IEC 14496-12 boxes,
//! `tfhd` default-base-is-moof or explicit base offsets, the QuickTime
//! sound description of ADR-0070) and is not a general demuxer.

use std::fmt::Write as _;

/// One track of the movie.
#[derive(Debug, Clone, Default)]
pub struct Track {
    /// `tkhd` track ID.
    pub id: u32,
    /// `tkhd` flags (enabled 0x1, in movie 0x2, in preview 0x4).
    pub flags: u32,
    /// `tkhd` alternate group.
    pub alternate_group: u16,
    /// `hdlr` handler type: `vide` or `soun`.
    pub handler: [u8; 4],
    /// `hdlr` name, without the terminating NUL.
    pub name: String,
    /// `mdhd` timescale.
    pub timescale: u32,
    /// `mdhd` language, three letters.
    pub language: String,
    /// `media_time` of the first `elst` entry, when there is an edit list.
    pub edit_media_time: Option<i64>,
    /// Every `elst` entry: duration in the movie timescale, media time
    /// (-1 for an empty edit).
    pub edits: Vec<(u64, i64)>,
    /// `tkhd` duration, in the movie timescale.
    pub duration: u64,
    /// `mdhd` duration, in the track timescale.
    pub media_duration: u64,
    /// `hdlr` component type: `mhlr` in QuickTime files, zero in MP4.
    pub handler_component: [u8; 4],
    /// Sound description version of an audio entry (1 in QuickTime files).
    pub sound_version: u16,
    /// The chunk offset box of a classic file: `stco` or `co64`.
    pub chunk_offset_box: Option<[u8; 4]>,
    /// Chunk offsets of a classic file.
    pub chunk_offsets: Vec<u64>,
    /// Sample entry type: `av01`, `avc1`, `mp4a`.
    pub entry: [u8; 4],
    /// Audio channel count of the sample entry.
    pub channels: u16,
    /// Audio sample rate of the sample entry.
    pub sample_rate: u32,
    /// `av1C` or `avcC` record, the AAC `AudioSpecificConfig` of the
    /// `esds`, or the `dOps` of Opus.
    pub codec_config: Vec<u8>,
    /// Every sample of every fragment, in order.
    pub samples: Vec<Sample>,
}

/// One sample of a fragment.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Decoding time in the track timescale.
    pub decode_time: u64,
    /// Duration in the track timescale.
    pub duration: u32,
    /// Composition offset.
    pub composition_offset: i64,
    /// Whether the sample flags mark a sync sample.
    pub sync: bool,
    /// Payload.
    pub data: Vec<u8>,
}

/// The tracks of a file and its fragment count.
#[derive(Debug, Clone, Default)]
pub struct Movie {
    /// `mvhd` timescale.
    pub timescale: u32,
    /// Tracks in `moov` order.
    pub tracks: Vec<Track>,
    /// Number of `moof` boxes.
    pub fragments: usize,
    /// `ftyp` major brand.
    pub major_brand: [u8; 4],
    /// `ftyp` compatible brands.
    pub compatible_brands: Vec<[u8; 4]>,
    /// Top-level box types, in file order.
    pub layout: Vec<[u8; 4]>,
    /// `mvhd` duration, in the movie timescale.
    pub duration: u64,
}

impl Movie {
    /// The track with `id`.
    #[must_use]
    pub fn track(&self, id: u32) -> Option<&Track> {
        self.tracks.iter().find(|track| track.id == id)
    }

    /// Tracks with the `soun` handler.
    pub fn audio(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(|track| &track.handler == b"soun")
    }
}

type Result<T> = std::result::Result<T, String>;

fn be_u16(data: &[u8], at: usize) -> Result<u16> {
    data.get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("truncated at {at}"))
}

fn be_u32(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("truncated at {at}"))
}

fn be_u64(data: &[u8], at: usize) -> Result<u64> {
    Ok((u64::from(be_u32(data, at)?) << 32) | u64::from(be_u32(data, at + 4)?))
}

/// A box: its type, where it starts, its body.
type Child<'a> = ([u8; 4], usize, &'a [u8]);

/// Boxes in `data`.
fn boxes(data: &[u8]) -> Result<Vec<Child<'_>>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let mut size = be_u32(data, at)? as usize;
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().map_err(|_| "box type")?;
        let mut header = 8;
        if size == 1 {
            size = usize::try_from(be_u64(data, at + 8)?).map_err(|_| "box size")?;
            header = 16;
        } else if size == 0 {
            size = data.len() - at;
        }
        if size < header || at + size > data.len() {
            return Err(format!(
                "box {} at {at} overruns its parent",
                String::from_utf8_lossy(&kind)
            ));
        }
        out.push((kind, at, &data[at + header..at + size]));
        at += size;
    }
    Ok(out)
}

fn child(body: &[u8], kind: [u8; 4]) -> Result<Option<&[u8]>> {
    Ok(boxes(body)?
        .into_iter()
        .find(|(found, _, _)| *found == kind)
        .map(|(_, _, body)| body))
}

fn need(body: &[u8], kind: [u8; 4]) -> Result<&[u8]> {
    child(body, kind)?.ok_or_else(|| format!("no {} box", String::from_utf8_lossy(&kind)))
}

/// Read a descriptor header (tag, expandable size) at `at`.
fn descriptor(data: &[u8], at: usize) -> Result<(u8, usize, usize)> {
    let tag = *data.get(at).ok_or("truncated descriptor")?;
    let mut size = 0_usize;
    let mut pos = at + 1;
    loop {
        let byte = *data.get(pos).ok_or("truncated descriptor size")?;
        size = (size << 7) | usize::from(byte & 0x7F);
        pos += 1;
        if byte & 0x80 == 0 {
            break;
        }
    }
    Ok((tag, pos, size))
}

/// The `DecoderSpecificInfo` of an `esds` body (after version and flags).
fn esds_config(esds: &[u8]) -> Result<Vec<u8>> {
    let (tag, body, _) = descriptor(esds, 4)?;
    if tag != 0x03 {
        return Err("esds without ES_Descriptor".into());
    }
    let flags = *esds.get(body + 2).ok_or("truncated ES_Descriptor")?;
    let mut at = body + 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*esds.get(at).ok_or("truncated URL")?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let (tag, config, _) = descriptor(esds, at)?;
    if tag != 0x04 {
        return Err("ES_Descriptor without DecoderConfigDescriptor".into());
    }
    let (tag, info, len) = descriptor(esds, config + 13)?;
    if tag != 0x05 {
        return Err("DecoderConfigDescriptor without DecoderSpecificInfo".into());
    }
    esds.get(info..info + len)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| "truncated DecoderSpecificInfo".into())
}

fn read_trak(file: &[u8], body: &[u8]) -> Result<Track> {
    let mut found = Track::default();
    let tkhd = need(body, *b"tkhd")?;
    found.flags = be_u32(tkhd, 0)? & 0x00FF_FFFF;
    let (id_at, group_at) = if tkhd[0] == 1 { (20, 46) } else { (12, 34) };
    found.id = be_u32(tkhd, id_at)?;
    found.alternate_group = be_u16(tkhd, group_at)?;
    found.duration = if tkhd[0] == 1 {
        be_u64(tkhd, 28)?
    } else {
        u64::from(be_u32(tkhd, 20)?)
    };
    if let Some(edts) = child(body, *b"edts")? {
        let elst = need(edts, *b"elst")?;
        for index in 0..be_u32(elst, 4)? as usize {
            found.edits.push(if elst[0] == 1 {
                let at = 8 + index * 20;
                (
                    be_u64(elst, at)?,
                    i64::from_be_bytes(be_u64(elst, at + 8)?.to_be_bytes()),
                )
            } else {
                let at = 8 + index * 12;
                (
                    u64::from(be_u32(elst, at)?),
                    i64::from(i32::from_be_bytes(be_u32(elst, at + 4)?.to_be_bytes())),
                )
            });
        }
        found.edit_media_time = found.edits.first().map(|(_, media_time)| *media_time);
    }
    let mdia = need(body, *b"mdia")?;
    let mdhd = need(mdia, *b"mdhd")?;
    let (scale_at, language_at) = if mdhd[0] == 1 { (20, 32) } else { (12, 20) };
    found.timescale = be_u32(mdhd, scale_at)?;
    found.media_duration = if mdhd[0] == 1 {
        be_u64(mdhd, 24)?
    } else {
        u64::from(be_u32(mdhd, 16)?)
    };
    let packed = be_u16(mdhd, language_at)?;
    for shift in [10, 5, 0] {
        let letter = u8::try_from((packed >> shift) & 0x1F).unwrap_or(0) + 0x60;
        found.language.push(char::from(letter));
    }
    let hdlr = need(mdia, *b"hdlr")?;
    found.handler = hdlr
        .get(8..12)
        .and_then(|b| b.try_into().ok())
        .ok_or("truncated hdlr")?;
    found.handler_component = hdlr
        .get(4..8)
        .and_then(|b| b.try_into().ok())
        .ok_or("truncated hdlr")?;
    let name = hdlr.get(24..).unwrap_or_default();
    let name = if &found.handler_component == b"mhlr" {
        // QuickTime: a Pascal string.
        let len = usize::from(*name.first().unwrap_or(&0));
        name.get(1..=len).ok_or("truncated hdlr name")?
    } else {
        let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        &name[..end]
    };
    found.name = String::from_utf8_lossy(name).into_owned();
    let stbl = need(need(mdia, *b"minf")?, *b"stbl")?;
    let stsd = need(stbl, *b"stsd")?;
    let (entry, _, entry_body) = *boxes(stsd.get(8..).ok_or("truncated stsd")?)?
        .first()
        .ok_or("empty stsd")?;
    found.entry = entry;
    match &entry {
        b"mp4a" => {
            found.sound_version = be_u16(entry_body, 8)?;
            found.channels = be_u16(entry_body, 16)?;
            found.sample_rate = be_u32(entry_body, 24)? >> 16;
            // Version 1 (QuickTime) adds four fields and keeps the esds
            // in a wave box.
            let esds = if found.sound_version == 1 {
                need(need(&entry_body[44..], *b"wave")?, *b"esds")?
            } else {
                need(&entry_body[28..], *b"esds")?
            };
            found.codec_config = esds_config(esds)?;
        }
        b"Opus" => {
            found.channels = be_u16(entry_body, 16)?;
            found.sample_rate = be_u32(entry_body, 24)? >> 16;
            found.codec_config = need(&entry_body[28..], *b"dOps")?.to_vec();
        }
        b"av01" => {
            found.codec_config = need(&entry_body[78..], *b"av1C")?.to_vec();
        }
        b"avc1" => {
            found.codec_config = need(&entry_body[78..], *b"avcC")?.to_vec();
        }
        _ => {}
    }
    read_sample_tables(file, stbl, &mut found)?;
    Ok(found)
}

/// The entries of the table box `kind` of `stbl` (after version, flags
/// and entry count), and their count.
fn table(stbl: &[u8], kind: [u8; 4]) -> Result<Option<(&[u8], usize)>> {
    child(stbl, kind)?
        .map(|body| {
            Ok((
                body.get(8..).ok_or("truncated table")?,
                be_u32(body, 4)? as usize,
            ))
        })
        .transpose()
}

/// The samples of a classic file's sample tables. A fragmented file's
/// tables are empty.
#[allow(clippy::too_many_lines)]
fn read_sample_tables(file: &[u8], stbl: &[u8], track: &mut Track) -> Result<()> {
    let stsz = need(stbl, *b"stsz")?;
    let constant = be_u32(stsz, 4)?;
    let count = be_u32(stsz, 8)? as usize;
    let sizes = (0..count)
        .map(|index| {
            if constant == 0 {
                be_u32(stsz, 12 + index * 4)
            } else {
                Ok(constant)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let mut durations = Vec::with_capacity(count);
    let (stts, runs) = table(stbl, *b"stts")?.ok_or("no stts")?;
    for run in 0..runs {
        for _ in 0..be_u32(stts, run * 8)? {
            durations.push(be_u32(stts, run * 8 + 4)?);
        }
    }
    let mut offsets = Vec::new();
    if let Some((ctts, runs)) = table(stbl, *b"ctts")? {
        for run in 0..runs {
            for _ in 0..be_u32(ctts, run * 8)? {
                offsets.push(i64::from(i32::from_be_bytes(
                    be_u32(ctts, run * 8 + 4)?.to_be_bytes(),
                )));
            }
        }
    }
    let sync = table(stbl, *b"stss")?
        .map(|(stss, count)| {
            (0..count)
                .map(|i| be_u32(stss, i * 4))
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    let (kind, chunks) = if let Some((co64, count)) = table(stbl, *b"co64")? {
        (
            *b"co64",
            (0..count)
                .map(|i| be_u64(co64, i * 8))
                .collect::<Result<Vec<_>>>()?,
        )
    } else {
        let (stco, count) = table(stbl, *b"stco")?.ok_or("no stco")?;
        let offsets = (0..count)
            .map(|i| be_u32(stco, i * 4).map(u64::from))
            .collect::<Result<Vec<_>>>()?;
        (*b"stco", offsets)
    };
    let (per_chunk_table, runs) = table(stbl, *b"stsc")?.ok_or("no stsc")?;
    let runs = (0..runs)
        .map(|i| {
            Ok((
                be_u32(per_chunk_table, i * 12)?,
                be_u32(per_chunk_table, i * 12 + 4)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    if count == 0 {
        return Ok(());
    }
    if durations.len() != count {
        return Err(format!(
            "stts covers {} of {count} samples",
            durations.len()
        ));
    }
    let mut time = 0_u64;
    for (chunk, &offset) in chunks.iter().enumerate() {
        let number = u32::try_from(chunk + 1).map_err(|_| "chunk number")?;
        let per_chunk = runs
            .iter()
            .rev()
            .find(|(first, _)| *first <= number)
            .ok_or("chunk without an stsc entry")?
            .1;
        let mut at = usize::try_from(offset).map_err(|_| "chunk offset")?;
        for _ in 0..per_chunk {
            let index = track.samples.len();
            let size = *sizes
                .get(index)
                .ok_or("stsc names more samples than stsz")? as usize;
            let data = file
                .get(at..at + size)
                .ok_or_else(|| format!("sample {index} runs past the file"))?
                .to_vec();
            let number = u32::try_from(index + 1).map_err(|_| "sample number")?;
            track.samples.push(Sample {
                decode_time: time,
                duration: durations[index],
                composition_offset: offsets.get(index).copied().unwrap_or(0),
                sync: sync.as_ref().is_none_or(|sync| sync.contains(&number)),
                data,
            });
            at += size;
            time += u64::from(durations[index]);
        }
    }
    if track.samples.len() != count {
        return Err(format!(
            "stsc covers {} of {count} samples",
            track.samples.len()
        ));
    }
    track.chunk_offset_box = Some(kind);
    track.chunk_offsets = chunks;
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn read_traf(file: &[u8], moof_at: usize, traf: &[u8], movie: &mut Movie) -> Result<()> {
    let tfhd = need(traf, *b"tfhd")?;
    let flags = be_u32(tfhd, 0)? & 0x00FF_FFFF;
    let id = be_u32(tfhd, 4)?;
    let mut at = 8;
    let mut base = moof_at;
    if flags & 0x1 != 0 {
        base = usize::try_from(be_u64(tfhd, at)?).map_err(|_| "base offset")?;
        at += 8;
    }
    if flags & 0x2 != 0 {
        at += 4;
    }
    let default_duration = if flags & 0x8 != 0 {
        let value = be_u32(tfhd, at)?;
        at += 4;
        Some(value)
    } else {
        None
    };
    let default_size = if flags & 0x10 != 0 {
        let value = be_u32(tfhd, at)?;
        at += 4;
        Some(value)
    } else {
        None
    };
    let default_flags = if flags & 0x20 != 0 {
        Some(be_u32(tfhd, at)?)
    } else {
        None
    };
    let tfdt = need(traf, *b"tfdt")?;
    let mut time = if tfdt[0] == 1 {
        be_u64(tfdt, 4)?
    } else {
        u64::from(be_u32(tfdt, 4)?)
    };
    let track = movie
        .tracks
        .iter_mut()
        .find(|track| track.id == id)
        .ok_or_else(|| format!("traf for unknown track {id}"))?;
    for (kind, _, trun) in boxes(traf)? {
        if &kind != b"trun" {
            continue;
        }
        let run_flags = be_u32(trun, 0)? & 0x00FF_FFFF;
        let count = be_u32(trun, 4)?;
        let mut pos = 8;
        let mut data_at = base;
        if run_flags & 0x1 != 0 {
            let offset = i32::from_be_bytes(be_u32(trun, pos)?.to_be_bytes());
            data_at = base
                .checked_add_signed(isize::try_from(offset).map_err(|_| "offset")?)
                .ok_or("negative data offset")?;
            pos += 4;
        }
        let first_flags = if run_flags & 0x4 != 0 {
            let value = be_u32(trun, pos)?;
            pos += 4;
            Some(value)
        } else {
            None
        };
        for index in 0..count {
            let duration = if run_flags & 0x100 != 0 {
                pos += 4;
                be_u32(trun, pos - 4)?
            } else {
                default_duration.ok_or("no sample duration")?
            };
            let size = if run_flags & 0x200 != 0 {
                pos += 4;
                be_u32(trun, pos - 4)?
            } else {
                default_size.ok_or("no sample size")?
            };
            let sample_flags = if run_flags & 0x400 != 0 {
                pos += 4;
                be_u32(trun, pos - 4)?
            } else if index == 0 && first_flags.is_some() {
                first_flags.unwrap_or(0)
            } else {
                default_flags.unwrap_or(0)
            };
            let composition_offset = if run_flags & 0x800 != 0 {
                pos += 4;
                let raw = be_u32(trun, pos - 4)?;
                if trun[0] == 1 {
                    i64::from(i32::from_be_bytes(raw.to_be_bytes()))
                } else {
                    i64::from(raw)
                }
            } else {
                0
            };
            let size = size as usize;
            let data = file
                .get(data_at..data_at + size)
                .ok_or_else(|| format!("sample of track {id} runs past the file"))?
                .to_vec();
            data_at += size;
            track.samples.push(Sample {
                decode_time: time,
                duration,
                composition_offset,
                sync: sample_flags & 0x0001_0000 == 0,
                data,
            });
            time += u64::from(duration);
        }
    }
    Ok(())
}

/// Read every track and sample of a fragmented or classic MP4 or MOV
/// file.
pub fn read(file: &[u8]) -> Result<Movie> {
    let mut movie = Movie::default();
    for (kind, at, body) in boxes(file)? {
        movie.layout.push(kind);
        match &kind {
            b"ftyp" => {
                movie.major_brand = body
                    .get(..4)
                    .and_then(|b| b.try_into().ok())
                    .ok_or("ftyp")?;
                movie.compatible_brands = body
                    .get(8..)
                    .unwrap_or_default()
                    .as_chunks::<4>()
                    .0
                    .to_vec();
            }
            b"moov" => {
                let mvhd = need(body, *b"mvhd")?;
                let long = mvhd[0] == 1;
                movie.timescale = be_u32(mvhd, if long { 20 } else { 12 })?;
                movie.duration = if long {
                    be_u64(mvhd, 24)?
                } else {
                    u64::from(be_u32(mvhd, 16)?)
                };
                for (kind, _, trak) in boxes(body)? {
                    if &kind == b"trak" {
                        movie.tracks.push(read_trak(file, trak)?);
                    }
                }
            }
            b"moof" => {
                movie.fragments += 1;
                for (kind, _, traf) in boxes(body)? {
                    if &kind == b"traf" {
                        read_traf(file, at, traf, &mut movie)?;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(movie)
}

/// A one-line description of each track, for test logs.
#[must_use]
pub fn describe(movie: &Movie) -> String {
    let mut out = String::new();
    for track in &movie.tracks {
        let _ = writeln!(
            out,
            "track {} {} {:?} '{}' lang {} flags {:#x} group {} timescale {} edit {:?} \
             {}ch {} Hz, {} samples",
            track.id,
            String::from_utf8_lossy(&track.handler),
            String::from_utf8_lossy(&track.entry),
            track.name,
            track.language,
            track.flags,
            track.alternate_group,
            track.timescale,
            track.edit_media_time,
            track.channels,
            track.sample_rate,
            track.samples.len()
        );
    }
    out
}
