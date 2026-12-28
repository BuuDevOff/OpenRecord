//! MP4 and QuickTime files, whole or in fragments (ISO/IEC 14496-12).
//!
//! The movie box says what every track is; its samples are then found in
//! the tables of the movie, or fragment after fragment. A file is gone
//! through once for its fragments, by their headers alone, so that any of
//! them can be gone to; what the network sends is read as it comes. A
//! recording that was cut short is played up to its last whole sample.
//!
//! Each track starts where its edit list says (ADR-0333): after what it
//! waits, at the instant of its media the list names.

mod boxes;
mod entries;
mod samples;

use std::collections::VecDeque;

use super::super::bits::Bytes;
use super::super::media::{nanos, Codec, Container, Packet, Pcm, Track, Trouble};
use super::super::source::{fill, take, Source};
use boxes::{find, follow, inside, Kind};
use samples::{Defaults, Sample};

/// Largest movie box and largest sample taken.
const MOST_BYTES: u64 = 512 << 20;

/// Largest movie box and fragment header the network may send.
const MOST_SENT: u64 = 32 << 20;

/// Whether a file that starts with `head` is one.
pub(super) fn is_one(head: &[u8]) -> bool {
    head.get(4..8).is_some_and(|kind| {
        matches!(
            kind,
            b"ftyp" | b"styp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot"
        )
    })
}

/// When a track starts, and what of its media it is made of.
#[derive(Debug, Clone, Copy, Default)]
struct Start {
    /// In nanoseconds.
    waits: i64,
    /// In the track's units: where in its media it starts and, when the
    /// list says, ends.
    from: i64,
    until: Option<i64>,
}

/// One track and where to find its samples.
struct Found {
    id: u32,
    scale: u32,
    start: Start,
    /// In the track's units.
    length: u64,
    stbl: Vec<u8>,
    defaults: Defaults,
    /// Bytes of a frame of uncompressed sound, or 0.
    frame: u32,
}

/// A fragment of the file: where its header is and, for each track, when
/// its first sample is decoded and its first key sample shown.
struct Fragment {
    at: u64,
    size: u64,
    starts: Vec<Option<(i64, Option<i64>)>>,
}

/// An open MP4 or QuickTime file.
pub(super) struct Mp4 {
    source: Box<dyn Source>,
    tracks: Vec<Track>,
    found: Vec<Found>,
    length_ns: Option<u64>,
    /// The fragments of a file that can be gone back in.
    fragments: Vec<Fragment>,
    /// Where the boxes after the movie start.
    after: u64,
    reading: Reading,
}

/// Where the reading of a track is.
#[derive(Default)]
struct Reading {
    track: Option<usize>,
    waiting: VecDeque<Sample>,
    /// The next fragment of `fragments`, and the next box.
    fragment: usize,
    at: u64,
    /// The end of the last sample, in the track's units.
    time: i64,
    /// The most a sample is shown before it is decoded.
    ahead: i64,
}

/// A box of the file: its kind, where it starts, where what it holds
/// starts, and where it ends when it says.
type Place = (Kind, u64, u64, Option<u64>);

/// The header of the box at `at`; `None` at the end of the file.
fn place(source: &mut dyn Source, at: u64) -> Result<Option<Place>, Trouble> {
    let mut header = [0; 16];
    match fill(source, at, &mut header[..8]) {
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    let mut fields = Bytes(&header);
    let size = u64::from(fields.u32().unwrap_or(0));
    let kind = fields.array().unwrap_or_default();
    Ok(match size {
        0 => Some((kind, at, at + 8, None)),
        1 => {
            fill(source, at + 8, &mut header[8..])?;
            let size = Bytes(&header[8..]).u64().unwrap_or(0);
            let end = at.checked_add(size).filter(|_| size >= 16);
            Some((
                kind,
                at,
                at + 16,
                Some(end.ok_or(Trouble::Damaged("has a box of no size"))?),
            ))
        }
        size if size >= 8 => Some((kind, at, at + 8, Some(at + size))),
        _ => return Err(Trouble::Damaged("has a box of no size")),
    })
}

/// What the box holds, whole.
fn held(source: &mut dyn Source, from: u64, end: Option<u64>) -> Result<Vec<u8>, Trouble> {
    let end = end
        .or_else(|| source.length())
        .ok_or(Trouble::Damaged("has a box without an end"))?;
    let most = if source.goes_back() {
        MOST_BYTES
    } else {
        MOST_SENT
    };
    let size = end.saturating_sub(from);
    if size > most {
        return Err(Trouble::Damaged("has too large a header"));
    }
    #[allow(clippy::cast_possible_truncation)] // under MOST_BYTES
    Ok(take(source, from, size as usize)?)
}

impl Mp4 {
    pub(super) fn open(mut source: Box<dyn Source>) -> Result<Self, Trouble> {
        let mut at = 0;
        let mut sound_first = false;
        let (moov, after) = loop {
            let Some((kind, _, from, end)) = place(source.as_mut(), at)? else {
                return Err(Trouble::Damaged("has no movie header"));
            };
            if &kind == b"moov" {
                let moov = held(source.as_mut(), from, end)?;
                break (moov, end.unwrap_or(u64::MAX));
            }
            sound_first |= &kind == b"mdat";
            at = end.ok_or(Trouble::Damaged("has no movie header"))?;
        };
        if sound_first && !source.goes_back() {
            // What it describes went by.
            return Err(Trouble::Unknown);
        }
        let mut file = Self {
            source,
            tracks: Vec::new(),
            found: Vec::new(),
            length_ns: None,
            fragments: Vec::new(),
            after: if sound_first { 0 } else { after },
            reading: Reading::default(),
        };
        file.movie(&moov)?;
        if find(&moov, *b"mvex").is_some() && file.source.goes_back() {
            file.find_fragments()?;
        }
        Ok(file)
    }

    /// Read the movie box.
    fn movie(&mut self, moov: &[u8]) -> Result<(), Trouble> {
        let header = find(moov, *b"mvhd").and_then(clock);
        let (scale, length) = header.ok_or(Trouble::Damaged("has no movie header"))?;
        let mvex = find(moov, *b"mvex").unwrap_or(&[]);
        let defaults = Defaults::read(mvex);
        for (_, trak) in inside(moov).filter(|(kind, _)| kind == b"trak") {
            let Some((track, mut found)) = one_track(trak, scale) else {
                continue;
            };
            found.defaults = defaults
                .iter()
                .copied()
                .find(|defaults| defaults.track == found.id)
                .unwrap_or(Defaults {
                    track: found.id,
                    ..Defaults::default()
                });
            self.tracks.push(track);
            self.found.push(found);
        }
        // Both may wait for a third track nothing here plays, or for the
        // clock of the program that wrote them: what counts is between them.
        let first = |video: bool| {
            let mut both = self.tracks.iter().zip(&self.found);
            both.find(|(track, _)| track.codec.is_video() == video)
                .map(|(_, found)| found.start.waits)
        };
        let least = [first(true), first(false)].into_iter().flatten().min();
        for found in &mut self.found {
            found.start.waits -= least.unwrap_or(0);
        }
        // Where the movie does not say its length, its longest track does.
        let said = [
            find(mvex, *b"mehd").and_then(|mehd| {
                let mut fields = Bytes(mehd);
                let wide = fields.u32()? >> 24 == 1;
                fields.wide(wide)
            }),
            Some(length),
        ];
        let unknown = [u64::from(u32::MAX), u64::MAX, 0];
        self.length_ns = said
            .into_iter()
            .flatten()
            .find(|length| !unknown.contains(length))
            .map(|length| ns(length, scale))
            .or_else(|| {
                let lengths = self
                    .found
                    .iter()
                    .filter(|found| !unknown.contains(&found.length));
                lengths.map(|found| ns(found.length, found.scale)).max()
            });
        Ok(())
    }

    /// Go through the file for its fragments.
    fn find_fragments(&mut self) -> Result<(), Trouble> {
        let mut at = self.after;
        let mut ends = vec![0_i64; self.found.len()];
        let mut seen = false;
        // A recording that was cut short ends inside a box.
        while let Ok(Some((kind, start, from, end))) = place(self.source.as_mut(), at) {
            let Some(end) = end.filter(|end| self.source.length().is_none_or(|all| *end <= all))
            else {
                break;
            };
            if &kind == b"moof" {
                let moof = match held(self.source.as_mut(), from, Some(end)) {
                    Err(Trouble::Io(error)) => return Err(error.into()),
                    Err(_) => break,
                    Ok(moof) => moof,
                };
                let mut starts = Vec::with_capacity(self.found.len());
                for (found, time) in self.found.iter().zip(&mut ends) {
                    let samples =
                        samples::from_fragment(&moof, start, found.defaults, *time, found.frame)
                            .unwrap_or_default();
                    let shown = |sample: &Sample| sample.decoded + i64::from(sample.shown_after);
                    let key = samples.iter().find(|sample| sample.key).map(shown);
                    starts.push(samples.first().map(|first| (first.decoded, key)));
                    if let Some(last) = samples.last() {
                        *time = last.decoded + i64::from(last.lasts);
                        seen = true;
                    }
                }
                self.fragments.push(Fragment {
                    at: start,
                    size: end - start,
                    starts,
                });
            }
            at = end;
        }
        if seen {
            let ends = self.found.iter().zip(&ends).filter(|(_, end)| **end > 0);
            let longest = ends.map(|(found, &end)| found.nanos(end)).max();
            // A recording cut short says no length, or a wrong one.
            self.length_ns = longest.and_then(|longest| u64::try_from(longest).ok());
        }
        Ok(())
    }

    /// Start reading `track`, from its first sample.
    fn begin(&mut self, track: usize) -> Result<(), Trouble> {
        let found = &self.found[track];
        let samples =
            if find(&found.stbl, *b"stco").is_none() && find(&found.stbl, *b"co64").is_none() {
                Vec::new()
            } else {
                samples::from_tables(&found.stbl, found.frame)
                    .ok_or(Trouble::Damaged("has damaged sample tables"))?
            };
        let time = samples
            .last()
            .map_or(0, |last| last.decoded + i64::from(last.lasts));
        self.reading = Reading {
            track: Some(track),
            ahead: ahead(&samples),
            waiting: samples.into(),
            fragment: 0,
            at: self.after,
            time,
        };
        Ok(())
    }

    /// Take the samples of the next fragment. `false` after the last one.
    fn next_fragment(&mut self, track: usize) -> Result<bool, Trouble> {
        let (at, size) = if self.source.goes_back() {
            let Some(fragment) = self.fragments.get(self.reading.fragment) else {
                return Ok(false);
            };
            self.reading.fragment += 1;
            (fragment.at, fragment.size)
        } else {
            loop {
                let found = match place(self.source.as_mut(), self.reading.at) {
                    Err(Trouble::Damaged("ends too early")) | Ok(None) => return Ok(false),
                    other => other?,
                };
                let Some((kind, at, _, Some(end))) = found else {
                    return Ok(false);
                };
                self.reading.at = end;
                if &kind == b"moof" {
                    break (at, end - at);
                }
            }
        };
        let (_, _, from, end) = place(self.source.as_mut(), at)?.unwrap_or_default();
        debug_assert_eq!(end, Some(at + size));
        let moof = held(self.source.as_mut(), from, end)?;
        let found = &self.found[track];
        let samples =
            samples::from_fragment(&moof, at, found.defaults, self.reading.time, found.frame)
                .ok_or(Trouble::Damaged("has a damaged fragment"))?;
        if let Some(last) = samples.last() {
            self.reading.time = last.decoded + i64::from(last.lasts);
        }
        self.reading.ahead = self.reading.ahead.min(ahead(&samples));
        self.reading.waiting.extend(samples);
        Ok(true)
    }
}

/// The most a sample of `samples` is shown before it is decoded: 0 or
/// less.
fn ahead(samples: &[Sample]) -> i64 {
    let least = samples.iter().map(|sample| sample.shown_after).min();
    i64::from(least.unwrap_or(0).min(0))
}

fn ns(ticks: u64, scale: u32) -> u64 {
    u64::try_from(nanos(i64::try_from(ticks).unwrap_or(i64::MAX), scale)).unwrap_or(0)
}

impl Found {
    /// The instant `ticks` of the media, in the file's time.
    fn nanos(&self, ticks: i64) -> i64 {
        nanos(ticks.saturating_sub(self.start.from), self.scale).saturating_add(self.start.waits)
    }
}

/// The time scale and the length of an `mvhd` or `mdhd` box.
fn clock(header: &[u8]) -> Option<(u32, u64)> {
    let mut fields = Bytes(header);
    let wide = fields.u32()? >> 24 == 1;
    fields.take(if wide { 16 } else { 8 })?;
    let scale = fields.u32()?;
    let length = fields.wide(wide)?;
    (scale > 0).then_some((scale, length))
}

/// A track of the movie, whose time scale is `movie`.
fn one_track(trak: &[u8], movie: u32) -> Option<(Track, Found)> {
    let mut header = Bytes(find(trak, *b"tkhd")?);
    let wide = header.u32()? >> 24 == 1;
    header.take(if wide { 16 } else { 8 })?;
    let id = header.u32()?;
    let media = find(trak, *b"mdia")?;
    let handler = *find(media, *b"hdlr")?.get(8..)?.first_chunk()?;
    let (scale, length) = find(media, *b"mdhd").and_then(clock)?;
    let stbl = follow(media, &[b"minf", b"stbl"])?;
    let track = entries::track(handler, find(stbl, *b"stsd")?)?;
    let frame = match track.codec {
        Codec::Pcm(Pcm::Whole(bytes, _) | Pcm::Float(bytes, _)) => {
            u32::from(bytes) * u32::from(track.channels)
        }
        _ => 0,
    };
    let list = follow(trak, &[b"edts", b"elst"]).and_then(|list| start(list, movie, scale));
    Some((
        track,
        Found {
            id,
            scale,
            start: list.unwrap_or_default(),
            length,
            stbl: stbl.to_vec(),
            defaults: Defaults::default(),
            frame,
        },
    ))
}

/// What the edit list `elst` says of the start of a track. A list of
/// several instants of the media is followed up to the first.
fn start(elst: &[u8], movie: u32, scale: u32) -> Option<Start> {
    let mut fields = Bytes(elst);
    let wide = fields.u32()? >> 24 == 1;
    let count = fields.u32()?;
    let mut start = Start::default();
    for number in 1..=count.min(1_024) {
        let length = fields.wide(wide)?;
        let from = if wide {
            fields.u64()?.cast_signed()
        } else {
            i64::from(fields.u32()?.cast_signed())
        };
        fields.u32()?;
        if from < 0 {
            start.waits = start
                .waits
                .saturating_add(nanos(length.try_into().ok()?, movie));
            continue;
        }
        start.from = from;
        if number == count && length > 0 {
            let lasts = u128::from(length) * u128::from(scale) / u128::from(movie);
            start.until = i64::try_from(lasts).ok()?.checked_add(from);
        }
        return Some(start);
    }
    Some(start)
}

impl Container for Mp4 {
    fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    fn length_ns(&self) -> Option<u64> {
        self.length_ns
    }

    fn next(&mut self, track: usize) -> Result<Option<Packet>, Trouble> {
        if self.reading.track != Some(track) {
            self.begin(track)?;
        }
        let sample = loop {
            match self.reading.waiting.pop_front() {
                Some(sample) => break sample,
                None if self.next_fragment(track)? => {}
                None => return Ok(None),
            }
        };
        if u64::from(sample.size) > MOST_BYTES {
            return Err(Trouble::Damaged("has too large a sample"));
        }
        let data = match take(self.source.as_mut(), sample.offset, sample.size as usize) {
            // Cut short there.
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            other => other?,
        };
        let found = &self.found[track];
        let shown = sample.decoded + i64::from(sample.shown_after);
        let ends = shown + i64::from(sample.lasts);
        // What is past the end of the edit is what a sound encoder added.
        let over = found.start.until.map_or(0, |until| (ends - until).max(0));
        let over = over.min(i64::from(sample.lasts));
        if over > 0 && !self.tracks[track].codec.is_video() && over == i64::from(sample.lasts) {
            return Ok(None);
        }
        Ok(Some(Packet {
            at: found.nanos(shown),
            from: Some(found.nanos(sample.decoded.saturating_add(self.reading.ahead))),
            lasts: (sample.lasts > 0).then(|| ns(sample.lasts.into(), found.scale)),
            key: sample.key,
            padding: ns(over.unsigned_abs(), found.scale),
            data,
        }))
    }

    fn seek(&mut self, track: usize, at: i64) -> Result<(), Trouble> {
        self.begin(track)?;
        let found = &self.found[track];
        // In the track's units; what is shown at `at` starts before the
        // next one.
        let wanted = i128::from(at.saturating_sub(found.start.waits)) * i128::from(found.scale)
            / 1_000_000_000
            + i128::from(found.start.from);
        let wanted = i64::try_from(wanted).unwrap_or(i64::MAX);
        let last = self.fragments.iter().rposition(|fragment| {
            matches!(fragment.starts.get(track), Some(Some((_, Some(key)))) if *key <= wanted)
        });
        if let Some(fragment) = last {
            let (first, _) = self.fragments[fragment].starts[track].unwrap_or_default();
            self.reading.fragment = fragment;
            self.reading.time = first;
            self.reading.waiting.clear();
            self.next_fragment(track)?;
        }
        let key = self.reading.waiting.iter().rposition(|sample| {
            sample.key && sample.decoded + i64::from(sample.shown_after) <= wanted
        });
        self.reading.waiting.drain(..key.unwrap_or(0));
        Ok(())
    }
}
