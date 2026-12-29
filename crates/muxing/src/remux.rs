//! Remux a finished fragmented MP4 into a classic MP4 (`TASK.md` 8.7).
//!
//! [`plan_defragment`] reads the recording's top-level boxes, its `moov`
//! and every `moof` (never the samples), and builds the sample tables a
//! classic file needs: `stts`, `ctts`, `stss`, `stsc`, `stsz` and `stco`
//! or `co64`, one chunk per track run. [`write_defragmented`] then writes
//! `ftyp`, that `moov` and one `mdat`, copying each run's bytes from the
//! recording: the `moov` comes first, so a player can start before the
//! whole file has arrived. Samples are copied as they are, never decoded.
//!
//! The `moov` keeps the recording's track boxes (`tkhd`, `mdia`, `hdlr`,
//! `stsd`, other children) and loses `mvex`. Durations are filled in and
//! edit lists follow the classic writer (ADR-0070): presentation starts
//! where the recording's edit list starts it, and a track whose first
//! sample comes after that begins with an empty edit.
//!
//! Refused: a file without fragments or with samples in its `moov`, an
//! edit list of another shape than one edit, a track with more than one
//! sample description, a track whose fragments leave time out between
//! them (a repaired copy that skipped damage), and a file cut inside a
//! box. The recording is only read.
//!
//! [`plan_matroska_remux`] plans the same for a Matroska or WebM
//! recording (`remux_matroska.rs`).

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::time::Duration;

use openrecord_media_core::Timestamp;

use crate::boxes::{put_mdat_header, write_box, write_full_box, Put};
use crate::sample_table::SampleTable;

/// Largest `ftyp` or `moov` read.
const MAX_MOVIE_BOX: u64 = 64 << 20;
/// Largest `moof` read.
const MAX_FRAGMENT_BOX: u64 = 16 << 20;
/// Bytes copied per read while writing the `mdat`.
const COPY_CHUNK: usize = 1 << 20;
/// `sample_is_non_sync_sample` in sample flags.
const NON_SYNC: u32 = 0x0001_0000;
/// Brands of a fragmented or segmented file, left out of the new `ftyp`.
const FRAGMENT_BRANDS: [&[u8; 4]; 9] = [
    b"iso5", b"iso6", b"iso7", b"iso8", b"iso9", b"dash", b"msdh", b"msix", b"cmfc",
];

/// Why a file was not remuxed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefragmentError {
    /// Not a fragmented MP4, or a structure this remuxer does not handle.
    Unsupported(&'static str),
    /// The file ends inside a box.
    Truncated,
    /// A box is malformed.
    Malformed(&'static str),
    /// A track's fragments leave time out between them.
    Gap {
        /// The track's ID.
        track_id: u32,
    },
    /// The file is not the length it had when it was planned.
    Changed,
    /// Cancelled while writing.
    Cancelled,
    /// Reading or writing failed.
    Io(io::ErrorKind),
}

impl fmt::Display for DefragmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "not supported: {what}"),
            Self::Truncated => f.write_str("the file ends inside a box"),
            Self::Malformed(what) => write!(f, "malformed: {what}"),
            Self::Gap { track_id } => write!(f, "track {track_id} leaves time out"),
            Self::Changed => f.write_str("the file changed"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Io(kind) => write!(f, "input or output failed ({kind})"),
        }
    }
}

impl std::error::Error for DefragmentError {}

impl From<io::Error> for DefragmentError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Truncated
        } else {
            Self::Io(error.kind())
        }
    }
}

type Result<T> = std::result::Result<T, DefragmentError>;

/// One sample of a track.
#[derive(Debug, Clone, Copy)]
struct Sample {
    size: u32,
    duration: u32,
    offset: i32,
    sync: bool,
}

/// A run of one track's samples, contiguous in the recording.
#[derive(Debug, Clone, Copy)]
struct Run {
    track: usize,
    /// Where its bytes start in the recording.
    source: u64,
    len: u64,
    /// How many samples it holds.
    count: u32,
}

/// Check that every one of `runs` lies in one of `mdats`, the payloads of
/// the file's `mdat` boxes as (start, end) in file order. The runs may be
/// in any order; each box is found by halves, as a day of recording holds
/// tens of thousands of both.
fn check_in_mdats(runs: &[Run], mdats: &[(u64, u64)]) -> Result<()> {
    for run in runs {
        // Boxes do not overlap: only the last one that starts at or before
        // the run can hold it.
        let after = mdats.partition_point(|(start, _)| {
            #[cfg(test)]
            MDATS_LOOKED_AT.set(MDATS_LOOKED_AT.get() + 1);
            *start <= run.source
        });
        let holds = after
            .checked_sub(1)
            .is_some_and(|last| run.source + run.len <= mdats[last].1);
        if !holds {
            return Err(DefragmentError::Malformed("samples outside every mdat"));
        }
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// How many `mdat` boxes [`check_in_mdats`] looked at on this thread.
    static MDATS_LOOKED_AT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// `trex` defaults of a track.
#[derive(Debug, Clone, Copy, Default)]
struct Defaults {
    duration: u32,
    size: u32,
    flags: u32,
}

/// What is known of a track.
#[derive(Debug)]
struct Track {
    id: u32,
    timescale: u32,
    /// The recording's `trak` payload.
    trak: Vec<u8>,
    /// Where the recording's edit list starts presentation, in track
    /// ticks; 0 without one.
    edit: i64,
    defaults: Defaults,
    /// Decoding time of the first sample, on the recording's timeline.
    first_dts: Option<u64>,
    /// Decoding time the next fragment must start at.
    next_dts: u64,
    /// Latest presentation time of a sample.
    max_pts: i64,
    samples: Vec<Sample>,
    /// An Opus track, whose last sample may be shorter than its packet:
    /// what the packet holds past it is not sound (ADR-0310).
    opus: bool,
}

impl Track {
    fn stored(&self) -> i64 {
        let sum: u64 = self
            .samples
            .iter()
            .map(|sample| u64::from(sample.duration))
            .sum();
        i64::try_from(sum).unwrap_or(i64::MAX)
    }

    /// How much of an Opus track's last packet is not sound, in ticks: what
    /// its sample lacks of the track's packet length. A classic file says
    /// it in its edit list and gives the sample its whole length, as the
    /// classic writer does.
    fn padding(&self) -> u32 {
        match self.samples.last() {
            Some(last) if self.opus => self.defaults.duration.saturating_sub(last.duration),
            _ => 0,
        }
    }

    /// The edit list in track ticks, as the classic writer makes it:
    /// `(duration, media time)`, media time -1 for an empty edit.
    fn edits(&self) -> Vec<(i64, i64)> {
        let Some(first) = self.first_dts.and_then(|first| i64::try_from(first).ok()) else {
            return Vec::new();
        };
        let last = self
            .samples
            .last()
            .map_or(0, |sample| i64::from(sample.duration));
        let end = (first + self.stored()).max(self.max_pts + last);
        match first.cmp(&self.edit) {
            std::cmp::Ordering::Greater => vec![(first - self.edit, -1), (end - first, 0)],
            std::cmp::Ordering::Less => vec![(end - self.edit, self.edit - first)],
            std::cmp::Ordering::Equal if self.padding() > 0 => vec![(end - first, 0)],
            std::cmp::Ordering::Equal => Vec::new(),
        }
    }
}

/// What [`write_defragmented`] writes, read from a recording by
/// [`plan_defragment`].
pub struct Defragmented {
    ftyp: Vec<u8>,
    moov: Vec<u8>,
    mdat_header: Vec<u8>,
    runs: Vec<Run>,
    source_len: u64,
    output_len: u64,
    tracks: usize,
    samples: u64,
    duration: Duration,
}

impl fmt::Debug for Defragmented {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Defragmented")
            .field("output_len", &self.output_len)
            .field("tracks", &self.tracks)
            .field("samples", &self.samples)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

impl Defragmented {
    /// Exact length of the classic file.
    #[must_use]
    pub fn output_len(&self) -> u64 {
        self.output_len
    }

    /// Length of the recording when it was planned.
    #[must_use]
    pub fn source_len(&self) -> u64 {
        self.source_len
    }

    /// Tracks.
    #[must_use]
    pub fn tracks(&self) -> usize {
        self.tracks
    }

    /// Samples of every track together.
    #[must_use]
    pub fn samples(&self) -> u64 {
        self.samples
    }

    /// Presentation time of the longest track.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.duration
    }
}

/// A box inside a buffer: its type, its whole bytes and its payload.
struct Child<'a> {
    kind: [u8; 4],
    whole: &'a [u8],
    payload: &'a [u8],
}

/// The boxes of `data`, in order.
fn children(data: &[u8]) -> Result<Vec<Child<'_>>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let header = data
            .get(at..at + 8)
            .ok_or(DefragmentError::Malformed("box header"))?;
        let kind: [u8; 4] = header[4..8].try_into().unwrap_or_default();
        let (size, header_len) =
            match u32::from_be_bytes(header[..4].try_into().unwrap_or_default()) {
                0 => ((data.len() - at) as u64, 8),
                1 => {
                    let large = data
                        .get(at + 8..at + 16)
                        .ok_or(DefragmentError::Malformed("box size"))?;
                    (u64::from_be_bytes(large.try_into().unwrap_or_default()), 16)
                }
                size => (u64::from(size), 8),
            };
        let size = usize::try_from(size).map_err(|_| DefragmentError::Malformed("box size"))?;
        let end = at
            .checked_add(size)
            .filter(|end| size >= header_len && *end <= data.len())
            .ok_or(DefragmentError::Malformed("box size"))?;
        found.push(Child {
            kind,
            whole: &data[at..end],
            payload: &data[at + header_len..end],
        });
        at = end;
    }
    Ok(found)
}

fn find<'a>(boxes: &'a [Child<'a>], kind: [u8; 4]) -> Option<&'a Child<'a>> {
    boxes.iter().find(|child| child.kind == kind)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32> {
    data.get(at..at + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or(DefragmentError::Malformed("short box"))
}

fn u64_at(data: &[u8], at: usize) -> Result<u64> {
    data.get(at..at + 8)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u64::from_be_bytes)
        .ok_or(DefragmentError::Malformed("short box"))
}

/// Timescale of an `mvhd` or `mdhd` payload.
fn timescale(payload: &[u8]) -> Result<u32> {
    let at = if payload.first() == Some(&1) { 20 } else { 12 };
    match u32_at(payload, at)? {
        0 => Err(DefragmentError::Malformed("timescale 0")),
        timescale => Ok(timescale),
    }
}

/// `payload` of an `mvhd` or `mdhd` (`middle` 4: the timescale) or a
/// `tkhd` (`middle` 8: the track ID and a reserved word) with its
/// duration set, in version 1 when the duration needs 64 bits.
fn with_duration(payload: &[u8], middle: usize, duration: u64) -> Result<Vec<u8>> {
    let long_in = payload.first() == Some(&1);
    let (created, modified, mid_at) = if long_in {
        (u64_at(payload, 4)?, u64_at(payload, 12)?, 20)
    } else {
        (
            u64::from(u32_at(payload, 4)?),
            u64::from(u32_at(payload, 8)?),
            12,
        )
    };
    let rest_at = mid_at + middle + if long_in { 8 } else { 4 };
    let mid = payload
        .get(mid_at..mid_at + middle)
        .ok_or(DefragmentError::Malformed("short header"))?;
    let rest = payload
        .get(rest_at..)
        .ok_or(DefragmentError::Malformed("short header"))?;
    let short = (!long_in)
        .then(|| u32::try_from(duration).ok())
        .flatten()
        .zip(
            u32::try_from(created)
                .ok()
                .zip(u32::try_from(modified).ok()),
        );
    let mut out = Vec::with_capacity(payload.len() + 12);
    if let Some((duration, (created, modified))) = short {
        out.push(0);
        out.extend_from_slice(&payload[1..4]);
        out.put_u32(created);
        out.put_u32(modified);
        out.extend_from_slice(mid);
        out.put_u32(duration);
    } else {
        out.push(1);
        out.extend_from_slice(&payload[1..4]);
        out.put_u64(created);
        out.put_u64(modified);
        out.extend_from_slice(mid);
        out.put_u64(duration);
    }
    out.extend_from_slice(rest);
    Ok(out)
}

/// `value` ticks of `from` in ticks of `to`, as the classic writer
/// rounds them.
fn rescale(value: i64, from: u32, to: u32) -> u64 {
    let scaled = Timestamp::new(value.max(0), from)
        .rescale(to)
        .map_or(0, |at| at.ticks);
    u64::try_from(scaled).unwrap_or(0)
}

/// One top-level box of the recording.
struct TopBox {
    kind: [u8; 4],
    at: u64,
    header_len: u64,
    size: u64,
}

fn read_top<R: Read + Seek>(input: &mut R, at: u64, file_len: u64) -> Result<TopBox> {
    if file_len - at < 8 {
        return Err(DefragmentError::Truncated);
    }
    input.seek(SeekFrom::Start(at))?;
    let mut header = [0; 16];
    input.read_exact(&mut header[..8])?;
    let kind: [u8; 4] = header[4..8].try_into().unwrap_or_default();
    let (size, header_len) = match u32::from_be_bytes(header[..4].try_into().unwrap_or_default()) {
        0 => (file_len - at, 8),
        1 => {
            input.read_exact(&mut header[8..16])?;
            (
                u64::from_be_bytes(header[8..16].try_into().unwrap_or_default()),
                16,
            )
        }
        size => (u64::from(size), 8),
    };
    if size < header_len {
        return Err(DefragmentError::Malformed("top-level box size"));
    }
    if size > file_len - at {
        return Err(DefragmentError::Truncated);
    }
    Ok(TopBox {
        kind,
        at,
        header_len,
        size,
    })
}

fn read_payload<R: Read + Seek>(input: &mut R, top: &TopBox, max: u64) -> Result<Vec<u8>> {
    let len = top.size - top.header_len;
    if len > max {
        return Err(DefragmentError::Unsupported(
            "a header box too large to read",
        ));
    }
    let mut payload = vec![0; usize::try_from(len).map_err(|_| DefragmentError::Truncated)?];
    input.seek(SeekFrom::Start(top.at + top.header_len))?;
    input.read_exact(&mut payload)?;
    Ok(payload)
}

/// The recording's movie: its timescale, other boxes and tracks.
struct Movie {
    timescale: u32,
    /// The `moov` payload, kept to copy its other children.
    payload: Vec<u8>,
    tracks: Vec<Track>,
}

fn read_movie(payload: Vec<u8>) -> Result<Movie> {
    let boxes = children(&payload)?;
    let mvex =
        find(&boxes, *b"mvex").ok_or(DefragmentError::Unsupported("a file without fragments"))?;
    let trex: Vec<(u32, Defaults)> = children(mvex.payload)?
        .iter()
        .filter(|child| &child.kind == b"trex")
        .map(|trex| {
            Ok((
                u32_at(trex.payload, 4)?,
                Defaults {
                    duration: u32_at(trex.payload, 12)?,
                    size: u32_at(trex.payload, 16)?,
                    flags: u32_at(trex.payload, 20)?,
                },
            ))
        })
        .collect::<Result<_>>()?;
    movie_of(payload, Some(&trex))
}

/// The movie of a `moov` payload: a fragmented file's, whose tracks have
/// their defaults in `trex`, or without it a classic file's, whose samples
/// and edit lists are left to read.
fn movie_of(payload: Vec<u8>, trex: Option<&[(u32, Defaults)]>) -> Result<Movie> {
    let boxes = children(&payload)?;
    let mvhd = find(&boxes, *b"mvhd").ok_or(DefragmentError::Malformed("no mvhd"))?;
    let movie_timescale = timescale(mvhd.payload)?;
    let mut tracks = Vec::new();
    for trak in boxes.iter().filter(|child| &child.kind == b"trak") {
        tracks.push(read_track(trak.payload, trex)?);
    }
    if tracks.is_empty() {
        return Err(DefragmentError::Malformed("no track"));
    }
    Ok(Movie {
        timescale: movie_timescale,
        payload,
        tracks,
    })
}

fn read_track(trak: &[u8], trex: Option<&[(u32, Defaults)]>) -> Result<Track> {
    let boxes = children(trak)?;
    let tkhd = find(&boxes, *b"tkhd").ok_or(DefragmentError::Malformed("no tkhd"))?;
    let id = u32_at(
        tkhd.payload,
        if tkhd.payload.first() == Some(&1) {
            20
        } else {
            12
        },
    )?;
    let mdia = children(
        find(&boxes, *b"mdia")
            .ok_or(DefragmentError::Malformed("no mdia"))?
            .payload,
    )?;
    let mdhd = find(&mdia, *b"mdhd").ok_or(DefragmentError::Malformed("no mdhd"))?;
    let minf = children(
        find(&mdia, *b"minf")
            .ok_or(DefragmentError::Malformed("no minf"))?
            .payload,
    )?;
    let stbl = children(
        find(&minf, *b"stbl")
            .ok_or(DefragmentError::Malformed("no stbl"))?
            .payload,
    )?;
    let stsd = find(&stbl, *b"stsd").ok_or(DefragmentError::Malformed("no stsd"))?;
    if u32_at(stsd.payload, 4)? != 1 {
        return Err(DefragmentError::Unsupported(
            "a track with more than one sample description",
        ));
    }
    if let (Some(stsz), Some(_)) = (find(&stbl, *b"stsz"), trex) {
        if u32_at(stsz.payload, 8)? != 0 {
            return Err(DefragmentError::Unsupported("samples in the moov"));
        }
    }
    let edit = match find(&boxes, *b"edts").filter(|_| trex.is_some()) {
        None => 0,
        Some(edts) => {
            let edts = children(edts.payload)?;
            match find(&edts, *b"elst") {
                None => 0,
                Some(elst) => single_edit(elst.payload)?,
            }
        }
    };
    let defaults = match trex {
        None => Defaults::default(),
        Some(trex) => trex
            .iter()
            .find(|(track, _)| *track == id)
            .map(|(_, defaults)| *defaults)
            .ok_or(DefragmentError::Malformed("a track without trex"))?,
    };
    let opus = stsd.payload.get(12..16) == Some(&b"Opus"[..]);
    Ok(Track {
        opus,
        id,
        timescale: timescale(mdhd.payload)?,
        trak: trak.to_vec(),
        edit,
        defaults,
        first_dts: None,
        next_dts: 0,
        max_pts: 0,
        samples: Vec::new(),
    })
}

/// The media time of an edit list of one edit; 0 for an empty list.
fn single_edit(elst: &[u8]) -> Result<i64> {
    let long = elst.first() == Some(&1);
    match u32_at(elst, 4)? {
        0 => Ok(0),
        1 => {
            let media_time = if long {
                i64::from_be_bytes(u64_at(elst, 16)?.to_be_bytes())
            } else {
                i64::from(i32::from_be_bytes(u32_at(elst, 12)?.to_be_bytes()))
            };
            if media_time < 0 {
                Err(DefragmentError::Unsupported("an empty edit"))
            } else {
                Ok(media_time)
            }
        }
        _ => Err(DefragmentError::Unsupported(
            "an edit list of several edits",
        )),
    }
}

/// Read the runs of one `moof` starting at `moof_at`.
/// `samples_left` is how many more samples the file may describe: one
/// per byte of the file, as every sample a recording holds takes at
/// least a byte. A track run whose count is past it is refused before
/// any of its samples is read, so a lying count (a run without
/// per-sample fields describes 2^32 - 1 samples in 20 bytes) cannot
/// make the plan hold more samples than the file has bytes.
fn read_fragment(
    payload: &[u8],
    moof_at: u64,
    tracks: &mut [Track],
    runs: &mut Vec<Run>,
    samples_left: &mut u64,
) -> Result<()> {
    let mut previous_end = moof_at;
    for traf in children(payload)?
        .iter()
        .filter(|child| &child.kind == b"traf")
    {
        let boxes = children(traf.payload)?;
        let tfhd = find(&boxes, *b"tfhd").ok_or(DefragmentError::Malformed("no tfhd"))?;
        let flags = u32_at(tfhd.payload, 0)? & 0x00FF_FFFF;
        let id = u32_at(tfhd.payload, 4)?;
        let index = tracks
            .iter()
            .position(|track| track.id == id)
            .ok_or(DefragmentError::Malformed("a fragment of an unknown track"))?;
        let track = &mut tracks[index];
        let mut at = 8;
        let mut field = |present: bool, wide: bool| -> Result<Option<u64>> {
            if !present {
                return Ok(None);
            }
            let value = if wide {
                u64_at(tfhd.payload, at)?
            } else {
                u64::from(u32_at(tfhd.payload, at)?)
            };
            at += if wide { 8 } else { 4 };
            Ok(Some(value))
        };
        let base_offset = field(flags & 0x1 != 0, true)?;
        let description = field(flags & 0x2 != 0, false)?;
        let narrow = |value: Option<u64>, default: u32| {
            value.map_or(Ok(default), |value| {
                u32::try_from(value).map_err(|_| DefragmentError::Malformed("tfhd"))
            })
        };
        let duration = narrow(field(flags & 0x8 != 0, false)?, track.defaults.duration)?;
        let size = narrow(field(flags & 0x10 != 0, false)?, track.defaults.size)?;
        let sample_flags = narrow(field(flags & 0x20 != 0, false)?, track.defaults.flags)?;
        if description.is_some_and(|description| description != 1) {
            return Err(DefragmentError::Unsupported(
                "a fragment of another sample description",
            ));
        }
        let base = match base_offset {
            Some(base) => base,
            None if flags & 0x02_0000 != 0 => moof_at,
            None => previous_end,
        };
        if let Some(tfdt) = find(&boxes, *b"tfdt") {
            let time = if tfdt.payload.first() == Some(&1) {
                u64_at(tfdt.payload, 4)?
            } else {
                u64::from(u32_at(tfdt.payload, 4)?)
            };
            match track.first_dts {
                None => {
                    track.first_dts = Some(time);
                    track.next_dts = time;
                }
                Some(_) if time != track.next_dts => {
                    return Err(DefragmentError::Gap { track_id: track.id });
                }
                Some(_) => {}
            }
        } else if track.first_dts.is_none() {
            track.first_dts = Some(0);
        }
        let mut next = base;
        for trun in boxes.iter().filter(|child| &child.kind == b"trun") {
            let run = read_run(
                trun.payload,
                track,
                index,
                base,
                next,
                Defaults {
                    duration,
                    size,
                    flags: sample_flags,
                },
                samples_left,
            )?;
            next = run.source + run.len;
            if run.count > 0 {
                runs.push(run);
            }
        }
        previous_end = next;
    }
    Ok(())
}

fn read_run(
    trun: &[u8],
    track: &mut Track,
    index: usize,
    base: u64,
    follows: u64,
    defaults: Defaults,
    samples_left: &mut u64,
) -> Result<Run> {
    let signed = trun.first() == Some(&1);
    let flags = u32_at(trun, 0)? & 0x00FF_FFFF;
    let count = u32_at(trun, 4)?;
    *samples_left =
        samples_left
            .checked_sub(u64::from(count))
            .ok_or(DefragmentError::Malformed(
                "more samples than the file has bytes",
            ))?;
    let mut at = 8;
    let source = if flags & 0x1 != 0 {
        let offset = i64::from(i32::from_be_bytes(u32_at(trun, at)?.to_be_bytes()));
        at += 4;
        base.checked_add_signed(offset)
            .ok_or(DefragmentError::Malformed("data offset"))?
    } else {
        follows
    };
    let first_flags = if flags & 0x4 != 0 {
        at += 4;
        Some(u32_at(trun, at - 4)?)
    } else {
        None
    };
    let mut len = 0_u64;
    for k in 0..count {
        let mut next = |present: bool| -> Result<Option<u32>> {
            if !present {
                return Ok(None);
            }
            at += 4;
            u32_at(trun, at - 4).map(Some)
        };
        let duration = next(flags & 0x100 != 0)?.unwrap_or(defaults.duration);
        let size = next(flags & 0x200 != 0)?.unwrap_or(defaults.size);
        let sample_flags = next(flags & 0x400 != 0)?
            .or(if k == 0 { first_flags } else { None })
            .unwrap_or(defaults.flags);
        let offset = match next(flags & 0x800 != 0)? {
            None => 0,
            Some(raw) if signed => i32::from_be_bytes(raw.to_be_bytes()),
            Some(raw) => i32::try_from(raw)
                .map_err(|_| DefragmentError::Unsupported("a composition offset past 2^31"))?,
        };
        let dts = i64::try_from(track.next_dts).map_err(|_| DefragmentError::Malformed("time"))?;
        track.max_pts = track.max_pts.max(dts + i64::from(offset));
        track.next_dts += u64::from(duration);
        len += u64::from(size);
        track.samples.push(Sample {
            size,
            duration,
            offset,
            sync: sample_flags & NON_SYNC == 0,
        });
    }
    Ok(Run {
        track: index,
        source,
        len,
        count,
    })
}

/// Read `input`, a finished fragmented MP4, and plan its classic MP4.
/// Reads only.
///
/// # Errors
///
/// Why it cannot be remuxed; see the module documentation.
pub fn plan_defragment<R: Read + Seek>(input: &mut R) -> Result<Defragmented> {
    fragmented_parts(input)?.plan()
}

/// What a file holds, read without its samples.
struct Parts {
    /// The payload of its `ftyp`.
    ftyp: Vec<u8>,
    movie: Movie,
    runs: Vec<Run>,
    source_len: u64,
}

impl Parts {
    /// The classic MP4 of all of it.
    fn plan(self) -> Result<Defragmented> {
        build(
            new_ftyp(&self.ftyp),
            &self.movie,
            self.runs,
            self.source_len,
        )
    }
}

/// Read `input`, a finished fragmented MP4.
fn fragmented_parts<R: Read + Seek>(input: &mut R) -> Result<Parts> {
    let file_len = input.seek(SeekFrom::End(0))?;
    let mut ftyp = None;
    let mut movie: Option<Movie> = None;
    let mut runs = Vec::new();
    let mut mdats: Vec<(u64, u64)> = Vec::new();
    let mut fragments = 0_u64;
    let mut samples_left = file_len;
    let mut at = 0;
    while at < file_len {
        let top = read_top(input, at, file_len)?;
        match &top.kind {
            b"ftyp" if ftyp.is_none() => ftyp = Some(read_payload(input, &top, 4_096)?),
            b"moov" if movie.is_none() => {
                movie = Some(read_movie(read_payload(input, &top, MAX_MOVIE_BOX)?)?);
            }
            b"moof" => {
                let tracks = &mut movie
                    .as_mut()
                    .ok_or(DefragmentError::Malformed("a fragment before the moov"))?
                    .tracks;
                let payload = read_payload(input, &top, MAX_FRAGMENT_BOX)?;
                read_fragment(&payload, top.at, tracks, &mut runs, &mut samples_left)?;
                fragments += 1;
            }
            b"mdat" => mdats.push((top.at + top.header_len, top.at + top.size)),
            _ => {}
        }
        at = top.at + top.size;
    }
    let ftyp = ftyp.ok_or(DefragmentError::Unsupported("a file without ftyp"))?;
    let movie = movie.ok_or(DefragmentError::Unsupported("a file without moov"))?;
    if fragments == 0 {
        return Err(DefragmentError::Unsupported("a file without fragments"));
    }
    check_in_mdats(&runs, &mdats)?;
    Ok(Parts {
        ftyp,
        movie,
        runs,
        source_len: file_len,
    })
}

/// The new `ftyp`: `isom`, then the recording's brands without those of
/// fragmented files.
fn new_ftyp(source: &[u8]) -> Vec<u8> {
    let mut brands: Vec<[u8; 4]> = vec![*b"isom", *b"iso2", *b"mp41"];
    let major = source.as_chunks::<4>().0.first().into_iter();
    let compatible = source
        .get(8..)
        .into_iter()
        .flat_map(|rest| rest.as_chunks::<4>().0);
    for brand in major.chain(compatible) {
        if !FRAGMENT_BRANDS.contains(&brand) && !brands.contains(brand) {
            brands.push(*brand);
        }
    }
    let mut out = Vec::new();
    write_box(&mut out, *b"ftyp", |out| {
        out.extend_from_slice(b"isom");
        out.put_u32(0x200);
        for brand in &brands {
            out.extend_from_slice(brand);
        }
    });
    out
}

/// The file of `movie`, whose samples are in `runs`, after `ftyp`, a whole
/// box.
fn build(ftyp: Vec<u8>, movie: &Movie, runs: Vec<Run>, source_len: u64) -> Result<Defragmented> {
    let payload_len: u64 = runs.iter().map(|run| run.len).sum();
    let mut mdat_header = Vec::new();
    put_mdat_header(&mut mdat_header, payload_len);
    // Chunk offsets depend on the moov's length, which depends on whether
    // they need 64 bits: build until the length holds still.
    let fixed = (ftyp.len() + mdat_header.len()) as u64;
    let mut moov = movie_box(movie, &runs, Chunks::Packed(fixed), false)?;
    for _ in 0..4 {
        let again = movie_box(
            movie,
            &runs,
            Chunks::Packed(fixed + moov.len() as u64),
            false,
        )?;
        if again.len() == moov.len() {
            moov = again;
            break;
        }
        moov = again;
    }
    let output_len = fixed + moov.len() as u64 + payload_len;
    let duration = movie
        .tracks
        .iter()
        .map(|track| {
            let ticks = match track
                .edits()
                .iter()
                .map(|(duration, _)| duration)
                .sum::<i64>()
            {
                0 => track.stored(),
                presented => presented,
            };
            Duration::from_nanos(rescale(ticks, track.timescale, 1_000_000_000))
        })
        .max()
        .unwrap_or_default();
    Ok(Defragmented {
        ftyp,
        moov,
        mdat_header,
        source_len,
        output_len,
        tracks: movie.tracks.len(),
        samples: movie
            .tracks
            .iter()
            .map(|track| track.samples.len() as u64)
            .sum(),
        duration,
        runs,
    })
}

/// Where the chunks of a classic `moov` are.
#[derive(Debug, Clone, Copy)]
enum Chunks {
    /// One after the other in an `mdat` payload starting at this offset:
    /// the copy [`write_defragmented`] makes.
    Packed(u64),
    /// Where each run already is in the recording: its finish in place
    /// (ADR-0264).
    InPlace,
}

/// The classic `moov` with its chunks where `chunks` says, its tracks
/// described as QuickTime describes them when `quicktime`.
fn movie_box(movie: &Movie, runs: &[Run], chunks: Chunks, quicktime: bool) -> Result<Vec<u8>> {
    let mut tables: Vec<SampleTable> = movie
        .tracks
        .iter()
        .map(|_| SampleTable::default())
        .collect();
    for track in 0..movie.tracks.len() {
        let padding = movie.tracks[track].padding();
        let samples = &movie.tracks[track].samples;
        for (index, sample) in samples.iter().enumerate() {
            let last = index + 1 == samples.len();
            tables[track].push_sample(sample.size, sample.offset, sample.sync);
            tables[track].push_duration(sample.duration + if last { padding } else { 0 });
        }
    }
    let mut packed = match chunks {
        Chunks::Packed(base) => Some(base),
        Chunks::InPlace => None,
    };
    for run in runs {
        let at = packed.unwrap_or(run.source);
        tables[run.track].push_chunk(at, run.count);
        packed = packed.map(|at| at + run.len);
    }
    let durations = track_durations(movie);
    let movie_duration = longest(&durations);
    let mut out = Vec::new();
    let mut failure = None;
    write_box(&mut out, *b"moov", |out| {
        let mut traks = movie.tracks.iter().zip(&tables).zip(&durations);
        for child in children(&movie.payload).unwrap_or_default() {
            let written = match &child.kind {
                b"mvhd" => with_duration(child.payload, 4, movie_duration)
                    .map(|payload| write_box(out, *b"mvhd", |out| out.extend_from_slice(&payload))),
                b"mvex" => Ok(()),
                b"trak" => match traks.next() {
                    Some(((track, table), (duration, edits))) => {
                        write_trak(out, (track, table), *duration, edits, quicktime)
                    }
                    None => Err(DefragmentError::Malformed("tracks")),
                },
                _ => {
                    out.extend_from_slice(child.whole);
                    Ok(())
                }
            };
            if let Err(error) = written {
                failure.get_or_insert(error);
            }
        }
    });
    match failure {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// How long each track of `movie` plays, in the movie timescale, with its
/// edits.
fn track_durations(movie: &Movie) -> Vec<(u64, Vec<(u64, i64)>)> {
    movie
        .tracks
        .iter()
        .map(|track| {
            let edits = movie_edits(track, movie.timescale);
            let duration = if edits.is_empty() {
                rescale(track.stored(), track.timescale, movie.timescale)
            } else {
                edits.iter().map(|(duration, _)| duration).sum()
            };
            (duration, edits)
        })
        .collect()
}

/// The movie's own duration: its longest track's.
fn longest(durations: &[(u64, Vec<(u64, i64)>)]) -> u64 {
    durations
        .iter()
        .map(|(duration, _)| *duration)
        .max()
        .unwrap_or(0)
}

/// The track's edits in the movie timescale: entries that round to 0 are
/// left out, and one edit from the first sample is no list, unless it
/// leaves out padding.
fn movie_edits(track: &Track, movie_timescale: u32) -> Vec<(u64, i64)> {
    let mut edits: Vec<(u64, i64)> = track
        .edits()
        .into_iter()
        .map(|(duration, media_time)| {
            (
                rescale(duration, track.timescale, movie_timescale),
                media_time,
            )
        })
        .filter(|(duration, _)| *duration > 0)
        .collect();
    if track.padding() == 0 && matches!(edits[..], [(_, 0)]) {
        edits.clear();
    }
    edits
}

fn write_trak(
    out: &mut Vec<u8>,
    (track, table): (&Track, &SampleTable),
    duration: u64,
    edits: &[(u64, i64)],
    quicktime: bool,
) -> Result<()> {
    let boxes = children(&track.trak)?;
    let mut failure = None;
    write_box(out, *b"trak", |out| {
        for child in &boxes {
            let written = match &child.kind {
                b"tkhd" => with_duration(child.payload, 8, duration).map(|payload| {
                    write_box(out, *b"tkhd", |out| out.extend_from_slice(&payload));
                    if !edits.is_empty() {
                        write_edits(out, edits);
                    }
                }),
                b"edts" => Ok(()),
                b"mdia" => write_mdia(out, child.payload, (track, table), quicktime),
                _ => {
                    out.extend_from_slice(child.whole);
                    Ok(())
                }
            };
            if let Err(error) = written {
                failure.get_or_insert(error);
            }
        }
    });
    failure.map_or(Ok(()), Err)
}

fn write_mdia(
    out: &mut Vec<u8>,
    mdia: &[u8],
    (track, table): (&Track, &SampleTable),
    quicktime: bool,
) -> Result<()> {
    let boxes = children(mdia)?;
    let stored = u64::try_from(track.stored()).unwrap_or(0) + u64::from(track.padding());
    let mut failure = None;
    write_box(out, *b"mdia", |out| {
        for child in &boxes {
            let written = match &child.kind {
                b"mdhd" => with_duration(child.payload, 4, stored)
                    .map(|payload| write_box(out, *b"mdhd", |out| out.extend_from_slice(&payload))),
                b"hdlr" if quicktime => finish::quicktime_handler(out, child.payload),
                b"minf" => write_minf(out, child.payload, (track, table), quicktime),
                _ => {
                    out.extend_from_slice(child.whole);
                    Ok(())
                }
            };
            if let Err(error) = written {
                failure.get_or_insert(error);
            }
        }
    });
    failure.map_or(Ok(()), Err)
}

fn write_minf(
    out: &mut Vec<u8>,
    minf: &[u8],
    (track, table): (&Track, &SampleTable),
    quicktime: bool,
) -> Result<()> {
    let boxes = children(minf)?;
    let mut failure = None;
    write_box(out, *b"minf", |out| {
        for child in &boxes {
            if quicktime && &child.kind == b"dinf" {
                finish::data_handler(out);
            }
            if &child.kind != b"stbl" {
                out.extend_from_slice(child.whole);
                continue;
            }
            match children(child.payload) {
                Ok(stbl) => write_box(out, *b"stbl", |out| {
                    match find(&stbl, *b"stsd") {
                        Some(stsd) if quicktime => {
                            if let Err(error) = finish::quicktime_stsd(out, stsd.payload, track) {
                                failure.get_or_insert(error);
                            }
                        }
                        Some(stsd) => out.extend_from_slice(stsd.whole),
                        None => {}
                    }
                    table.write(out);
                    // An Opus track's samples, all in its `roll` group
                    // (ADR-0310): the fragments said so one by one.
                    let rolls = |sgpd: &Child<'_>| sgpd.payload.get(4..8) == Some(&b"roll"[..]);
                    if find(&stbl, *b"sgpd").is_some_and(rolls) {
                        crate::opus::write_roll_group(out, table.samples());
                    }
                    for other in &stbl {
                        let table_box = matches!(
                            &other.kind,
                            b"stsd"
                                | b"stts"
                                | b"ctts"
                                | b"stss"
                                | b"stsc"
                                | b"stsz"
                                | b"stz2"
                                | b"stco"
                                | b"co64"
                                | b"sdtp"
                                | b"sbgp"
                        );
                        if !table_box {
                            out.extend_from_slice(other.whole);
                        }
                    }
                }),
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
    });
    failure.map_or(Ok(()), Err)
}

/// An edit list of `(duration in movie ticks, media time)` entries, in
/// 64 bits when a value needs it.
fn write_edits(out: &mut Vec<u8>, edits: &[(u64, i64)]) {
    let long = edits.iter().any(|(duration, media_time)| {
        u32::try_from(*duration).is_err() || i32::try_from(*media_time).is_err()
    });
    write_box(out, *b"edts", |out| {
        write_full_box(out, *b"elst", u8::from(long), 0, |out| {
            out.put_u32(u32::try_from(edits.len()).unwrap_or(u32::MAX));
            for (duration, media_time) in edits {
                if long {
                    out.put_u64(*duration);
                    out.extend_from_slice(&media_time.to_be_bytes());
                } else {
                    out.put_u32(u32::try_from(*duration).unwrap_or(u32::MAX));
                    out.put_i32(i32::try_from(*media_time).unwrap_or(i32::MAX));
                }
                out.put_u16(1); // media_rate_integer
                out.put_u16(0); // media_rate_fraction
            }
        });
    });
}

/// Write the classic file `plan` describes to `output`, copying the
/// samples from `input`, the recording it was planned from. `cancelled`
/// is asked between reads. Returns the bytes written.
///
/// # Errors
///
/// [`DefragmentError::Changed`] when `input` is not the length it had,
/// [`DefragmentError::Cancelled`], or a read or write error.
pub fn write_defragmented<R: Read + Seek, W: Write>(
    plan: &Defragmented,
    input: &mut R,
    output: &mut W,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64> {
    if input.seek(SeekFrom::End(0))? != plan.source_len {
        return Err(DefragmentError::Changed);
    }
    output.write_all(&plan.ftyp)?;
    output.write_all(&plan.moov)?;
    output.write_all(&plan.mdat_header)?;
    let mut written = (plan.ftyp.len() + plan.moov.len() + plan.mdat_header.len()) as u64;
    let mut buffer = vec![0; COPY_CHUNK];
    for run in &plan.runs {
        input.seek(SeekFrom::Start(run.source))?;
        let mut left = run.len;
        while left > 0 {
            if cancelled() {
                return Err(DefragmentError::Cancelled);
            }
            let take = usize::try_from(left.min(COPY_CHUNK as u64)).unwrap_or(COPY_CHUNK);
            input.read_exact(&mut buffer[..take])?;
            output.write_all(&buffer[..take])?;
            left -= take as u64;
            written += take as u64;
        }
    }
    output.flush()?;
    Ok(written)
}

#[path = "remux_matroska.rs"]
mod matroska;

#[path = "remux_cut.rs"]
mod cut;

pub use cut::{plan_cut, CutParts};

#[path = "remux_edit.rs"]
mod edit;

pub(crate) use edit::{plan_edit, EditParts, Joined, Made};

#[path = "finish.rs"]
mod finish;

pub use finish::{
    finish_file, finish_in_place, write_length, write_length_in_place, FinishFile, Finished,
};

pub use matroska::plan_matroska_remux;
#[cfg(test)]
pub(crate) use matroska::tests as tests_matroska;
pub(crate) use matroska::EBML_MAGIC;

#[cfg(test)]
#[path = "remux_tests.rs"]
pub(crate) mod tests;
