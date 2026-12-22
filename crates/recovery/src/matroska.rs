//! Walking a Matroska or WebM recording without decoding it (ADR-0073).
//!
//! The muxing adapter's Matroska writer (ADR-0070) writes the EBML header,
//! one `Segment` holding a `SeekHead`, the `Info` and the `Tracks`, then
//! clusters of `SimpleBlock`s, then the `Cues` when it is finished. The
//! segment and every cluster start with an unknown size, filled in when
//! the sink can rewrite: a cluster's size when the next one starts, the
//! segment's at the end. Its checkpoint ends on a closed cluster.
//!
//! The walker reads element headers and the first bytes of each block,
//! and seeks over block data. It holds in memory the `Info` and `Tracks`
//! data (under the init cap), per-track totals, the boundaries its caller
//! asks to keep and, only when asked ([`WalkOptions::collect`]), one cue
//! point per keyframe cluster and one entry per cluster of unknown size,
//! which a copy needs.
//!
//! A cluster is complete when it ends where its known size says, or, of
//! unknown size, where the next level 1 element starts or the segment
//! ends. A cluster of unknown size that runs to the end of the file, or
//! to bytes cut too short to tell, is not known to be complete, since
//! nothing in the file says the writer had closed it: it counts as cut,
//! unless the caller keeps a boundary there ([`Keep`]). The scan keeps
//! the end of the journal's durable record, which is a cluster the writer
//! closed and synced; a repair and a validation keep the boundary the
//! scan found. Nothing else vouches for a cluster.
//!
//! What the walker checks: the EBML header names `matroska` or `webm`;
//! the `Info` and the `Tracks` (1 to [`MAX_TRACKS`] entries with distinct
//! numbers) come before the first cluster; each cluster starts with its
//! `Timestamp`, holds `SimpleBlock`s without lacing of declared tracks,
//! and fits its parent; after the clusters come only the `Cues` and other
//! level 1 elements, which end the clusters. Times are counted in
//! nanoseconds; a track's duration is the end of its latest block: its
//! time, minus its `CodecDelay`, plus its `DefaultDuration` or, without
//! one, the time since its previous block.

use std::io::{self, Read, Seek, SeekFrom};

use openrecord_application::ports::recovery::{Defect, TrackKind};

use crate::ebml::{
    children, id, is_top_level, read_element, unsigned, vint, Child, Element, ElementRead,
};
use crate::walk::{
    cancelled_error, Boundary, Format, HeaderFailure, Init, Keep, Stop, Track, TrackTotals, Walk,
    WalkLimits, WalkOptions, WalkOutcome, MAX_TRACKS,
};

mod copy;
#[cfg(test)]
mod tests;

pub(crate) use copy::plan;

/// Ticks per second of the per-track totals: nanoseconds.
const NANOS: u32 = 1_000_000_000;

/// What the writer puts in `MuxingApp` and `WritingApp`.
const OUR_APP: &[u8] = b"Open Record";

/// The `TimestampScale` when the `Info` has none: milliseconds.
const DEFAULT_SCALE: u64 = 1_000_000;

/// A cluster a copy gives a cue point: one that starts with a keyframe of
/// the first track, as the writer's do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CuePoint {
    /// The cluster's `Timestamp`.
    pub time: u64,
    /// Offset of the cluster's ID in the file.
    pub cluster_at: u64,
    /// Offset just past the cluster.
    pub cluster_end: u64,
}

/// A complete cluster whose 8-byte size field says "unknown", which a
/// copy fills in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpenCluster {
    /// Offset of its size field.
    pub size_at: u64,
    /// Offset just past the cluster.
    pub end: u64,
}

/// Where the parts of a Matroska file a copy rewrites sit, with the
/// clusters' cue points and unknown sizes when the walk collected them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    /// The EBML header says `webm` rather than `matroska`.
    pub webm: bool,
    /// The `Info` names Open Record as its muxing application.
    pub ours: bool,
    /// Nanoseconds per tick of the segment's times.
    pub timestamp_scale: u64,
    /// Where the segment's data starts: positions in the `SeekHead` and
    /// the `Cues` count from here.
    pub segment_data_start: u64,
    /// Where the segment's size field starts, when it takes 8 bytes and
    /// can be rewritten in place.
    pub segment_size_at: Option<u64>,
    /// The first `SeekHead` and the `Void`s right after it: room for a
    /// new one, from its start to its end.
    pub seek_room: Option<(u64, u64)>,
    /// Offset of the `Info`.
    pub info_at: u64,
    /// Offset of the `Tracks`.
    pub tracks_at: u64,
    /// The `Info`'s `Duration`, or else its first `Void`: room for a new
    /// `Duration`, from its start to its end.
    pub duration_room: Option<(u64, u64)>,
    /// Number of the first track, which the cue points name.
    pub lead_track: u64,
    /// Cue points of the complete clusters, when collected.
    pub cues: Vec<CuePoint>,
    /// Complete clusters of unknown 8-byte size, when collected.
    pub open_clusters: Vec<OpenCluster>,
    /// The walk collected the cue points and unknown sizes.
    pub collected: bool,
}

/// What the walker needs of a track entry besides [`Track`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Timing {
    number: u64,
    /// `DefaultDuration`, in nanoseconds.
    default_duration: Option<u64>,
    /// `CodecDelay`, in nanoseconds.
    codec_delay: u64,
}

/// The parsed header: everything before the first cluster.
struct Header {
    layout: Layout,
    tracks: Vec<Track>,
    timings: Vec<Timing>,
    /// Offset of the first cluster, or where the header ends.
    init_end: u64,
    /// Where the segment ends, when its size is known.
    segment_end: Option<u64>,
}

type HeaderResult<T> = Result<T, HeaderFailure>;

/// Walk the `len` first bytes of `source`, a file starting with the EBML
/// magic, as `options` say. Checksums and salvage do not apply. Only I/O
/// errors are errors; every malformed input is an outcome.
pub(crate) fn walk<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
    options: WalkOptions<'_>,
) -> io::Result<WalkOutcome> {
    let header = match read_header_part(source, len, limits)? {
        Ok(header) => header,
        Err(failure) => return Ok(WalkOutcome::Header(failure)),
    };
    let WalkOptions {
        keep,
        progress,
        collect,
        ..
    } = options;
    let Header {
        mut layout,
        tracks,
        timings,
        init_end,
        segment_end,
    } = header;
    let mut progress = progress;
    if let Some(progress) = progress.as_mut() {
        if !progress(init_end) {
            return Err(cancelled_error());
        }
    }
    let init_boundary = Boundary {
        end: init_end,
        fragments: 0,
        tracks: vec![TrackTotals::default(); tracks.len()],
    };
    let mut clusters = Clusters {
        source,
        len,
        segment_end,
        keep,
        collect,
        collect_limit: collect_limit(limits),
        progress,
        timings: &timings,
        layout: &mut layout,
        end: init_end,
        fragments: 0,
        totals: init_boundary.tracks.clone(),
        previous: vec![None; tracks.len()],
        boundaries: vec![init_boundary],
        closed: false,
        has_index: false,
    };
    let stop = clusters.run(init_end)?;
    clusters.layout.collected = collect;
    if clusters.boundaries.last().map(|boundary| boundary.end) != Some(clusters.end) {
        let last = clusters.boundary();
        clusters.boundaries.push(last);
    }
    let boundaries = std::mem::take(&mut clusters.boundaries);
    let has_index = clusters.has_index;
    Ok(WalkOutcome::Walked(Walk {
        len,
        init: Init {
            end: init_end,
            tracks,
        },
        boundaries,
        stop,
        has_index,
        notes: Vec::new(),
        more_notes: 0,
        salvage: None,
        format: Format::Matroska(Box::new(layout)),
    }))
}

/// Read the data of `element`, whose end the caller checked against the
/// file and a cap.
fn read_data<R: Read + Seek>(source: &mut R, element: &Element) -> io::Result<Vec<u8>> {
    let size = element.size.unwrap_or(0);
    let len = usize::try_from(size)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "element too large"))?;
    let mut data = vec![0_u8; len];
    source.seek(SeekFrom::Start(element.data_start()))?;
    source.read_exact(&mut data)?;
    Ok(data)
}

/// The EBML header: whether it names WebM rather than Matroska, and
/// where it ends.
fn read_ebml_header<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
) -> io::Result<HeaderResult<(bool, u64)>> {
    let ebml = match read_element(source, 0, len)? {
        ElementRead::Element(element) if element.id == id::EBML => element,
        ElementRead::Element(_) | ElementRead::Invalid => {
            return Ok(Err(HeaderFailure::NotIsoBmff));
        }
        ElementRead::Cut | ElementRead::Unwritten => return Ok(Err(HeaderFailure::Incomplete)),
    };
    let Some(ebml_end) = ebml.end() else {
        return Ok(Err(HeaderFailure::Damaged));
    };
    if ebml.size.unwrap_or(0) > limits.init_box {
        return Ok(Err(HeaderFailure::Damaged));
    }
    if ebml_end > len {
        return Ok(Err(HeaderFailure::Incomplete));
    }
    let data = read_data(source, &ebml)?;
    let Some(kids) = children(&data) else {
        return Ok(Err(HeaderFailure::Damaged));
    };
    let webm = match kids.iter().find(|child| child.id == id::DOC_TYPE) {
        Some(child) if child.data == b"matroska" => false,
        Some(child) if child.data == b"webm" => true,
        _ => return Ok(Err(HeaderFailure::NotIsoBmff)),
    };
    Ok(Ok((webm, ebml_end)))
}

/// The EBML header, the start of the segment and the level 1 elements
/// before the first cluster.
fn read_header_part<R: Read + Seek>(
    source: &mut R,
    len: u64,
    limits: &WalkLimits,
) -> io::Result<HeaderResult<Header>> {
    let (webm, ebml_end) = match read_ebml_header(source, len, limits)? {
        Ok(found) => found,
        Err(failure) => return Ok(Err(failure)),
    };
    let segment = match read_element(source, ebml_end, len)? {
        ElementRead::Element(element) if element.id == id::SEGMENT => element,
        ElementRead::Element(_) | ElementRead::Invalid => return Ok(Err(HeaderFailure::Damaged)),
        ElementRead::Cut | ElementRead::Unwritten => return Ok(Err(HeaderFailure::Incomplete)),
    };
    let segment_end = match (segment.size, segment.end()) {
        (None, _) => None,
        (Some(_), Some(end)) => Some(end),
        (Some(_), None) => return Ok(Err(HeaderFailure::Damaged)),
    };
    let layout = Layout {
        webm,
        ours: false,
        timestamp_scale: DEFAULT_SCALE,
        segment_data_start: segment.data_start(),
        segment_size_at: (segment.size_len == 8).then(|| segment.data_start() - 8),
        seek_room: None,
        info_at: 0,
        tracks_at: 0,
        duration_room: None,
        lead_track: 0,
        cues: Vec::new(),
        open_clusters: Vec::new(),
        collected: false,
    };
    let limit = segment_end.map_or(len, |end| end.min(len));
    let mut found = HeaderFound {
        layout,
        info: false,
        tracks: None,
    };
    let mut at = segment.data_start();
    loop {
        if at >= limit {
            break;
        }
        // Once the Info and the Tracks are read, the header is complete:
        // whatever follows is the clusters' business.
        let complete = found.info && found.tracks.is_some();
        let element = match read_element(source, at, limit)? {
            ElementRead::Element(element) => element,
            ElementRead::Cut | ElementRead::Unwritten if complete => break,
            ElementRead::Cut | ElementRead::Unwritten if limit == len => {
                return Ok(Err(HeaderFailure::Incomplete));
            }
            _ => return Ok(Err(HeaderFailure::Damaged)),
        };
        if element.id == id::CLUSTER {
            break;
        }
        let Some(end) = element.end() else {
            return Ok(Err(HeaderFailure::Damaged));
        };
        if end > limit {
            let cut = end > len && segment_end.is_none_or(|segment| end <= segment);
            if cut && complete {
                break;
            }
            return Ok(Err(if cut {
                HeaderFailure::Incomplete
            } else {
                HeaderFailure::Damaged
            }));
        }
        if let Err(failure) = header_element(source, (&element, end), limits, &mut found)? {
            return Ok(Err(failure));
        }
        at = end;
    }
    let HeaderFound {
        mut layout,
        info,
        tracks,
    } = found;
    let Some((tracks, timings)) = tracks.filter(|_| info) else {
        return Ok(Err(if at == len {
            HeaderFailure::Incomplete
        } else {
            HeaderFailure::Damaged
        }));
    };
    layout.lead_track = timings.first().map_or(0, |timing| timing.number);
    Ok(Ok(Header {
        layout,
        tracks,
        timings,
        init_end: at,
        segment_end,
    }))
}

/// The level 1 elements of the header read so far.
struct HeaderFound {
    layout: Layout,
    info: bool,
    tracks: Option<(Vec<Track>, Vec<Timing>)>,
}

/// Read the level 1 element `element` of the header, ending at `end`.
fn header_element<R: Read + Seek>(
    source: &mut R,
    (element, end): (&Element, u64),
    limits: &WalkLimits,
    found: &mut HeaderFound,
) -> io::Result<HeaderResult<()>> {
    let layout = &mut found.layout;
    match element.id {
        id::SEEK_HEAD if layout.seek_room.is_none() => {
            layout.seek_room = Some((element.start, end));
        }
        id::VOID => {
            if let Some((start, room_end)) = layout.seek_room {
                if room_end == element.start {
                    layout.seek_room = Some((start, end));
                }
            }
        }
        id::INFO if !found.info => {
            if element.size.unwrap_or(0) > limits.init_box {
                return Ok(Err(HeaderFailure::Damaged));
            }
            let data = read_data(source, element)?;
            if let Err(failure) = read_info(&data, element.data_start(), layout) {
                return Ok(Err(failure));
            }
            layout.info_at = element.start;
            found.info = true;
        }
        id::TRACKS if found.tracks.is_none() => {
            if element.size.unwrap_or(0) > limits.init_box {
                return Ok(Err(HeaderFailure::Damaged));
            }
            let data = read_data(source, element)?;
            match read_tracks(&data) {
                Ok(tracks) => found.tracks = Some(tracks),
                Err(failure) => return Ok(Err(failure)),
            }
            layout.tracks_at = element.start;
        }
        id::EBML | id::SEGMENT | id::INFO | id::TRACKS => {
            return Ok(Err(HeaderFailure::Damaged));
        }
        _ => {}
    }
    Ok(Ok(()))
}

/// Read the `Info` whose data starts at `data_start` in the file.
fn read_info(data: &[u8], data_start: u64, layout: &mut Layout) -> HeaderResult<()> {
    let kids = children(data).ok_or(HeaderFailure::Damaged)?;
    let room = |child: &Child<'_>| {
        (
            data_start + child.start as u64,
            data_start + child.end() as u64,
        )
    };
    for child in &kids {
        match child.id {
            id::TIMESTAMP_SCALE => {
                layout.timestamp_scale = unsigned(child.data)
                    .filter(|&scale| scale > 0)
                    .ok_or(HeaderFailure::Damaged)?;
            }
            id::MUXING_APP => layout.ours = child.data == OUR_APP,
            _ => {}
        }
    }
    layout.duration_room = kids
        .iter()
        .find(|child| child.id == id::DURATION)
        .or_else(|| kids.iter().find(|child| child.id == id::VOID))
        .map(room);
    Ok(())
}

/// Read the `Tracks`: the walker's tracks and their timing.
fn read_tracks(data: &[u8]) -> HeaderResult<(Vec<Track>, Vec<Timing>)> {
    let kids = children(data).ok_or(HeaderFailure::Damaged)?;
    let mut tracks = Vec::new();
    let mut timings: Vec<Timing> = Vec::new();
    for entry in kids.iter().filter(|child| child.id == id::TRACK_ENTRY) {
        if tracks.len() == MAX_TRACKS {
            return Err(HeaderFailure::Damaged);
        }
        let fields = children(entry.data).ok_or(HeaderFailure::Damaged)?;
        let field = |element: u32| fields.iter().find(|child| child.id == element);
        let number = field(id::TRACK_NUMBER)
            .and_then(|child| unsigned(child.data))
            .filter(|&number| number > 0)
            .ok_or(HeaderFailure::Damaged)?;
        if timings.iter().any(|timing| timing.number == number) {
            return Err(HeaderFailure::Damaged);
        }
        let track_id = u32::try_from(number).map_err(|_| HeaderFailure::Damaged)?;
        let kind = match field(id::TRACK_TYPE).and_then(|child| unsigned(child.data)) {
            Some(1) => TrackKind::Video,
            Some(2) => TrackKind::Audio,
            _ => TrackKind::Other,
        };
        let codec = field(id::CODEC_ID).map_or([b'?'; 4], |child| codec_label(child.data));
        let value = |element: u32| field(element).and_then(|child| unsigned(child.data));
        tracks.push(Track {
            id: track_id,
            kind,
            codec,
            timescale: NANOS,
            default_duration: 0,
            default_size: 0,
            default_flags: 0,
            // Matroska has no edit list: a track's codec delay is kept in
            // its timing below.
            presentation_start: 0,
        });
        timings.push(Timing {
            number,
            default_duration: value(id::DEFAULT_DURATION).filter(|&duration| duration > 0),
            codec_delay: value(id::CODEC_DELAY).unwrap_or(0),
        });
    }
    if tracks.is_empty() {
        return Err(HeaderFailure::Damaged);
    }
    Ok((tracks, timings))
}

/// The four-character code an MP4 file gives the codec a Matroska
/// `CodecID` names, as a label; the ID's first four characters otherwise.
fn codec_label(codec_id: &[u8]) -> [u8; 4] {
    match codec_id {
        b"V_AV1" => *b"av01",
        b"V_MPEG4/ISO/AVC" => *b"avc1",
        b"V_MPEGH/ISO/HEVC" => *b"hvc1",
        b"V_VP8" => *b"vp08",
        b"V_VP9" => *b"vp09",
        b"A_AAC" => *b"mp4a",
        b"A_OPUS" => *b"Opus",
        b"A_FLAC" => *b"fLaC",
        other => {
            let mut label = [b'?'; 4];
            for (slot, &byte) in label.iter_mut().zip(other) {
                *slot = byte;
            }
            label
        }
    }
}

/// The time of a block, in nanoseconds: its cluster's `timestamp` plus its
/// own `offset`, in ticks of `scale` nanoseconds. Both the scale and the
/// cluster's time are 8-byte values from the file, so their product can
/// pass even an `i128`: `None` then.
fn block_time(timestamp: u64, offset: i16, scale: u64) -> Option<i128> {
    (i128::from(timestamp) + i128::from(offset)).checked_mul(i128::from(scale))
}

/// Most cue points and unknown cluster sizes a walk collects, together:
/// as many as the largest index holds at 16 bytes each, about a million.
/// A cluster adds at most one of each, so a recording that closes one a
/// second fits for about 6 days. Each takes up to 24 bytes in memory.
fn collect_limit(limits: &WalkLimits) -> usize {
    usize::try_from(limits.index / 16).unwrap_or(usize::MAX)
}

/// What the walk of the clusters stands at.
struct Clusters<'a, 'k, 'p, R> {
    source: &'a mut R,
    len: u64,
    segment_end: Option<u64>,
    keep: Keep<'k>,
    collect: bool,
    /// Most cue points and unknown cluster sizes the walk collects.
    collect_limit: usize,
    progress: Option<&'p mut dyn FnMut(u64) -> bool>,
    timings: &'a [Timing],
    layout: &'a mut Layout,
    /// End of the last complete cluster, or of the header.
    end: u64,
    fragments: u64,
    totals: Vec<TrackTotals>,
    /// Time of each track's latest block, in nanoseconds.
    previous: Vec<Option<i128>>,
    boundaries: Vec<Boundary>,
    /// A level 1 element other than padding came after the clusters: no
    /// cluster may follow.
    closed: bool,
    /// The `Cues` came after the clusters.
    has_index: bool,
}

/// What reading one cluster found.
enum ClusterEnd {
    /// It is complete and ends here.
    Complete(u64),
    /// The walk stops in it.
    Stop(Stop),
}

/// What the cluster being read adds, kept apart until it is complete.
struct Pending {
    totals: Vec<TrackTotals>,
    previous: Vec<Option<i128>>,
    timestamp: Option<u64>,
    /// Track number and keyframe flag of the first block.
    first: Option<(u64, bool)>,
}

impl<R: Read + Seek> Clusters<'_, '_, '_, R> {
    fn damaged(&self, defect: Defect) -> Stop {
        Stop::Damaged {
            fragment: self.fragments + 1,
            defect,
        }
    }

    /// Whether an element ending at `end` past the end of the file is cut
    /// (it fits the segment) rather than damaged.
    fn cut_or_damaged(&self, end: u64) -> Stop {
        if self.segment_end.is_some_and(|segment| end > segment) {
            self.damaged(Defect::BoxSize)
        } else {
            Stop::Cut { cut_fragment: None }
        }
    }

    fn boundary(&self) -> Boundary {
        Boundary {
            end: self.end,
            fragments: self.fragments,
            tracks: self.totals.clone(),
        }
    }

    /// Walk the level 1 elements from `at` until something is not a
    /// complete cluster or the file ends.
    fn run(&mut self, mut at: u64) -> io::Result<Stop> {
        let limit = self.segment_end.map_or(self.len, |end| end.min(self.len));
        loop {
            if at >= limit {
                return Ok(if at == self.len {
                    Stop::EndOfFile
                } else {
                    // Bytes after the end of the segment.
                    self.damaged(Defect::UnexpectedBox)
                });
            }
            let element = match read_element(self.source, at, self.len)? {
                ElementRead::Element(element) => element,
                ElementRead::Cut => return Ok(Stop::Cut { cut_fragment: None }),
                ElementRead::Unwritten => return Ok(Stop::Unwritten),
                ElementRead::Invalid => return Ok(self.damaged(Defect::BoxSize)),
            };
            match element.id {
                id::CLUSTER if self.closed => return Ok(self.damaged(Defect::UnexpectedBox)),
                id::CLUSTER => match self.cluster(&element)? {
                    ClusterEnd::Complete(end) => at = end,
                    ClusterEnd::Stop(stop) => return Ok(stop),
                },
                id::VOID
                | id::CRC_32
                | id::CUES
                | id::TAGS
                | id::CHAPTERS
                | id::ATTACHMENTS
                | id::SEEK_HEAD
                | id::INFO
                | id::TRACKS => {
                    let Some(end) = element.end() else {
                        return Ok(self.damaged(Defect::BoxSize));
                    };
                    if end > limit {
                        return Ok(self.cut_or_damaged(end));
                    }
                    if element.id == id::CUES {
                        self.has_index = true;
                    }
                    if !matches!(element.id, id::VOID | id::CRC_32) {
                        self.closed = true;
                    }
                    at = end;
                }
                _ => return Ok(self.damaged(Defect::UnexpectedBox)),
            }
        }
    }

    /// Read the cluster `cluster`; on completion, add it.
    fn cluster(&mut self, cluster: &Element) -> io::Result<ClusterEnd> {
        let known_end = match cluster.size {
            Some(_) => match cluster.end() {
                Some(end) if self.segment_end.is_some_and(|segment| end > segment) => {
                    return Ok(ClusterEnd::Stop(self.damaged(Defect::BoxSize)));
                }
                Some(end) => Some(end),
                None => return Ok(ClusterEnd::Stop(self.damaged(Defect::BoxSize))),
            },
            None => None,
        };
        let limit = self.segment_end.map_or(self.len, |end| end.min(self.len));
        let bound = known_end.map_or(limit, |end| end.min(self.len));
        let mut pending = Pending {
            totals: self.totals.clone(),
            previous: self.previous.clone(),
            timestamp: None,
            first: None,
        };
        let mut at = cluster.data_start();
        loop {
            // A cluster of unknown size ends where the caller keeps a
            // boundary, whatever follows (ADR-0073).
            if known_end.is_none() && at > cluster.data_start() && self.keep.keeps(at) {
                return self.complete(cluster, at, pending);
            }
            if at >= bound {
                let complete = match known_end {
                    Some(end) => at == end,
                    // Bounded by the segment.
                    None => self.segment_end == Some(at),
                };
                if complete {
                    return self.complete(cluster, at, pending);
                }
                return Ok(ClusterEnd::Stop(self.cut_in(&pending)));
            }
            let child = match read_element(self.source, at, self.len)? {
                ElementRead::Element(child) => child,
                ElementRead::Cut => return Ok(ClusterEnd::Stop(self.cut_in(&pending))),
                ElementRead::Unwritten => return Ok(ClusterEnd::Stop(Stop::Unwritten)),
                ElementRead::Invalid => {
                    return Ok(ClusterEnd::Stop(self.damaged(Defect::BoxSize)));
                }
            };
            if known_end.is_none() && (is_top_level(child.id) || child.id == id::EBML) {
                return self.complete(cluster, at, pending);
            }
            let Some(child_end) = child.end() else {
                return Ok(ClusterEnd::Stop(self.damaged(Defect::MalformedHeader)));
            };
            if known_end.is_some_and(|end| child_end > end)
                || self.segment_end.is_some_and(|segment| child_end > segment)
            {
                return Ok(ClusterEnd::Stop(self.damaged(Defect::BoxSize)));
            }
            if child_end > self.len {
                return Ok(ClusterEnd::Stop(self.cut_in(&pending)));
            }
            match child.id {
                id::TIMESTAMP => {
                    let size = child.size.unwrap_or(0);
                    if pending.timestamp.is_some() || pending.first.is_some() || size > 8 {
                        return Ok(ClusterEnd::Stop(self.damaged(Defect::MalformedHeader)));
                    }
                    let data = read_data(self.source, &child)?;
                    pending.timestamp = unsigned(&data);
                }
                id::SIMPLE_BLOCK => {
                    if let Err(defect) = self.block(&child, &mut pending)? {
                        return Ok(ClusterEnd::Stop(self.damaged(defect)));
                    }
                }
                id::BLOCK_GROUP => {
                    if let Err(defect) = self.block_group(&child, child_end, &mut pending)? {
                        return Ok(ClusterEnd::Stop(self.damaged(defect)));
                    }
                }
                id::VOID | id::CRC_32 => {}
                _ => return Ok(ClusterEnd::Stop(self.damaged(Defect::UnexpectedBox))),
            }
            at = child_end;
        }
    }

    /// Read the block of the `BlockGroup` `group`, which ends at `end`,
    /// into `pending`: the writer puts the last packet of an Opus track in
    /// one (ADR-0310). Its other children are not read.
    fn block_group(
        &mut self,
        group: &Element,
        end: u64,
        pending: &mut Pending,
    ) -> io::Result<Result<(), Defect>> {
        let mut at = group.data_start();
        let mut blocks = 0;
        while at < end {
            let ElementRead::Element(child) = read_element(self.source, at, end)? else {
                return Ok(Err(Defect::BoxSize));
            };
            let Some(child_end) = child.end().filter(|child_end| *child_end <= end) else {
                return Ok(Err(Defect::BoxSize));
            };
            if child.id == id::BLOCK {
                blocks += 1;
                if let Err(defect) = self.block(&child, pending)? {
                    return Ok(Err(defect));
                }
            }
            at = child_end;
        }
        Ok(if blocks == 1 {
            Ok(())
        } else {
            Err(Defect::MalformedHeader)
        })
    }

    /// Read the header of the `SimpleBlock` or `Block` `block` into
    /// `pending`.
    fn block(&mut self, block: &Element, pending: &mut Pending) -> io::Result<Result<(), Defect>> {
        let Some(timestamp) = pending.timestamp else {
            return Ok(Err(Defect::MalformedHeader));
        };
        let size = block.size.unwrap_or(0);
        let mut head = [0_u8; 12];
        let take = usize::try_from(size).map_or(head.len(), |size| size.min(head.len()));
        self.source.seek(SeekFrom::Start(block.data_start()))?;
        self.source.read_exact(&mut head[..take])?;
        let head = &head[..take];
        let Some((number_len, number)) = vint(head) else {
            return Ok(Err(Defect::MalformedHeader));
        };
        let Some(&[high, low, flags]) = head.get(number_len..number_len + 3) else {
            return Ok(Err(Defect::MalformedHeader));
        };
        if flags & 0x06 != 0 {
            // Laced: the writer never laces.
            return Ok(Err(Defect::MalformedHeader));
        }
        let Some(track) = self
            .timings
            .iter()
            .position(|timing| timing.number == number)
        else {
            return Ok(Err(Defect::UnknownTrack));
        };
        let offset = i16::from_be_bytes([high, low]);
        let Some(time) = block_time(timestamp, offset, self.layout.timestamp_scale) else {
            return Ok(Err(Defect::MalformedHeader));
        };
        let timing = self.timings[track];
        let duration = timing.default_duration.map_or_else(
            || pending.previous[track].map_or(0, |previous| time.saturating_sub(previous).max(0)),
            i128::from,
        );
        let end = time
            .saturating_sub(i128::from(timing.codec_delay))
            .saturating_add(duration)
            .max(0);
        let totals = &mut pending.totals[track];
        totals.samples = totals.samples.saturating_add(1);
        totals.end_ticks = totals.end_ticks.max(u64::try_from(end).unwrap_or(u64::MAX));
        pending.previous[track] = Some(time);
        pending.first.get_or_insert((number, flags & 0x80 != 0));
        Ok(Ok(()))
    }

    /// The stop of a walk that ends inside a cluster, with what its whole
    /// blocks hold per track.
    fn cut_in(&self, pending: &Pending) -> Stop {
        let ticks = pending
            .totals
            .iter()
            .zip(&self.totals)
            .map(|(pending, kept)| pending.end_ticks.saturating_sub(kept.end_ticks))
            .collect();
        Stop::Cut {
            cut_fragment: Some(ticks),
        }
    }

    /// Add the complete cluster `cluster` ending at `end`.
    fn complete(
        &mut self,
        cluster: &Element,
        end: u64,
        pending: Pending,
    ) -> io::Result<ClusterEnd> {
        let Some(timestamp) = pending.timestamp else {
            return Ok(ClusterEnd::Stop(self.damaged(Defect::MalformedHeader)));
        };
        let cue = pending.first == Some((self.layout.lead_track, true));
        let open = cluster.size.is_none() && cluster.size_len == 8;
        // What is collected grows with the clusters: past the limit, the
        // file is not one a recording writes, and this cluster is not kept.
        let collected = self.layout.cues.len() + self.layout.open_clusters.len();
        if self.collect && collected + usize::from(cue) + usize::from(open) > self.collect_limit {
            return Ok(ClusterEnd::Stop(self.damaged(Defect::TooLarge)));
        }
        self.fragments += 1;
        self.totals = pending.totals;
        self.previous = pending.previous;
        self.end = end;
        if self.keep.keeps(end) {
            let boundary = self.boundary();
            self.boundaries.push(boundary);
        }
        if self.collect {
            if cue {
                self.layout.cues.push(CuePoint {
                    time: timestamp,
                    cluster_at: cluster.start,
                    cluster_end: end,
                });
            }
            if open {
                self.layout.open_clusters.push(OpenCluster {
                    size_at: cluster.data_start() - 8,
                    end,
                });
            }
        }
        if let Some(progress) = self.progress.as_mut() {
            if !progress(end) {
                return Err(cancelled_error());
            }
        }
        Ok(ClusterEnd::Complete(end))
    }
}
