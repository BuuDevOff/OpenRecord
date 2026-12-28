//! Matroska and WebM files (RFC 9559).
//!
//! Read forwards, block after block, so what the network sends can be
//! too. A place in a file is found in its cues, or cluster by cluster
//! when it has none. The delay a track says its encoder added is taken
//! off the time of its blocks (ADR-0350).

mod elements;
mod tracks;

use std::collections::VecDeque;

use super::super::bits::Bytes;
use super::super::media::{Container, Packet, Track, Trouble};
use super::super::source::{peek, Source};
use elements::{element, find, held, id, inside, signed, size, whole, Element};
use tracks::Entry;

/// Whether a file that starts with `head` is one.
pub(super) fn is_one(head: &[u8]) -> bool {
    head.starts_with(&id::EBML.to_be_bytes())
}

/// Largest header and largest block taken.
const MOST_BYTES: u64 = 256 << 20;

/// How far past the time sought a block is looked at for an earlier key
/// one: more than the pictures shown out of the order they are stored in.
const PAST: i64 = 2_000_000_000;

/// An open Matroska or WebM file.
pub(super) struct Matroska {
    source: Box<dyn Source>,
    tracks: Vec<Track>,
    entries: Vec<Entry>,
    length_ns: Option<u64>,
    /// Nanoseconds in one unit of the file's time.
    scale: u64,
    /// Where the segment, then its first cluster, start.
    segment: u64,
    first: u64,
    /// Where clusters are: their time in nanoseconds and their place, in
    /// order. From the cues, or found when first needed.
    clusters: Option<Vec<(i64, u64)>>,
    /// Where the reading is: the next element, and its cluster's time.
    at: u64,
    cluster: u64,
    waiting: VecDeque<Packet>,
}

/// A block's header.
struct Block {
    /// In nanoseconds, the track's delay taken off.
    at: i64,
    key: bool,
    lacing: u8,
    lasts: Option<u64>,
    padding: u64,
    /// Where its element starts, and where its frames are.
    place: u64,
    from: u64,
    size: u64,
}

impl Matroska {
    pub(super) fn open(source: Box<dyn Source>) -> Result<Self, Trouble> {
        let mut file = Self {
            source,
            tracks: Vec::new(),
            entries: Vec::new(),
            length_ns: None,
            scale: 1_000_000,
            segment: 0,
            first: 0,
            clusters: None,
            at: 0,
            cluster: 0,
            waiting: VecDeque::new(),
        };
        file.header()?;
        if file.length_ns.is_none() && file.source.goes_back() {
            file.length_ns = file.measured()?;
        }
        Ok(file)
    }

    /// Read what comes before the first cluster.
    fn header(&mut self) -> Result<(), Trouble> {
        let damaged = || Trouble::Damaged("has no header");
        let mut cues = None;
        let mut at = 0;
        loop {
            let found = element(self.source.as_mut(), at)?.ok_or_else(damaged)?;
            match found.id {
                id::SEGMENT => {
                    self.segment = found.from;
                    at = found.from;
                    continue;
                }
                id::CLUSTER if !self.tracks.is_empty() => {
                    self.first = at;
                    self.at = at;
                    break;
                }
                id::INFO => {
                    let info = held(self.source.as_mut(), &found, MOST_BYTES)?;
                    if let Some(scale) = find(&info, id::TIMESTAMP_SCALE).map(whole) {
                        self.scale = scale.max(1);
                    }
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        clippy::cast_precision_loss
                    )]
                    let length = find(&info, id::DURATION)
                        .map(|length| (elements::real(length) * self.scale as f64) as u64);
                    self.length_ns = length.filter(|length| *length > 0);
                }
                id::TRACKS => {
                    let tracks = held(self.source.as_mut(), &found, MOST_BYTES)?;
                    let entries = inside(&tracks).filter(|(name, _)| *name == id::TRACK);
                    for entry in entries.filter_map(|(_, held)| tracks::entry(held)) {
                        self.tracks.push(entry.track.clone());
                        self.entries.push(entry);
                    }
                    if self.tracks.is_empty() {
                        break;
                    }
                }
                id::CUES => cues = Some(at),
                id::SEEK_HEAD => {
                    let places = held(self.source.as_mut(), &found, MOST_BYTES)?;
                    let place = inside(&places)
                        .filter(|(name, _)| *name == id::SEEK)
                        .find(|(_, seek)| {
                            find(seek, id::SEEK_ID).map(whole) == Some(id::CUES.into())
                        })
                        .and_then(|(_, seek)| find(seek, id::SEEK_POSITION).map(whole));
                    cues = cues.or(place.and_then(|place| self.segment.checked_add(place)));
                }
                _ => {}
            }
            at = found.end().ok_or_else(damaged)?;
        }
        if let Some(cues) = cues.filter(|_| self.source.goes_back()) {
            // Damaged cues are done without.
            self.clusters = self.cues(cues).filter(|clusters| !clusters.is_empty());
        }
        Ok(())
    }

    /// The clusters the cues at `at` name.
    fn cues(&mut self, at: u64) -> Option<Vec<(i64, u64)>> {
        let found = element(self.source.as_mut(), at).ok()??;
        if found.id != id::CUES {
            return None;
        }
        let cues = held(self.source.as_mut(), &found, MOST_BYTES).ok()?;
        let mut clusters: Vec<(i64, u64)> = inside(&cues)
            .filter(|(name, _)| *name == id::CUE)
            .filter_map(|(_, cue)| {
                let time = self.nanos(whole(find(cue, id::CUE_TIME)?));
                let place = whole(find(find(cue, id::CUE_PLACES)?, id::CUE_CLUSTER)?);
                Some((time, self.segment.checked_add(place)?))
            })
            .collect();
        clusters.sort_unstable();
        clusters.dedup_by_key(|(_, place)| *place);
        Some(clusters)
    }

    fn nanos(&self, ticks: u64) -> i64 {
        i64::try_from(ticks.saturating_mul(self.scale)).unwrap_or(i64::MAX)
    }

    /// Every cluster of the file, one after another.
    fn walk(&mut self) -> Result<Vec<(i64, u64)>, Trouble> {
        let mut clusters = Vec::new();
        let mut at = self.first;
        while let Ok(Some(found)) = element(self.source.as_mut(), at) {
            match found.id {
                id::CLUSTER => {
                    let Some(time) = self.time_of(found.from)? else {
                        break;
                    };
                    clusters.push((self.nanos(time), at));
                    at = found.end().unwrap_or(found.from);
                }
                id::SEGMENT => at = found.from,
                _ => match found.end() {
                    Some(end) => at = end,
                    None => break,
                },
            }
        }
        Ok(clusters)
    }

    /// The time of the cluster whose first element is at `at`: it comes
    /// first, or after a checksum.
    fn time_of(&mut self, mut at: u64) -> Result<Option<u64>, Trouble> {
        for _ in 0..4 {
            let Some(found) = element(self.source.as_mut(), at)? else {
                break;
            };
            if found.id == id::TIMESTAMP {
                return match held(self.source.as_mut(), &found, 8) {
                    Ok(time) => Ok(Some(whole(&time))),
                    Err(Trouble::Io(error)) => Err(error.into()),
                    Err(_) => Ok(None),
                };
            }
            let Some(end) = found.end() else {
                break;
            };
            at = end;
        }
        Ok(None)
    }

    /// How long a file is that does not say it: a recording that was cut
    /// short. The end of the last block that starts in its last cluster.
    fn measured(&mut self) -> Result<Option<u64>, Trouble> {
        let clusters = match self.clusters.take() {
            Some(clusters) => clusters,
            None => self.walk()?,
        };
        let last = clusters.last().map(|&(_, place)| place);
        self.clusters = Some(clusters);
        let mut length = 0;
        for track in 0..self.entries.len() {
            self.at = last.unwrap_or(self.first);
            while let Ok(Some(block)) = self.next_block(track) {
                let lasts = block.lasts.unwrap_or(self.entries[track].lasts);
                length = length.max(u64::try_from(block.at).unwrap_or(0) + lasts);
            }
        }
        self.at = self.first;
        Ok((length > 0).then_some(length))
    }

    /// The header of the next block of `track`, whose frames are not read.
    fn next_block(&mut self, track: usize) -> Result<Option<Block>, Trouble> {
        loop {
            let place = self.at;
            let Some(found) = element(self.source.as_mut(), place)? else {
                return Ok(None);
            };
            match found.id {
                id::SEGMENT | id::CLUSTER => {
                    self.at = found.from;
                    continue;
                }
                id::TIMESTAMP => self.cluster = whole(&held(self.source.as_mut(), &found, 8)?),
                _ => {}
            }
            let Some(end) = found.end() else {
                return Err(Trouble::Damaged("has an element without an end"));
            };
            if self.source.length().is_some_and(|all| end > all) {
                // Cut short there.
                return Ok(None);
            }
            self.at = end;
            let block = match found.id {
                id::SIMPLE_BLOCK => self.block(track, place, &found, None)?,
                id::GROUP => {
                    let mut at = found.from;
                    let mut block = None;
                    let mut around = Around::default();
                    while at < end {
                        let Some(part) = element(self.source.as_mut(), at)? else {
                            break;
                        };
                        match part.id {
                            id::BLOCK => block = Some(part),
                            id::REFERENCE => around.refers = true,
                            id::BLOCK_DURATION => {
                                let ticks = whole(&held(self.source.as_mut(), &part, 8)?);
                                around.lasts = Some(ticks.saturating_mul(self.scale));
                            }
                            id::DISCARD => {
                                let padding = signed(&held(self.source.as_mut(), &part, 8)?);
                                around.padding = u64::try_from(padding).unwrap_or(0);
                            }
                            _ => {}
                        }
                        at = part.end().unwrap_or(end);
                    }
                    match block {
                        Some(block) => self.block(track, place, &block, Some(around))?,
                        None => None,
                    }
                }
                _ => None,
            };
            if block.is_some() {
                return Ok(block);
            }
        }
    }

    /// The header of the block `found`, when it is one of `track`.
    fn block(
        &mut self,
        track: usize,
        place: u64,
        found: &Element,
        around: Option<Around>,
    ) -> Result<Option<Block>, Trouble> {
        let damaged = || Trouble::Damaged("has a damaged block");
        let header = peek(self.source.as_mut(), found.from, 12)?;
        let (number, taken) = size(&header).ok_or_else(damaged)?;
        let entry = &self.entries[track];
        if number != entry.number {
            return Ok(None);
        }
        let mut fields = Bytes(&header[taken..]);
        let offset = fields.u16().ok_or_else(damaged)?.cast_signed();
        let flags = fields.u8().ok_or_else(damaged)?;
        let ticks = i64::try_from(self.cluster).unwrap_or(i64::MAX);
        let ticks = ticks.saturating_add(i64::from(offset));
        let scale = i64::try_from(self.scale).unwrap_or(i64::MAX);
        let taken = taken as u64 + 3;
        let size = found.size.and_then(|size| size.checked_sub(taken));
        let simple = around.is_none();
        let around = around.unwrap_or_default();
        Ok(Some(Block {
            at: ticks.saturating_mul(scale).saturating_sub(entry.delay),
            key: if simple {
                flags & 0x80 != 0
            } else {
                !around.refers
            },
            lacing: flags >> 1 & 3,
            lasts: around.lasts,
            padding: around.padding,
            place,
            from: found.from + taken,
            size: size.ok_or_else(damaged)?,
        }))
    }

    /// Read the frames of `block`.
    fn frames(&mut self, track: usize, block: &Block) -> Result<(), Trouble> {
        let frames = Element {
            id: id::BLOCK,
            from: block.from,
            size: Some(block.size),
        };
        let data = held(self.source.as_mut(), &frames, MOST_BYTES)?;
        let entry = &self.entries[track];
        let damaged = Trouble::Damaged("has a damaged block");
        let frames = laced(&data, block.lacing).ok_or(damaged)?;
        let count = frames.len() as u64;
        let each = match (entry.lasts, block.lasts) {
            (0, Some(all)) => all / count.max(1),
            (each, _) => each,
        };
        let sound = !entry.track.codec.is_video();
        for (number, frame) in (0_u64..).zip(frames) {
            let after = i64::try_from(number * each).unwrap_or(0);
            let last = number + 1 == count;
            self.waiting.push_back(Packet {
                at: block.at.saturating_add(after),
                from: None,
                lasts: (each > 0).then_some(each),
                key: sound || block.key,
                padding: if last { block.padding } else { 0 },
                data: [&entry.starts, frame].concat(),
            });
        }
        Ok(())
    }
}

/// What a group says around its block.
#[derive(Default)]
struct Around {
    refers: bool,
    lasts: Option<u64>,
    padding: u64,
}

/// The frames of a block whose lacing is `lacing`.
fn laced(data: &[u8], lacing: u8) -> Option<Vec<&[u8]>> {
    if lacing == 0 {
        return Some(vec![data]);
    }
    let (&more, mut rest) = data.split_first()?;
    let more = usize::from(more);
    let mut sizes = Vec::with_capacity(more);
    match lacing {
        // Xiph: bytes added up until one under 255.
        1 => {
            for _ in 0..more {
                let mut size = 0;
                loop {
                    let (&byte, after) = rest.split_first()?;
                    rest = after;
                    size += usize::from(byte);
                    if byte < 255 {
                        break;
                    }
                }
                sizes.push(size);
            }
        }
        // EBML: the first size, then the difference of each to the last.
        3 => {
            let mut last = 0_i64;
            for number in 0..more {
                let (value, taken) = size(rest)?;
                rest = &rest[taken..];
                let value = i64::try_from(value).ok()?;
                last = if number == 0 {
                    value
                } else {
                    last.checked_add(value - ((1_i64 << (7 * taken - 1)) - 1))?
                };
                sizes.push(usize::try_from(last).ok()?);
            }
        }
        _ => sizes = vec![rest.len() / (more + 1); more],
    }
    let mut frames = Vec::with_capacity(more + 1);
    for size in sizes {
        let (frame, after) = rest.split_at_checked(size)?;
        frames.push(frame);
        rest = after;
    }
    frames.push(rest);
    Some(frames)
}

impl Container for Matroska {
    fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    fn length_ns(&self) -> Option<u64> {
        self.length_ns
    }

    fn next(&mut self, track: usize) -> Result<Option<Packet>, Trouble> {
        while self.waiting.is_empty() {
            match self.next_block(track) {
                Ok(Some(block)) => self.frames(track, &block)?,
                Ok(None) | Err(Trouble::Damaged("ends too early")) => return Ok(None),
                Err(trouble) => return Err(trouble),
            }
        }
        Ok(self.waiting.pop_front())
    }

    fn seek(&mut self, track: usize, at: i64) -> Result<(), Trouble> {
        self.waiting.clear();
        let clusters = match self.clusters.take() {
            Some(clusters) => clusters,
            None => self.walk()?,
        };
        let sound = !self.tracks[track].codec.is_video();
        let after = clusters.partition_point(|&(time, _)| time <= at);
        let mut found = None;
        for &(_, cluster) in clusters[..after].iter().rev() {
            self.at = cluster;
            while let Some(block) = self.next_block(track)? {
                let key = sound || block.key;
                if key && block.at <= at {
                    found = Some((block.place, self.cluster));
                }
                if key && block.at > at || block.at > at.saturating_add(PAST) {
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        self.clusters = Some(clusters);
        (self.at, self.cluster) = found.unwrap_or((self.first, 0));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::laced;

    #[test]
    fn laces_are_undone() {
        assert_eq!(laced(b"abc", 0).unwrap(), [b"abc"]);
        assert_eq!(laced(b"\x01\x02abc", 1).unwrap(), [&b"ab"[..], b"c"]);
        assert_eq!(laced(b"\x02aabbcc", 2).unwrap(), [b"aa", b"bb", b"cc"]);
        // 2 bytes, then one byte less: 0x3F - 1 with its marker.
        let ebml = b"\x02\x82\xBEaabcccc";
        assert_eq!(laced(ebml, 3).unwrap(), [&b"aa"[..], b"b", b"cccc"]);
        assert_eq!(laced(b"\x05\x02", 1), None);
    }
}
