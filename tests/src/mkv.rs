//! A small Matroska and WebM reader for tests: the EBML header, the
//! elements of the segment, the track entries, every `SimpleBlock` of
//! every cluster and the cue points, so a test can check a file the muxer
//! wrote without ffprobe.
//!
//! It is written apart from the writer (its own element IDs and number
//! decoding) so the two do not share a mistake. It reads elements of
//! unknown size (a cluster ends at the next top-level element) and files
//! cut anywhere: a block or element cut short is left out and the file is
//! marked truncated. It reads what `openrecord-muxing` writes, not every
//! Matroska file (no lacing; a `BlockGroup` for the last packet of an
//! Opus track, ADR-0310).

use std::fmt::Write as _;

/// Element IDs this reader knows, with their length marker.
mod id {
    pub const EBML: u32 = 0x1A45_DFA3;
    pub const DOC_TYPE: u32 = 0x4282;
    pub const DOC_TYPE_VERSION: u32 = 0x4287;
    pub const DOC_TYPE_READ_VERSION: u32 = 0x4285;
    pub const SEGMENT: u32 = 0x1853_8067;
    pub const SEEK_HEAD: u32 = 0x114D_9B74;
    pub const SEEK: u32 = 0x4DBB;
    pub const SEEK_ID: u32 = 0x53AB;
    pub const SEEK_POSITION: u32 = 0x53AC;
    pub const INFO: u32 = 0x1549_A966;
    pub const TIMESTAMP_SCALE: u32 = 0x002A_D7B1;
    pub const DURATION: u32 = 0x4489;
    pub const MUXING_APP: u32 = 0x4D80;
    pub const TRACKS: u32 = 0x1654_AE6B;
    pub const TRACK_ENTRY: u32 = 0xAE;
    pub const TRACK_NUMBER: u32 = 0xD7;
    pub const TRACK_UID: u32 = 0x73C5;
    pub const TRACK_TYPE: u32 = 0x83;
    pub const FLAG_DEFAULT: u32 = 0x88;
    pub const FLAG_LACING: u32 = 0x9C;
    pub const DEFAULT_DURATION: u32 = 0x0023_E383;
    pub const NAME: u32 = 0x536E;
    pub const LANGUAGE: u32 = 0x0022_B59C;
    pub const CODEC_ID: u32 = 0x86;
    pub const CODEC_PRIVATE: u32 = 0x63A2;
    pub const CODEC_DELAY: u32 = 0x56AA;
    pub const SEEK_PRE_ROLL: u32 = 0x56BB;
    pub const VIDEO: u32 = 0xE0;
    pub const PIXEL_WIDTH: u32 = 0xB0;
    pub const PIXEL_HEIGHT: u32 = 0xBA;
    pub const COLOUR: u32 = 0x55B0;
    pub const MATRIX_COEFFICIENTS: u32 = 0x55B1;
    pub const RANGE: u32 = 0x55B9;
    pub const TRANSFER_CHARACTERISTICS: u32 = 0x55BA;
    pub const PRIMARIES: u32 = 0x55BB;
    pub const AUDIO: u32 = 0xE1;
    pub const SAMPLING_FREQUENCY: u32 = 0xB5;
    pub const CHANNELS: u32 = 0x9F;
    pub const CLUSTER: u32 = 0x1F43_B675;
    pub const TIMESTAMP: u32 = 0xE7;
    pub const SIMPLE_BLOCK: u32 = 0xA3;
    pub const BLOCK_GROUP: u32 = 0xA0;
    pub const BLOCK: u32 = 0xA1;
    pub const DISCARD_PADDING: u32 = 0x75A2;
    pub const CUES: u32 = 0x1C53_BB6B;
    pub const CUE_POINT: u32 = 0xBB;
    pub const CUE_TIME: u32 = 0xB3;
    pub const CUE_TRACK_POSITIONS: u32 = 0xB7;
    pub const CUE_TRACK: u32 = 0xF7;
    pub const CUE_CLUSTER_POSITION: u32 = 0xF1;
    pub const VOID: u32 = 0xEC;
    /// Top-level elements of a segment besides those above: they end a
    /// cluster of unknown size.
    pub const TAGS: u32 = 0x1254_C367;
    pub const ATTACHMENTS: u32 = 0x1941_A469;
    pub const CHAPTERS: u32 = 0x1043_A770;
}

/// One track entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    /// `TrackNumber`.
    pub number: u64,
    /// `TrackUID`.
    pub uid: u64,
    /// `TrackType`: 1 video, 2 audio.
    pub kind: u64,
    /// `CodecID`.
    pub codec_id: String,
    /// `CodecPrivate`, empty when absent.
    pub codec_private: Vec<u8>,
    /// `FlagDefault` (1 when absent).
    pub default: bool,
    /// `FlagLacing` (1 when absent).
    pub lacing: bool,
    /// `Language` ("eng" when absent).
    pub language: String,
    /// `Name`, empty when absent.
    pub name: String,
    /// `DefaultDuration` in nanoseconds.
    pub default_duration: Option<u64>,
    /// `CodecDelay` in nanoseconds (0 when absent).
    pub codec_delay: u64,
    /// `SeekPreRoll` in nanoseconds (0 when absent).
    pub seek_pre_roll: u64,
    /// `PixelWidth` and `PixelHeight`.
    pub pixels: Option<(u64, u64)>,
    /// `Colour`: matrix coefficients, range, transfer characteristics,
    /// primaries.
    pub colour: Option<(u64, u64, u64, u64)>,
    /// `SamplingFrequency`.
    pub sampling_frequency: Option<f64>,
    /// `Channels`.
    pub channels: Option<u64>,
}

/// One `SimpleBlock`, or the `Block` of a `BlockGroup`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Track number.
    pub track: u64,
    /// Cluster time plus the block's offset, in segment ticks.
    pub time: i64,
    /// The block's offset from its cluster.
    pub offset: i16,
    /// Keyframe flag.
    pub keyframe: bool,
    /// `DiscardPadding` of its `BlockGroup`, in nanoseconds; 0 without.
    pub discard_padding: u64,
    /// The frame.
    pub data: Vec<u8>,
}

/// One cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    /// Position of the cluster's ID in the segment's data.
    pub position: u64,
    /// Its data size; `None` when it says "unknown".
    pub size: Option<u64>,
    /// Its `Timestamp`.
    pub time: u64,
    /// Its blocks, in file order.
    pub blocks: Vec<Block>,
}

/// One cue point (one track position each, as the writer writes them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CuePoint {
    /// `CueTime`.
    pub time: u64,
    /// `CueTrack`.
    pub track: u64,
    /// `CueClusterPosition`.
    pub cluster_position: u64,
}

/// What a file holds.
#[derive(Debug, Clone, Default)]
pub struct File {
    /// `DocType`: "matroska" or "webm".
    pub doc_type: String,
    /// `DocTypeVersion` and `DocTypeReadVersion`.
    pub doc_type_versions: (u64, u64),
    /// The segment's data size; `None` when it says "unknown".
    pub segment_size: Option<u64>,
    /// Where the segment's data starts in the file.
    pub segment_start: u64,
    /// IDs of the segment's children, in order (`Void` included).
    pub layout: Vec<u32>,
    /// Positions (in the segment data) of the segment's children.
    pub positions: Vec<u64>,
    /// `SeekHead` entries: element ID and position.
    pub seeks: Vec<(u32, u64)>,
    /// `TimestampScale` (1,000,000 when absent).
    pub timestamp_scale: u64,
    /// `Duration`, in segment ticks.
    pub duration: Option<f64>,
    /// `MuxingApp`.
    pub muxing_app: String,
    /// Track entries.
    pub tracks: Vec<Track>,
    /// Clusters, every block of which was read whole.
    pub clusters: Vec<Cluster>,
    /// Cue points.
    pub cues: Vec<CuePoint>,
    /// Whether the file ends inside an element.
    pub truncated: bool,
}

impl File {
    /// Every block of track `number`, in file order.
    pub fn blocks(&self, number: u64) -> Vec<&Block> {
        self.clusters
            .iter()
            .flat_map(|cluster| &cluster.blocks)
            .filter(|block| block.track == number)
            .collect()
    }

    /// The track with number `number`.
    pub fn track(&self, number: u64) -> Option<&Track> {
        self.tracks.iter().find(|track| track.number == number)
    }
}

/// An element header: ID, data size (`None` for unknown) and header
/// length.
struct Header {
    id: u32,
    size: Option<u64>,
    len: usize,
}

/// The variable-length number at the start of `bytes`: its length and its
/// value without the marker. `None` when `bytes` is too short or the
/// first byte is 0.
fn vint(bytes: &[u8]) -> Option<(usize, u64)> {
    let first = *bytes.first()?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if bytes.len() < len {
        return None;
    }
    let mut value = u64::from(first) & ((1 << (8 - len)) - 1);
    for &byte in &bytes[1..len] {
        value = (value << 8) | u64::from(byte);
    }
    Some((len, value))
}

fn header(bytes: &[u8]) -> Option<Header> {
    let (id_len, _) = vint(bytes)?;
    if id_len > 4 {
        return None;
    }
    let id = bytes[..id_len]
        .iter()
        .fold(0_u32, |id, &byte| (id << 8) | u32::from(byte));
    let (size_len, size) = vint(&bytes[id_len..])?;
    let unknown = size == (1 << (7 * size_len)) - 1;
    Some(Header {
        id,
        size: (!unknown).then_some(size),
        len: id_len + size_len,
    })
}

fn unsigned(data: &[u8]) -> u64 {
    data.iter()
        .fold(0, |value, &byte| (value << 8) | u64::from(byte))
}

fn float(data: &[u8]) -> Option<f64> {
    match data.len() {
        4 => Some(f64::from(f32::from_be_bytes(data.try_into().ok()?))),
        8 => Some(f64::from_be_bytes(data.try_into().ok()?)),
        _ => None,
    }
}

fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(data)
        .trim_end_matches('\0')
        .to_owned()
}

/// The children of a master element whose data is `data`: ID and data.
/// Children must have known sizes and fit.
fn children(data: &[u8]) -> Result<Vec<(u32, &[u8])>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let head = header(&data[at..]).ok_or_else(|| format!("bad element header at {at}"))?;
        let size = head
            .size
            .ok_or_else(|| format!("element {:#X} of unknown size inside a master", head.id))?;
        let start = at + head.len;
        let end = start
            .checked_add(usize::try_from(size).map_err(|_| "size")?)
            .filter(|&end| end <= data.len())
            .ok_or_else(|| format!("element {:#X} runs past its parent", head.id))?;
        out.push((head.id, &data[start..end]));
        at = end;
    }
    Ok(out)
}

fn is_top_level(id: u32) -> bool {
    matches!(
        id,
        id::SEEK_HEAD
            | id::INFO
            | id::TRACKS
            | id::CLUSTER
            | id::CUES
            | id::TAGS
            | id::ATTACHMENTS
            | id::CHAPTERS
    )
}

fn read_track(data: &[u8]) -> Result<Track, String> {
    let mut track = Track {
        default: true,
        lacing: true,
        language: "eng".into(),
        ..Track::default()
    };
    for (child, data) in children(data)? {
        match child {
            id::TRACK_NUMBER => track.number = unsigned(data),
            id::TRACK_UID => track.uid = unsigned(data),
            id::TRACK_TYPE => track.kind = unsigned(data),
            id::CODEC_ID => track.codec_id = text(data),
            id::CODEC_PRIVATE => track.codec_private = data.to_vec(),
            id::FLAG_DEFAULT => track.default = unsigned(data) != 0,
            id::FLAG_LACING => track.lacing = unsigned(data) != 0,
            id::LANGUAGE => track.language = text(data),
            id::NAME => track.name = text(data),
            id::DEFAULT_DURATION => track.default_duration = Some(unsigned(data)),
            id::CODEC_DELAY => track.codec_delay = unsigned(data),
            id::SEEK_PRE_ROLL => track.seek_pre_roll = unsigned(data),
            id::VIDEO => {
                let (mut width, mut height) = (0, 0);
                for (child, data) in children(data)? {
                    match child {
                        id::PIXEL_WIDTH => width = unsigned(data),
                        id::PIXEL_HEIGHT => height = unsigned(data),
                        id::COLOUR => {
                            let mut colour = (2, 0, 2, 2);
                            for (child, data) in children(data)? {
                                match child {
                                    id::MATRIX_COEFFICIENTS => colour.0 = unsigned(data),
                                    id::RANGE => colour.1 = unsigned(data),
                                    id::TRANSFER_CHARACTERISTICS => colour.2 = unsigned(data),
                                    id::PRIMARIES => colour.3 = unsigned(data),
                                    _ => {}
                                }
                            }
                            track.colour = Some(colour);
                        }
                        _ => {}
                    }
                }
                track.pixels = Some((width, height));
            }
            id::AUDIO => {
                for (child, data) in children(data)? {
                    match child {
                        id::SAMPLING_FREQUENCY => track.sampling_frequency = float(data),
                        id::CHANNELS => track.channels = Some(unsigned(data)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(track)
}

/// A `SimpleBlock` or a `Block` without lacing.
fn read_block(data: &[u8], cluster_time: u64) -> Result<Block, String> {
    let (len, track) = vint(data).ok_or("block without a track number")?;
    let rest = &data[len..];
    if rest.len() < 3 {
        return Err("block header cut short".into());
    }
    let offset = i16::from_be_bytes([rest[0], rest[1]]);
    let flags = rest[2];
    if flags & 0x06 != 0 {
        return Err("laced block".into());
    }
    Ok(Block {
        track,
        time: i64::try_from(cluster_time).map_err(|_| "time")? + i64::from(offset),
        offset,
        keyframe: flags & 0x80 != 0,
        discard_padding: 0,
        data: rest[3..].to_vec(),
    })
}

/// Read a cluster starting at `at` in `bytes`; returns it and where the
/// next element starts. `truncated` is set when the file ends inside it.
fn read_cluster(
    bytes: &[u8],
    at: usize,
    head: &Header,
    segment_start: usize,
    truncated: &mut bool,
) -> Result<(Cluster, usize), String> {
    let data_start = at + head.len;
    let end = match head.size {
        Some(size) => {
            let end = data_start + usize::try_from(size).map_err(|_| "size")?;
            if end > bytes.len() {
                *truncated = true;
            }
            end.min(bytes.len())
        }
        None => bytes.len(),
    };
    let mut cluster = Cluster {
        position: (at - segment_start) as u64,
        size: head.size,
        time: 0,
        blocks: Vec::new(),
    };
    let mut seen_time = false;
    let mut pos = data_start;
    while pos < end {
        let Some(child) = header(&bytes[pos..end]) else {
            *truncated = true;
            pos = end;
            break;
        };
        if head.size.is_none() && is_top_level(child.id) {
            break;
        }
        let size = child.size.ok_or("unknown-size child of a cluster")?;
        let child_end = pos + child.len + usize::try_from(size).map_err(|_| "size")?;
        if child_end > end {
            *truncated = true;
            pos = end;
            break;
        }
        let data = &bytes[pos + child.len..child_end];
        match child.id {
            id::TIMESTAMP => {
                cluster.time = unsigned(data);
                seen_time = true;
            }
            id::SIMPLE_BLOCK => {
                if !seen_time {
                    return Err("block before the cluster timestamp".into());
                }
                cluster.blocks.push(read_block(data, cluster.time)?);
            }
            id::BLOCK_GROUP => {
                let parts = children(data)?;
                let part = |id| parts.iter().find(|(child, _)| *child == id);
                let (_, block) = part(id::BLOCK).ok_or("a BlockGroup without a Block")?;
                let mut block = read_block(block, cluster.time)?;
                block.discard_padding =
                    part(id::DISCARD_PADDING).map_or(0, |(_, data)| unsigned(data));
                cluster.blocks.push(block);
            }
            _ => {}
        }
        pos = child_end;
    }
    Ok((cluster, pos))
}

/// Read `bytes` as a Matroska or WebM file.
///
/// # Errors
///
/// The file does not start with an EBML header and a segment, or an
/// element is malformed (anything but being cut short).
pub fn read(bytes: &[u8]) -> Result<File, String> {
    let mut file = File {
        timestamp_scale: 1_000_000,
        ..File::default()
    };
    let ebml = header(bytes).ok_or("no EBML header")?;
    if ebml.id != id::EBML {
        return Err(format!("first element {:#X} is not EBML", ebml.id));
    }
    let ebml_end = ebml.len + usize::try_from(ebml.size.ok_or("EBML of unknown size")?).unwrap();
    for (child, data) in children(bytes.get(ebml.len..ebml_end).ok_or("EBML cut short")?)? {
        match child {
            id::DOC_TYPE => file.doc_type = text(data),
            id::DOC_TYPE_VERSION => file.doc_type_versions.0 = unsigned(data),
            id::DOC_TYPE_READ_VERSION => file.doc_type_versions.1 = unsigned(data),
            _ => {}
        }
    }
    let segment = header(&bytes[ebml_end..]).ok_or("no segment")?;
    if segment.id != id::SEGMENT {
        return Err(format!("{:#X} where the segment should be", segment.id));
    }
    let start = ebml_end + segment.len;
    file.segment_start = start as u64;
    file.segment_size = segment.size;
    let end = match segment.size {
        Some(size) => {
            let end = start + usize::try_from(size).unwrap();
            if end > bytes.len() {
                file.truncated = true;
            }
            end.min(bytes.len())
        }
        None => bytes.len(),
    };
    let mut at = start;
    while at < end {
        let Some(head) = header(&bytes[at..end]) else {
            file.truncated = true;
            break;
        };
        file.layout.push(head.id);
        file.positions.push((at - start) as u64);
        if head.id == id::CLUSTER {
            let (cluster, next) = read_cluster(bytes, at, &head, start, &mut file.truncated)?;
            file.clusters.push(cluster);
            at = next;
            continue;
        }
        let size = head
            .size
            .ok_or_else(|| format!("{:#X} of unknown size", head.id))?;
        let element_end = at + head.len + usize::try_from(size).unwrap();
        if element_end > end {
            file.truncated = true;
            break;
        }
        let data = &bytes[at + head.len..element_end];
        read_top_level(&mut file, head.id, data)?;
        at = element_end;
    }
    Ok(file)
}

/// Fill `file` from a top-level element of the segment other than a
/// cluster.
fn read_top_level(file: &mut File, element: u32, data: &[u8]) -> Result<(), String> {
    match element {
        id::SEEK_HEAD => {
            for (_, seek) in children(data)?.into_iter().filter(|(c, _)| *c == id::SEEK) {
                let mut entry = (0, 0);
                for (child, data) in children(seek)? {
                    match child {
                        id::SEEK_ID => entry.0 = u32::try_from(unsigned(data)).unwrap(),
                        id::SEEK_POSITION => entry.1 = unsigned(data),
                        _ => {}
                    }
                }
                file.seeks.push(entry);
            }
        }
        id::INFO => {
            for (child, data) in children(data)? {
                match child {
                    id::TIMESTAMP_SCALE => file.timestamp_scale = unsigned(data),
                    id::DURATION => file.duration = float(data),
                    id::MUXING_APP => file.muxing_app = text(data),
                    _ => {}
                }
            }
        }
        id::TRACKS => {
            for (child, data) in children(data)? {
                if child == id::TRACK_ENTRY {
                    file.tracks.push(read_track(data)?);
                }
            }
        }
        id::CUES => {
            for (_, point) in children(data)?
                .into_iter()
                .filter(|(c, _)| *c == id::CUE_POINT)
            {
                let mut cue = CuePoint {
                    time: 0,
                    track: 0,
                    cluster_position: 0,
                };
                for (child, data) in children(point)? {
                    match child {
                        id::CUE_TIME => cue.time = unsigned(data),
                        id::CUE_TRACK_POSITIONS => {
                            for (child, data) in children(data)? {
                                match child {
                                    id::CUE_TRACK => cue.track = unsigned(data),
                                    id::CUE_CLUSTER_POSITION => {
                                        cue.cluster_position = unsigned(data);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
                file.cues.push(cue);
            }
        }
        _ => {}
    }
    Ok(())
}

/// The four-letter-ish name of an element ID, for descriptions.
pub fn name(element: u32) -> &'static str {
    match element {
        id::SEEK_HEAD => "SeekHead",
        id::INFO => "Info",
        id::TRACKS => "Tracks",
        id::CLUSTER => "Cluster",
        id::CUES => "Cues",
        id::VOID => "Void",
        id::TAGS => "Tags",
        _ => "?",
    }
}

/// The element IDs a test refers to.
pub mod ids {
    pub use super::id::{CLUSTER, CUES, INFO, SEEK_HEAD, TRACKS, VOID};
}

/// A short description of `file`, for test output.
pub fn describe(file: &File) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} (v{}/{}), segment {:?} bytes, {} clusters, {} cues, duration {:?}{}",
        file.doc_type,
        file.doc_type_versions.0,
        file.doc_type_versions.1,
        file.segment_size,
        file.clusters.len(),
        file.cues.len(),
        file.duration,
        if file.truncated { ", truncated" } else { "" }
    );
    for track in &file.tracks {
        let _ = writeln!(
            out,
            "  track {} {}: {} blocks, private {} bytes, delay {} ns",
            track.number,
            track.codec_id,
            file.blocks(track.number).len(),
            track.codec_private.len(),
            track.codec_delay
        );
    }
    out
}
