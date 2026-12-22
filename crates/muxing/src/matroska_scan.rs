//! Reads back what a Matroska or WebM file holds: its document type, its
//! tracks and its blocks (ADR-0070, ADR-0098).
//!
//! [`scan_matroska`] walks the EBML elements of a file the Matroska
//! writer of this crate wrote, or one written the same way: the EBML
//! header, one `Segment` whose size may be unknown, clusters whose size
//! may be unknown, `SimpleBlock`s or `BlockGroup`s without lacing. A file
//! cut anywhere is read up to its last whole element. It is a check of
//! what was written, for tests and diagnostics, not a demuxer: block
//! payloads are given as ranges of the input, and laced blocks are
//! refused.
//!
//! [`scan_matroska_reader`] reads the same from a file without loading
//! it: the header elements whole, and of the clusters only element
//! headers, timestamps and the first bytes of each block, never a
//! payload.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::time::SystemTime;

use crate::ebml::{
    time_of_date_utc, AUDIO, BIT_DEPTH, BLOCK, BLOCK_GROUP, CHANNELS, CLUSTER, CODEC_DELAY,
    CODEC_ID, CODEC_PRIVATE, COLOUR, CUES, DATE_UTC, DEFAULT_DURATION, DISCARD_PADDING, DOC_TYPE,
    DURATION, EBML, FLAG_DEFAULT, INFO, LANGUAGE, MATRIX_COEFFICIENTS, NAME, PIXEL_HEIGHT,
    PIXEL_WIDTH, PRIMARIES, RANGE, SAMPLING_FREQUENCY, SEEK_HEAD, SEEK_PRE_ROLL, SEGMENT,
    SIMPLE_BLOCK, TIMESTAMP, TIMESTAMP_SCALE, TRACKS, TRACK_ENTRY, TRACK_NUMBER, TRACK_TYPE,
    TRANSFER_CHARACTERISTICS, VIDEO,
};
use crate::scan::ScanError;

/// Level 1 elements this reader does not read but that end a cluster of
/// unknown size: `Tags`, `Chapters`, `Attachments`.
const TAGS: u32 = 0x1254_C367;
const CHAPTERS: u32 = 0x1043_A770;
const ATTACHMENTS: u32 = 0x1941_A469;

/// What a Matroska or WebM file holds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MatroskaScan {
    /// `DocType` of the EBML header: `matroska` or `webm`.
    pub doc_type: String,
    /// Nanoseconds per tick of block times (`TimestampScale`).
    pub timestamp_scale_ns: u64,
    /// `Duration` of the segment, in ticks, when the file has one.
    pub duration_ticks: Option<f64>,
    /// `DateUTC` of the segment, when the file has one: when it was made.
    pub created: Option<SystemTime>,
    /// The tracks, in file order.
    pub tracks: Vec<MatroskaTrack>,
    /// Every whole block, in file order.
    pub blocks: Vec<MatroskaBlock>,
    /// Bytes read as whole elements: all of the file unless it was cut.
    pub readable_len: usize,
}

impl MatroskaScan {
    /// The track numbered `number`, if any.
    #[must_use]
    pub fn track(&self, number: u64) -> Option<&MatroskaTrack> {
        self.tracks.iter().find(|track| track.number == number)
    }

    /// The payloads of track `number`'s blocks, joined in file order.
    #[must_use]
    pub fn track_data(&self, data: &[u8], number: u64) -> Vec<u8> {
        self.blocks
            .iter()
            .filter(|block| block.track == number)
            .flat_map(|block| data[block.payload.clone()].iter().copied())
            .collect()
    }
}

/// One `TrackEntry`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MatroskaTrack {
    /// `TrackNumber`, from 1.
    pub number: u64,
    /// `TrackType`: 1 video, 2 audio.
    pub track_type: u64,
    /// `CodecID`, such as `A_FLAC` or `A_PCM/INT/LIT`.
    pub codec_id: String,
    /// `CodecPrivate`, when the track has one.
    pub codec_private: Option<Vec<u8>>,
    /// `CodecDelay` in nanoseconds (0 when absent).
    pub codec_delay_ns: u64,
    /// `SeekPreRoll` in nanoseconds (0 when absent).
    pub seek_pre_roll_ns: u64,
    /// `FlagDefault` (true when absent, as the specification says).
    pub default: bool,
    /// `Name`, when present.
    pub name: Option<String>,
    /// `Language`, when present.
    pub language: Option<String>,
    /// `SamplingFrequency` of an audio track.
    pub sampling_frequency: Option<f64>,
    /// `Channels` of an audio track.
    pub channels: Option<u64>,
    /// `BitDepth` of an audio track.
    pub bit_depth: Option<u64>,
    /// `DefaultDuration` in nanoseconds, when present.
    pub default_duration_ns: Option<u64>,
    /// `PixelWidth` of a video track.
    pub pixel_width: Option<u64>,
    /// `PixelHeight` of a video track.
    pub pixel_height: Option<u64>,
    /// The `Colour` of a video track as H.273 codes, when present.
    pub colour: Option<MatroskaColour>,
}

/// A video track's `Colour`: H.273 codes, and the range (1 broadcast,
/// 2 full). Each is `None` when absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MatroskaColour {
    /// `MatrixCoefficients`.
    pub matrix: Option<u64>,
    /// `Range`.
    pub range: Option<u64>,
    /// `TransferCharacteristics`.
    pub transfer: Option<u64>,
    /// `Primaries`.
    pub primaries: Option<u64>,
}

/// One block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatroskaBlock {
    /// Track number.
    pub track: u64,
    /// Presentation time in ticks: the cluster's time plus the block's
    /// offset.
    pub time: i64,
    /// Whether a `SimpleBlock` is flagged as a keyframe; `false` for a
    /// `Block` in a `BlockGroup`.
    pub keyframe: bool,
    /// `DiscardPadding` of its `BlockGroup`, in nanoseconds: how much of
    /// what the block decodes to is left out at its end. 0 without one.
    pub discard_padding_ns: i64,
    /// Where the payload is in the scanned data.
    pub payload: Range<usize>,
}

fn malformed(reason: impl Into<String>) -> ScanError {
    ScanError::Malformed(reason.into())
}

/// An element header: its ID (length marker kept), its data size (`None`
/// when unknown) and where its data starts.
struct Header {
    id: u32,
    size: Option<u64>,
    data_at: usize,
}

/// A variable-length integer at `at`: its length and its value with the
/// marker removed, or `None` when the data ends first. The first byte 0
/// is malformed.
fn vint(data: &[u8], at: usize) -> Result<Option<(usize, u64)>, ScanError> {
    let Some(&first) = data.get(at) else {
        return Ok(None);
    };
    if first == 0 {
        return Err(malformed(format!("bad variable-length integer at {at}")));
    }
    let len = first.leading_zeros() as usize + 1;
    let Some(bytes) = data.get(at..at + len) else {
        return Ok(None);
    };
    let value = bytes
        .iter()
        .fold(0_u64, |value, &byte| (value << 8) | u64::from(byte));
    Ok(Some((len, value & ((1 << (7 * len)) - 1))))
}

/// The header at `at`, or `None` when the data ends inside it.
fn header(data: &[u8], at: usize) -> Result<Option<Header>, ScanError> {
    let Some((id_len, _)) = vint(data, at)? else {
        return Ok(None);
    };
    if id_len > 4 {
        return Err(malformed(format!("element ID longer than 4 bytes at {at}")));
    }
    let id = data[at..at + id_len]
        .iter()
        .fold(0_u32, |id, &byte| (id << 8) | u32::from(byte));
    let Some((size_len, size)) = vint(data, at + id_len)? else {
        return Ok(None);
    };
    let unknown = size == (1 << (7 * size_len)) - 1;
    Ok(Some(Header {
        id,
        size: (!unknown).then_some(size),
        data_at: at + id_len + size_len,
    }))
}

/// The children of a master element whose data is `data`: ID and data.
/// Every child has a known size and ends inside `data`.
fn children(data: &[u8]) -> Result<Vec<(u32, &[u8])>, ScanError> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let child = header(data, at)?.ok_or_else(|| malformed("child cut short"))?;
        let size = child
            .size
            .ok_or_else(|| malformed(format!("child {:#X} of unknown size", child.id)))?;
        let end = usize::try_from(size)
            .ok()
            .and_then(|size| child.data_at.checked_add(size))
            .filter(|&end| end <= data.len())
            .ok_or_else(|| malformed(format!("child {:#X} overruns its parent", child.id)))?;
        out.push((child.id, &data[child.data_at..end]));
        at = end;
    }
    Ok(out)
}

fn unsigned(data: &[u8]) -> Result<u64, ScanError> {
    if data.len() > 8 {
        return Err(malformed("unsigned integer longer than 8 bytes"));
    }
    Ok(data
        .iter()
        .fold(0_u64, |value, &byte| (value << 8) | u64::from(byte)))
}

fn float(data: &[u8]) -> Result<f64, ScanError> {
    match data.len() {
        0 => Ok(0.0),
        4 => Ok(f64::from(f32::from_be_bytes(
            data.try_into().unwrap_or_default(),
        ))),
        8 => Ok(f64::from_be_bytes(data.try_into().unwrap_or_default())),
        len => Err(malformed(format!("float of {len} bytes"))),
    }
}

fn text(data: &[u8]) -> String {
    let end = data
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(data.len());
    String::from_utf8_lossy(&data[..end]).into_owned()
}

fn track_entry(data: &[u8]) -> Result<MatroskaTrack, ScanError> {
    let mut track = MatroskaTrack {
        default: true,
        ..MatroskaTrack::default()
    };
    for (id, value) in children(data)? {
        match id {
            TRACK_NUMBER => track.number = unsigned(value)?,
            TRACK_TYPE => track.track_type = unsigned(value)?,
            CODEC_ID => track.codec_id = text(value),
            CODEC_PRIVATE => track.codec_private = Some(value.to_vec()),
            CODEC_DELAY => track.codec_delay_ns = unsigned(value)?,
            SEEK_PRE_ROLL => track.seek_pre_roll_ns = unsigned(value)?,
            FLAG_DEFAULT => track.default = unsigned(value)? != 0,
            NAME => track.name = Some(text(value)),
            LANGUAGE => track.language = Some(text(value)),
            DEFAULT_DURATION => track.default_duration_ns = Some(unsigned(value)?),
            VIDEO => {
                for (id, value) in children(value)? {
                    match id {
                        PIXEL_WIDTH => track.pixel_width = Some(unsigned(value)?),
                        PIXEL_HEIGHT => track.pixel_height = Some(unsigned(value)?),
                        COLOUR => track.colour = Some(colour(value)?),
                        _ => {}
                    }
                }
            }
            AUDIO => {
                for (id, value) in children(value)? {
                    match id {
                        SAMPLING_FREQUENCY => track.sampling_frequency = Some(float(value)?),
                        CHANNELS => track.channels = Some(unsigned(value)?),
                        BIT_DEPTH => track.bit_depth = Some(unsigned(value)?),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(track)
}

fn colour(data: &[u8]) -> Result<MatroskaColour, ScanError> {
    let mut colour = MatroskaColour::default();
    for (id, value) in children(data)? {
        match id {
            MATRIX_COEFFICIENTS => colour.matrix = Some(unsigned(value)?),
            RANGE => colour.range = Some(unsigned(value)?),
            TRANSFER_CHARACTERISTICS => colour.transfer = Some(unsigned(value)?),
            PRIMARIES => colour.primaries = Some(unsigned(value)?),
            _ => {}
        }
    }
    Ok(colour)
}

/// A block's track, time offset and flags, and where its payload starts
/// in `data` (the block element's data, which starts at `base`).
fn block(
    data: &[u8],
    base: usize,
    cluster_time: i64,
    simple: bool,
) -> Result<MatroskaBlock, ScanError> {
    block_head(data, base, data.len(), cluster_time, simple)
}

/// [`block`] from the first bytes `head` of a block element whose data,
/// `len` bytes long, starts at `base`.
fn block_head(
    head: &[u8],
    base: usize,
    len: usize,
    cluster_time: i64,
    simple: bool,
) -> Result<MatroskaBlock, ScanError> {
    let (number_len, track) = vint(head, 0)?.ok_or_else(|| malformed("block cut short"))?;
    let fields = head
        .get(number_len..number_len + 3)
        .filter(|_| number_len + 3 <= len)
        .ok_or_else(|| malformed("block cut short"))?;
    let offset = i16::from_be_bytes([fields[0], fields[1]]);
    let flags = fields[2];
    if flags & 0x06 != 0 {
        return Err(malformed("laced blocks are not read"));
    }
    Ok(MatroskaBlock {
        track,
        time: cluster_time + i64::from(offset),
        keyframe: simple && flags & 0x80 != 0,
        discard_padding_ns: 0,
        payload: base + number_len + 3..base + len,
    })
}

/// A signed integer element's value.
fn signed(data: &[u8]) -> Result<i64, ScanError> {
    let value = unsigned(data)?;
    // Extend the sign of the bytes given; an empty element is 0.
    let unused = 64 - 8 * u32::try_from(data.len()).unwrap_or(8);
    Ok(match unused {
        64 => 0,
        unused => (value << unused).cast_signed() >> unused,
    })
}

/// Whether `id` is a level 1 element: it ends a cluster of unknown size.
fn is_level_1(id: u32) -> bool {
    matches!(
        id,
        CLUSTER | CUES | INFO | TRACKS | SEEK_HEAD | TAGS | CHAPTERS | ATTACHMENTS
    )
}

/// Read the document type, the tracks and the blocks of the Matroska or
/// WebM file `data`, up to its last whole element.
///
/// # Errors
///
/// [`ScanError::Malformed`] when the data does not start with a whole
/// EBML header and a `Segment`, or an element read is malformed.
pub fn scan_matroska(data: &[u8]) -> Result<MatroskaScan, ScanError> {
    let ebml = header(data, 0)?
        .filter(|ebml| ebml.id == EBML)
        .ok_or_else(|| malformed("no EBML header"))?;
    let ebml_end = ebml
        .size
        .and_then(|size| usize::try_from(size).ok())
        .map(|size| ebml.data_at + size)
        .filter(|&end| end <= data.len())
        .ok_or_else(|| malformed("EBML header cut short"))?;
    let mut scan = MatroskaScan {
        timestamp_scale_ns: 1_000_000,
        ..MatroskaScan::default()
    };
    for (id, value) in children(&data[ebml.data_at..ebml_end])? {
        if id == DOC_TYPE {
            scan.doc_type = text(value);
        }
    }
    let segment = header(data, ebml_end)?
        .filter(|segment| segment.id == SEGMENT)
        .ok_or_else(|| malformed("no Segment after the EBML header"))?;
    let end = segment
        .size
        .and_then(|size| usize::try_from(size).ok())
        .map_or(data.len(), |size| {
            segment.data_at.saturating_add(size).min(data.len())
        });
    let mut at = segment.data_at;
    // The cluster being read, when its size is unknown: its time.
    let mut open_cluster: Option<i64> = None;
    scan.readable_len = at;
    while at < end {
        let Some(element) = header(data, at)? else {
            break;
        };
        if let Some(cluster_time) = open_cluster {
            if is_level_1(element.id) {
                open_cluster = None;
            } else {
                // A child of a cluster of unknown size.
                let Some(child_end) = element_end(&element, end) else {
                    break;
                };
                let value = &data[element.data_at..child_end];
                let time =
                    cluster_child(&mut scan, element.id, value, element.data_at, cluster_time)?;
                open_cluster = Some(time);
                at = child_end;
                scan.readable_len = at;
                continue;
            }
        }
        if element.id == CLUSTER && element.size.is_none() {
            open_cluster = Some(0);
            at = element.data_at;
            scan.readable_len = at;
            continue;
        }
        let Some(stop) = element_end(&element, end) else {
            break;
        };
        level_1(
            &mut scan,
            element.id,
            &data[element.data_at..stop],
            element.data_at,
        )?;
        at = stop;
        scan.readable_len = at;
    }
    Ok(scan)
}

/// Why [`scan_matroska_reader`] stopped.
#[derive(Debug)]
pub enum MatroskaReadError {
    /// Reading failed.
    Io(io::Error),
    /// The file is not Matroska, or an element read is malformed.
    Scan(ScanError),
    /// An element to read is longer than the limit given.
    TooLarge,
}

impl std::fmt::Display for MatroskaReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "reading failed ({})", error.kind()),
            Self::Scan(error) => write!(f, "{error}"),
            Self::TooLarge => f.write_str("an element is too large to read"),
        }
    }
}

impl std::error::Error for MatroskaReadError {}

impl From<io::Error> for MatroskaReadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ScanError> for MatroskaReadError {
    fn from(error: ScanError) -> Self {
        Self::Scan(error)
    }
}

/// The header of the element at `at`, read from `input`; `None` when the
/// file ends (at `limit`) inside it. Its data position is absolute.
fn read_header<R: Read + Seek>(
    input: &mut R,
    at: u64,
    limit: u64,
) -> Result<Option<Header>, MatroskaReadError> {
    // An ID of 4 bytes and a size of 8 at most.
    let len = usize::try_from(limit.saturating_sub(at).min(12)).unwrap_or(12);
    let mut bytes = [0; 12];
    input.seek(SeekFrom::Start(at))?;
    input.read_exact(&mut bytes[..len])?;
    let Some(found) = header(&bytes[..len], 0)? else {
        return Ok(None);
    };
    let at = usize::try_from(at).map_err(|_| MatroskaReadError::TooLarge)?;
    Ok(Some(Header {
        data_at: at + found.data_at,
        ..found
    }))
}

/// The data of `element`, which ends at `end`.
fn read_data<R: Read + Seek>(
    input: &mut R,
    element: &Header,
    end: usize,
    max: u64,
) -> Result<Vec<u8>, MatroskaReadError> {
    let len = end - element.data_at;
    if len as u64 > max {
        return Err(MatroskaReadError::TooLarge);
    }
    let mut data = vec![0; len];
    input.seek(SeekFrom::Start(element.data_at as u64))?;
    input.read_exact(&mut data)?;
    Ok(data)
}

/// The block whose element data runs from `data_at` to `end`, read from
/// its first bytes only: the track number (8 bytes at most), the time
/// offset and the flags. The payload is not read.
fn read_block<R: Read + Seek>(
    input: &mut R,
    data_at: usize,
    end: usize,
    cluster_time: i64,
    simple: bool,
) -> Result<MatroskaBlock, MatroskaReadError> {
    let mut head = [0; 11];
    let len = (end - data_at).min(head.len());
    input.seek(SeekFrom::Start(data_at as u64))?;
    input.read_exact(&mut head[..len])?;
    Ok(block_head(
        &head[..len],
        data_at,
        end - data_at,
        cluster_time,
        simple,
    )?)
}

/// [`cluster_child`] on the child `element` of a cluster whose time is
/// `time`, ending at `end`, read from `input`: a `Timestamp` is read, a
/// block's head only, and other children not at all.
fn read_cluster_child<R: Read + Seek>(
    input: &mut R,
    scan: &mut MatroskaScan,
    element: &Header,
    end: usize,
    time: i64,
    max_element: u64,
) -> Result<i64, MatroskaReadError> {
    match element.id {
        TIMESTAMP => {
            let value = read_data(input, element, end, max_element)?;
            Ok(cluster_child(
                scan,
                TIMESTAMP,
                &value,
                element.data_at,
                time,
            )?)
        }
        SIMPLE_BLOCK => {
            let block = read_block(input, element.data_at, end, time, true)?;
            scan.blocks.push(block);
            Ok(time)
        }
        BLOCK_GROUP => {
            let mut at = element.data_at;
            let blocks = scan.blocks.len();
            let mut padding = 0;
            while at < end {
                let child = read_header(input, at as u64, end as u64)?
                    .ok_or_else(|| malformed("block group child cut short"))?;
                let child_end = element_end(&child, end)
                    .ok_or_else(|| malformed("block group child overruns its group"))?;
                if child.id == BLOCK {
                    let block = read_block(input, child.data_at, child_end, time, false)?;
                    scan.blocks.push(block);
                } else if child.id == DISCARD_PADDING {
                    padding = signed(&read_data(input, &child, child_end, max_element)?)?;
                }
                at = child_end;
            }
            for block in &mut scan.blocks[blocks..] {
                block.discard_padding_ns = padding;
            }
            Ok(time)
        }
        _ => Ok(time),
    }
}

/// [`scan_matroska`] on a file read through `input`, without loading it:
/// the header elements are read whole, and of each cluster only the
/// element headers, the `Timestamp` and the first bytes of each block;
/// block payloads are given as ranges of the file and never read, and
/// `Cues`, `Tags` and other elements are skipped unread. No element longer
/// than `max_element` bytes is read whole.
///
/// # Errors
///
/// [`MatroskaReadError::Scan`] as [`scan_matroska`] says,
/// [`MatroskaReadError::TooLarge`] for an element to read past
/// `max_element`, or a read error.
pub fn scan_matroska_reader<R: Read + Seek>(
    input: &mut R,
    max_element: u64,
) -> Result<MatroskaScan, MatroskaReadError> {
    let file_len = input.seek(SeekFrom::End(0))?;
    let limit = usize::try_from(file_len).map_err(|_| MatroskaReadError::TooLarge)?;
    let ebml = read_header(input, 0, file_len)?
        .filter(|ebml| ebml.id == EBML)
        .ok_or_else(|| malformed("no EBML header"))?;
    let ebml_end = element_end(&ebml, limit).ok_or_else(|| malformed("EBML header cut short"))?;
    let mut scan = MatroskaScan {
        timestamp_scale_ns: 1_000_000,
        ..MatroskaScan::default()
    };
    for (id, value) in children(&read_data(input, &ebml, ebml_end, max_element)?)? {
        if id == DOC_TYPE {
            scan.doc_type = text(value);
        }
    }
    let segment = read_header(input, ebml_end as u64, file_len)?
        .filter(|segment| segment.id == SEGMENT)
        .ok_or_else(|| malformed("no Segment after the EBML header"))?;
    let end = segment
        .size
        .and_then(|size| usize::try_from(size).ok())
        .map_or(limit, |size| {
            segment.data_at.saturating_add(size).min(limit)
        });
    let mut at = segment.data_at;
    let mut open_cluster: Option<i64> = None;
    scan.readable_len = at;
    while at < end {
        let Some(element) = read_header(input, at as u64, end as u64)? else {
            break;
        };
        if let Some(cluster_time) = open_cluster {
            if is_level_1(element.id) {
                open_cluster = None;
            } else {
                let Some(child_end) = element_end(&element, end) else {
                    break;
                };
                let time = read_cluster_child(
                    input,
                    &mut scan,
                    &element,
                    child_end,
                    cluster_time,
                    max_element,
                )?;
                open_cluster = Some(time);
                at = child_end;
                scan.readable_len = at;
                continue;
            }
        }
        if element.id == CLUSTER && element.size.is_none() {
            open_cluster = Some(0);
            at = element.data_at;
            scan.readable_len = at;
            continue;
        }
        let Some(stop) = element_end(&element, end) else {
            break;
        };
        if element.id == CLUSTER {
            let mut child_at = element.data_at;
            let mut time = 0;
            while child_at < stop {
                let child = read_header(input, child_at as u64, stop as u64)?
                    .ok_or_else(|| malformed("cluster child cut short"))?;
                let child_end = element_end(&child, stop)
                    .ok_or_else(|| malformed("cluster child overruns the cluster"))?;
                time = read_cluster_child(input, &mut scan, &child, child_end, time, max_element)?;
                child_at = child_end;
            }
        } else if matches!(element.id, INFO | TRACKS) {
            let value = read_data(input, &element, stop, max_element)?;
            level_1(&mut scan, element.id, &value, element.data_at)?;
        }
        at = stop;
        scan.readable_len = at;
    }
    Ok(scan)
}

/// Read a level 1 element of known size whose data `value` starts at
/// `base` in the scanned data: the `Info`, the `Tracks` or a cluster.
fn level_1(scan: &mut MatroskaScan, id: u32, value: &[u8], base: usize) -> Result<(), ScanError> {
    match id {
        INFO => {
            for (id, value) in children(value)? {
                match id {
                    TIMESTAMP_SCALE => scan.timestamp_scale_ns = unsigned(value)?,
                    DURATION => scan.duration_ticks = Some(float(value)?),
                    // A date of another size than 8 bytes says nothing.
                    DATE_UTC => {
                        scan.created = <[u8; 8]>::try_from(value)
                            .ok()
                            .and_then(|nanos| time_of_date_utc(i64::from_be_bytes(nanos)));
                    }
                    _ => {}
                }
            }
        }
        TRACKS => {
            for (id, value) in children(value)? {
                if id == TRACK_ENTRY {
                    scan.tracks.push(track_entry(value)?);
                }
            }
        }
        CLUSTER => {
            let mut time = 0;
            let mut child_at = 0;
            while child_at < value.len() {
                let child =
                    header(value, child_at)?.ok_or_else(|| malformed("cluster child cut short"))?;
                let child_end = element_end(&child, value.len())
                    .ok_or_else(|| malformed("cluster child overruns the cluster"))?;
                time = cluster_child(
                    scan,
                    child.id,
                    &value[child.data_at..child_end],
                    base + child.data_at,
                    time,
                )?;
                child_at = child_end;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Where an element of known size ends, when it ends by `limit`.
fn element_end(element: &Header, limit: usize) -> Option<usize> {
    let size = usize::try_from(element.size?).ok()?;
    element
        .data_at
        .checked_add(size)
        .filter(|&end| end <= limit)
}

/// Read one child of a cluster whose time is `time`; the cluster time
/// after it (a `Timestamp` changes it). `base` is where `value` starts in
/// the scanned data.
fn cluster_child(
    scan: &mut MatroskaScan,
    id: u32,
    value: &[u8],
    base: usize,
    time: i64,
) -> Result<i64, ScanError> {
    match id {
        TIMESTAMP => {
            return i64::try_from(unsigned(value)?)
                .map_err(|_| malformed("cluster time out of range"))
        }
        SIMPLE_BLOCK => scan.blocks.push(block(value, base, time, true)?),
        BLOCK_GROUP => {
            let mut child_at = 0;
            let blocks = scan.blocks.len();
            let mut padding = 0;
            while child_at < value.len() {
                let child = header(value, child_at)?
                    .ok_or_else(|| malformed("block group child cut short"))?;
                let child_end = element_end(&child, value.len())
                    .ok_or_else(|| malformed("block group child overruns its group"))?;
                if child.id == BLOCK {
                    scan.blocks.push(block(
                        &value[child.data_at..child_end],
                        base + child.data_at,
                        time,
                        false,
                    )?);
                } else if child.id == DISCARD_PADDING {
                    padding = signed(&value[child.data_at..child_end])?;
                }
                child_at = child_end;
            }
            for block in &mut scan.blocks[blocks..] {
                block.discard_padding_ns = padding;
            }
        }
        _ => {}
    }
    Ok(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_length_integers_drop_their_marker() {
        assert_eq!(vint(&[0x81], 0).unwrap(), Some((1, 1)));
        assert_eq!(vint(&[0x40, 0x7F], 0).unwrap(), Some((2, 127)));
        assert_eq!(vint(&[0x40], 0).unwrap(), None, "cut short");
        assert!(vint(&[0x00], 0).is_err());
    }

    #[test]
    fn signed_integers_keep_their_sign_in_any_length() {
        assert_eq!(signed(&[]).unwrap(), 0);
        assert_eq!(signed(&[0x05]).unwrap(), 5);
        assert_eq!(signed(&[0xFF, 0x00]).unwrap(), -256);
        assert_eq!(signed(&12_979_167_i64.to_be_bytes()).unwrap(), 12_979_167);
        assert!(signed(&[0; 9]).is_err());
    }

    #[test]
    fn data_that_is_not_matroska_is_refused() {
        assert!(scan_matroska(b"").is_err());
        assert!(scan_matroska(b"\x00\x00\x00\x18ftypisom").is_err());
    }
}
