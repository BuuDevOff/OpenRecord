//! Edits that encode some pictures of a finished file again (`TASK.md`
//! 18.4b, 18.4c; ADR-0405, ADR-0406).
//!
//! [`plan_edit`] reads a file as the cut does ([`super::cut`]) and tells the
//! pictures to encode from the samples to copy. Pictures are counted in the
//! order they are shown: at a keyframe that nothing shown earlier follows,
//! that is also their place in the file, so a run encoded up to such a
//! keyframe takes exactly the decoding times of the samples it replaces.
//!
//! The packets encoded wait in a file of their own ([`Made`] lists them);
//! [`EditParts::build`] plans the new file over both, read one after the
//! other through [`Joined`].

use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::VideoCodec;
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::remux::edit::{Edit, EditedVideo};
use openrecord_media_core::{ColorRange, FrameRate};

use super::cut::{
    cut_runs, decoding_times, is_video, keep, range_within, read_parts, ticks, ticks_after, time,
    Range,
};
use super::matroska::color_of;
use super::{
    build, children, find, new_ftyp, read_movie, Child, DefragmentError, Defragmented, Parts,
    Result, Run, Sample, Track,
};
use crate::boxes::write_box;
use crate::fmp4_multitrack::init_segment;

/// How far before a picture the time asked for may be and still mean it: a
/// position on the screen is a rounded time.
const NEAR: Duration = Duration::from_millis(1);
/// Bytes of a visual sample entry before its boxes.
const VISUAL_ENTRY: usize = 78;
/// Longest chunk of encoded pictures, so that the sound lies beside them.
const CHUNK: Duration = Duration::from_secs(1);
/// The rates a video is made at. One whose pictures are as close to these
/// as its timescale can say has that rate.
const RATES: [FrameRate; 12] = [
    rate(24_000, 1_001),
    rate(24, 1),
    rate(25, 1),
    rate(30_000, 1_001),
    rate(30, 1),
    rate(48, 1),
    rate(50, 1),
    rate(60_000, 1_001),
    rate(60, 1),
    rate(120, 1),
    rate(144, 1),
    rate(240, 1),
];

const fn rate(num: u32, den: u32) -> FrameRate {
    FrameRate { num, den }
}

/// A packet made for one picture, in the file they wait in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    /// Its picture, counted from the first of its run.
    pub picture: usize,
    /// Its bytes.
    pub size: u32,
    /// Whether it is a keyframe.
    pub sync: bool,
}

/// Pictures to encode, by their place among those of the file in the order
/// shown.
type Pictures = std::ops::Range<usize>;

/// An edit found in a file.
pub struct EditParts {
    parts: Parts,
    lead: usize,
    edit: Edit,
    /// When each picture of the video is shown, in track ticks, in order.
    shown: Vec<i64>,
    /// The runs to encode.
    stretches: Vec<Pictures>,
    /// The samples kept of each track; of the video, those copied.
    ranges: Vec<Range>,
    /// Where the part starts and ends in the file.
    pub start: Duration,
    pub end: Duration,
    /// Whether the new file is a QuickTime one, as its source is.
    pub quicktime: bool,
    /// The video of the file.
    pub video: EditedVideo,
    /// Its codec configuration record.
    pub record: Option<Bytes>,
}

/// What an exact cut does with the pictures.
#[derive(Debug, PartialEq, Eq)]
struct Exact {
    stretches: Vec<Pictures>,
    copied: Range,
}

/// Plan `edit` of the part of `input`, a finished file, from `start` to
/// `end`. Reads only.
///
/// # Errors
///
/// Why it cannot be edited: what the cut refuses, or a file without video.
pub fn plan_edit<R: Read + Seek>(
    input: &mut R,
    (start, end): (Duration, Duration),
    edit: Edit,
) -> Result<EditParts> {
    let parts = read_parts(input)?;
    let quicktime = parts.ftyp.get(..4) == Some(&b"qt  "[..]);
    let tracks = &parts.movie.tracks;
    let lead = tracks
        .iter()
        .position(is_video)
        .ok_or(DefragmentError::Unsupported("a file without video"))?;
    let track = &tracks[lead];
    let in_file: Vec<i64> = decoding_times(track)
        .map(|(at, sample)| at + i64::from(sample.offset) - track.edit)
        .collect();
    let mut shown = in_file.clone();
    shown.sort_unstable();
    let near = ticks(start + NEAR, track.timescale);
    let first = shown.partition_point(|at| *at <= near).saturating_sub(1);
    let last = shown.partition_point(|at| *at < ticks_after(end, track.timescale));
    if last <= first {
        return Err(DefragmentError::Unsupported("nothing between the times"));
    }
    let sync: Vec<bool> = track.samples.iter().map(|sample| sample.sync).collect();
    let Exact { stretches, copied } = match edit {
        Edit::Whole => Exact {
            stretches: std::iter::once(first..last).collect(),
            copied: (0, 0),
        },
        Edit::Exact => exact(&in_file, &sync, first, last)
            .ok_or(DefragmentError::Unsupported("a video without a keyframe"))?,
    };
    let length = track.samples.last().map_or(0, |last| last.duration);
    let ends = shown
        .get(last)
        .copied()
        .unwrap_or_else(|| shown[last - 1].saturating_add(i64::from(length)));
    let (start, end) = (
        time(shown[first], track.timescale),
        time(ends, track.timescale),
    );
    let ranges = tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            if index == lead {
                copied
            } else {
                range_within(track, start, end)
            }
        })
        .collect();
    let (video, record) = describe(track)?;
    Ok(EditParts {
        parts,
        lead,
        edit,
        shown,
        stretches,
        ranges,
        start,
        end,
        quicktime,
        video,
        record,
    })
}

/// What keeping the pictures `first..last`, in the order shown, encodes and
/// copies of a video whose samples are shown at `in_file` and are keyframes
/// where `sync` says; `None` without a keyframe to start from.
///
/// A keyframe is used only when every sample before it is shown before it,
/// and every one after it after it.
fn exact(in_file: &[i64], sync: &[bool], first: usize, last: usize) -> Option<Exact> {
    let mut latest = i64::MIN;
    let mut clean: Vec<bool> = in_file
        .iter()
        .zip(sync)
        .map(|(at, sync)| {
            let after_all = *at > latest;
            latest = latest.max(*at);
            *sync && after_all
        })
        .collect();
    let mut earliest = i64::MAX;
    for (at, clean) in in_file.iter().zip(&mut clean).rev() {
        *clean &= *at < earliest;
        earliest = earliest.min(*at);
    }
    let key = |range: Pictures| range.into_iter().find(|index| clean[*index]);
    // Without one before it, the first picture cannot be decoded.
    (0..=first).rev().find(|index| clean[*index])?;
    let mut stretches: Vec<Pictures> = Vec::new();
    let from = if clean[first] {
        first
    } else {
        // At least two pictures: a keyframe right after another one must be
        // told from it (H.264, idr_pic_id), which two encoders do not do.
        match key((first + 2).min(last)..last) {
            Some(next) => {
                stretches.push(first..next);
                next
            }
            None => {
                return Some(Exact {
                    stretches: std::iter::once(first..last).collect(),
                    copied: (0, 0),
                })
            }
        }
    };
    let latest = in_file[from..last].iter().max()?;
    let shown_after = in_file[last..].iter().min();
    if shown_after.is_none_or(|after| latest < after) {
        return Some(Exact {
            stretches,
            copied: (from, last),
        });
    }
    // The last pictures need some that are shown after the end: from their
    // keyframe on, they are encoded too.
    let tail = (from..last).rev().find(|index| clean[*index])?;
    stretches.push(tail..last);
    Some(Exact {
        stretches,
        copied: (from, tail),
    })
}

/// The video `track` holds, and its codec configuration record.
fn describe(track: &Track) -> Result<(EditedVideo, Option<Bytes>)> {
    let malformed = || DefragmentError::Malformed("a video description");
    let inside = |payload: &[u8], kind: [u8; 4]| {
        children(payload)?
            .iter()
            .find(|child| child.kind == kind)
            .map(|child| child.payload.to_vec())
            .ok_or_else(malformed)
    };
    let mdia = inside(&track.trak, *b"mdia")?;
    let stbl = inside(&inside(&mdia, *b"minf")?, *b"stbl")?;
    let stsd = inside(&stbl, *b"stsd")?;
    let entries = children(stsd.get(8..).ok_or_else(malformed)?)?;
    let entry = entries.first().ok_or_else(malformed)?;
    let side = |at: usize| {
        entry
            .payload
            .get(at..at + 2)
            .map(|bytes| u32::from(u16::from_be_bytes([bytes[0], bytes[1]])))
            .filter(|side| *side > 0)
            .ok_or_else(malformed)
    };
    let (width, height) = (side(24)?, side(26)?);
    let boxes = entry_boxes(entry.payload.get(VISUAL_ENTRY..).unwrap_or_default());
    let record = |kind| find(&boxes, kind).map(|found| Bytes::copy_from_slice(found.payload));
    let (codec, record) = match &entry.kind {
        b"avc1" => (Some(VideoCodec::H264), record(*b"avcC")),
        b"hvc1" => (Some(VideoCodec::Hevc), record(*b"hvcC")),
        b"av01" => (Some(VideoCodec::Av1), record(*b"av1C")),
        _ => (None, None),
    };
    let color = find(&boxes, *b"colr").map(|colr| colr.payload);
    let code = |at: usize| {
        let bytes = color?.get(at..at + 2)?;
        Some(u64::from(u16::from_be_bytes([bytes[0], bytes[1]])))
    };
    let range = color
        .filter(|color| color.starts_with(b"nclx"))
        .and_then(|color| color.get(10))
        .map(|flags| match flags & 0x80 {
            0 => ColorRange::Limited,
            _ => ColorRange::Full,
        });
    let numbered = color.is_some_and(|color| color.starts_with(b"ncl"));
    let colors = if numbered {
        [code(4), code(6), code(8)]
    } else {
        [None; 3]
    };
    Ok((
        EditedVideo {
            codec,
            width,
            height,
            frame_rate: frame_rate(track),
            color_space: color_of(colors, range),
        },
        record,
    ))
}

/// The boxes of a sample entry; a QuickTime one may end with four zeros.
fn entry_boxes(data: &[u8]) -> Vec<Child<'_>> {
    children(data)
        .or_else(|_| children(data.get(..data.len().saturating_sub(4)).unwrap_or_default()))
        .unwrap_or_default()
}

/// The rate of the length most pictures of `track` have.
fn frame_rate(track: &Track) -> FrameRate {
    let mut lengths: Vec<u32> = track
        .samples
        .iter()
        .map(|sample| sample.duration)
        .filter(|length| *length > 0)
        .collect();
    lengths.sort_unstable();
    let most = lengths
        .chunk_by(|a, b| a == b)
        .max_by_key(|same| same.len())
        .map(|same| same[0]);
    let Some(length) = most else {
        return FrameRate::FPS_30;
    };
    // What a tick more or less on a picture makes.
    let within = |known: &&FrameRate| {
        let exact = u64::from(track.timescale) * u64::from(known.den);
        exact.abs_diff(u64::from(length) * u64::from(known.num)) * 2 <= u64::from(known.num)
    };
    let off = |known: &&FrameRate| {
        (u64::from(track.timescale) * u64::from(known.den) * 1_000 / u64::from(known.num))
            .abs_diff(u64::from(length) * 1_000)
    };
    if let Some(known) = RATES.iter().filter(within).min_by_key(off) {
        return *known;
    }
    let (mut common, mut rest) = (track.timescale, length);
    while rest != 0 {
        (common, rest) = (rest, common % rest);
    }
    rate(track.timescale / common, length / common)
}

impl EditParts {
    /// The runs to encode, as the times their pictures are shown at.
    pub fn stretches(&self) -> Vec<Vec<Duration>> {
        let timescale = self.parts.movie.tracks[self.lead].timescale;
        self.stretches
            .iter()
            .map(|run| {
                self.shown[run.clone()]
                    .iter()
                    .map(|at| time(*at, timescale))
                    .collect()
            })
            .collect()
    }

    /// Bytes of the samples copied.
    pub fn copied_len(&self) -> u64 {
        self.parts
            .movie
            .tracks
            .iter()
            .zip(&self.ranges)
            .flat_map(|(track, (first, last))| &track.samples[*first..*last])
            .map(|sample| u64::from(sample.size))
            .sum()
    }

    /// Length of the file it was read from.
    pub fn source_len(&self) -> u64 {
        self.parts.source_len
    }

    /// Ticks per second of the video.
    fn timescale(&self) -> u32 {
        self.parts.movie.tracks[self.lead].timescale
    }

    /// The new file, whose encoded packets `made` lie one after the other
    /// in a file read after the source. `track` describes them; an exact cut
    /// keeps the description of the source.
    ///
    /// # Errors
    ///
    /// Packets that are not one per picture.
    pub fn build(self, made: &[Vec<Made>], track: &VideoTrackConfig) -> Result<Defragmented> {
        self.join(made, Some(track))
    }

    /// The new file when no picture is encoded.
    ///
    /// # Errors
    ///
    /// The edit encodes some.
    pub fn copied(self) -> Result<Defragmented> {
        self.join(&[], None)
    }

    fn join(
        mut self,
        made: &[Vec<Made>],
        track: Option<&VideoTrackConfig>,
    ) -> Result<Defragmented> {
        let missing = DefragmentError::Malformed("a picture was not encoded once");
        let whole = self.stretches.len() == made.len()
            && self.stretches.iter().zip(made).all(|(run, made)| {
                let mut pictures: Vec<usize> = made.iter().map(|made| made.picture).collect();
                pictures.sort_unstable();
                pictures.into_iter().eq(0..run.len())
            });
        if !whole {
            return Err(missing);
        }
        let mut timed = self.copied_runs();
        let made_len = self.made_runs(made, &mut timed);
        // Stable: the chunks of a track stay in order.
        timed.sort_by_key(|(at, _)| *at);
        let runs = timed.into_iter().map(|(_, run)| run).collect();

        let start = self.start;
        for (index, range) in self.ranges.iter().enumerate() {
            if index != self.lead {
                keep(&mut self.parts.movie.tracks[index], *range, start)?;
            }
        }
        match (self.edit, track) {
            (Edit::Exact, _) => self.exact_track(made)?,
            (Edit::Whole, Some(track)) => self.whole_track(made, track)?,
            (Edit::Whole, None) => return Err(DefragmentError::Malformed("no picture")),
        }
        let ftyp = if self.quicktime {
            let mut out = Vec::new();
            write_box(&mut out, *b"ftyp", |out| {
                out.extend_from_slice(&self.parts.ftyp);
            });
            out
        } else {
            new_ftyp(&self.parts.ftyp)
        };
        let len = self.parts.source_len + made_len;
        build(ftyp, &self.parts.movie, runs, len)
    }

    /// The runs of the source that are copied, each with when it is decoded.
    fn copied_runs(&self) -> Vec<(Duration, Run)> {
        let tracks = &self.parts.movie.tracks;
        let times: Vec<Vec<Duration>> = tracks
            .iter()
            .map(|track| {
                decoding_times(track)
                    .map(|(at, _)| time(at - track.edit, track.timescale))
                    .collect()
            })
            .collect();
        let mut next: Vec<usize> = self.ranges.iter().map(|(first, _)| *first).collect();
        cut_runs(tracks, &self.parts.runs, &self.ranges)
            .into_iter()
            .map(|run| {
                let at = times[run.track][next[run.track]];
                next[run.track] += run.count as usize;
                (at, run)
            })
            .collect()
    }

    /// Add the runs of the packets `made` to `runs`; returns their bytes.
    fn made_runs(&self, made: &[Vec<Made>], runs: &mut Vec<(Duration, Run)>) -> u64 {
        let track = &self.parts.movie.tracks[self.lead];
        let decoded: Vec<Duration> = match self.edit {
            Edit::Exact => decoding_times(track)
                .map(|(at, _)| time(at - track.edit, track.timescale))
                .collect(),
            Edit::Whole => self
                .shown
                .iter()
                .map(|at| time(*at, track.timescale))
                .collect(),
        };
        let mut source = self.parts.source_len;
        for (run, made) in self.stretches.iter().zip(made) {
            let mut chunk: Option<(Duration, Run)> = None;
            for (index, made) in run.clone().zip(made) {
                let at = decoded[index];
                if chunk.as_ref().is_some_and(|(from, _)| at >= *from + CHUNK) {
                    runs.extend(chunk.take());
                }
                let (_, run) = chunk.get_or_insert((
                    at,
                    Run {
                        track: self.lead,
                        source,
                        len: 0,
                        count: 0,
                    },
                ));
                run.len += u64::from(made.size);
                run.count += 1;
                source += u64::from(made.size);
            }
            runs.extend(chunk);
        }
        source - self.parts.source_len
    }

    /// The video's samples with those of `made` in the place of the ones
    /// they replace.
    fn exact_track(&mut self, made: &[Vec<Made>]) -> Result<()> {
        let track = &mut self.parts.movie.tracks[self.lead];
        let decoded: Vec<i64> = decoding_times(track).map(|(at, _)| at).collect();
        for (run, made) in self.stretches.iter().zip(made) {
            for (index, made) in run.clone().zip(made) {
                let shown = self.shown[run.start + made.picture] + track.edit;
                let sample = &mut track.samples[index];
                sample.size = made.size;
                sample.sync = made.sync;
                sample.offset = i32::try_from(shown - decoded[index])
                    .map_err(|_| DefragmentError::Malformed("time"))?;
            }
        }
        let copied = self.ranges[self.lead];
        let kept = self
            .stretches
            .iter()
            .map(|run| (run.start, run.end))
            .chain((copied.0 < copied.1).then_some(copied));
        let first = kept.clone().map(|(first, _)| first).min().unwrap_or(0);
        let last = kept.map(|(_, last)| last).max().unwrap_or(0);
        keep(track, (first, last), self.start)
    }

    /// A video of the packets `made` alone, described by `config`.
    fn whole_track(&mut self, made: &[Vec<Made>], config: &VideoTrackConfig) -> Result<()> {
        let refused = |_| DefragmentError::Unsupported("a video the MP4 writers refuse");
        let config = VideoTrackConfig {
            timescale: self.timescale(),
            ..config.clone()
        };
        let init = init_segment(vec![TrackConfig::Video(config)], None).map_err(refused)?;
        let boxes = children(&init)?;
        let moov = find(&boxes, *b"moov").ok_or(DefragmentError::Malformed("no moov"))?;
        let described = read_movie(moov.payload.to_vec())?
            .tracks
            .pop()
            .ok_or(DefragmentError::Malformed("no track"))?;
        let track = &mut self.parts.movie.tracks[self.lead];
        let length = track.samples.last().map_or(0, |last| last.duration);
        let malformed = || DefragmentError::Malformed("time");
        let mut samples = Vec::new();
        for (run, made) in self.stretches.iter().zip(made) {
            for (index, made) in run.clone().zip(made) {
                let at = self.shown[index];
                let duration = match self.shown.get(index + 1) {
                    Some(next) => u32::try_from(*next - at).map_err(|_| malformed())?,
                    None => length,
                };
                let shown = self.shown[run.start + made.picture];
                samples.push(Sample {
                    size: made.size,
                    duration,
                    offset: i32::try_from(shown - at).map_err(|_| malformed())?,
                    sync: made.sync,
                });
            }
        }
        // Its own clock starts with its first picture.
        *track = Track {
            id: track.id,
            trak: with_track_id(&described.trak, track.id)?,
            first_dts: Some(0),
            edit: 0,
            samples,
            ..described
        };
        track.max_pts = decoding_times(track)
            .map(|(at, sample)| at + i64::from(sample.offset))
            .max()
            .unwrap_or(0);
        Ok(())
    }
}

/// `trak` with the track identifier `id` in its header.
fn with_track_id(trak: &[u8], id: u32) -> Result<Vec<u8>> {
    let mut out = trak.to_vec();
    let mut at = 0;
    for child in children(trak)? {
        if &child.kind == b"tkhd" {
            let header = at + child.whole.len() - child.payload.len();
            let field = header
                + if child.payload.first() == Some(&1) {
                    20
                } else {
                    12
                };
            out.get_mut(field..field + 4)
                .ok_or(DefragmentError::Malformed("no tkhd"))?
                .copy_from_slice(&id.to_be_bytes());
            return Ok(out);
        }
        at += child.whole.len();
    }
    Err(DefragmentError::Malformed("no tkhd"))
}

/// Two files read as one, the second after the first.
#[derive(Debug)]
pub struct Joined<A, B> {
    first: A,
    second: B,
    /// Length of the first, and of both.
    lens: (u64, u64),
    at: u64,
}

impl<A: Read + Seek, B: Read + Seek> Joined<A, B> {
    /// `first`, then `second`.
    ///
    /// # Errors
    ///
    /// Their lengths cannot be read.
    pub fn new(mut first: A, mut second: B) -> io::Result<Self> {
        let len = first.seek(SeekFrom::End(0))?;
        let both = len + second.seek(SeekFrom::End(0))?;
        Ok(Self {
            first,
            second,
            lens: (len, both),
            at: both,
        })
    }
}

impl<A: Read + Seek, B: Read + Seek> Read for Joined<A, B> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (first, _) = self.lens;
        let read = if self.at < first {
            let most = usize::try_from(first - self.at).unwrap_or(usize::MAX);
            let most = most.min(buffer.len());
            self.first.read(&mut buffer[..most])?
        } else {
            self.second.read(buffer)?
        };
        self.at += read as u64;
        if read > 0 && self.at == first {
            self.second.seek(SeekFrom::Start(0))?;
        }
        Ok(read)
    }
}

impl<A: Read + Seek, B: Read + Seek> Seek for Joined<A, B> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (first, both) = self.lens;
        let to = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => both.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        if to < first {
            self.first.seek(SeekFrom::Start(to))?;
        } else {
            self.second.seek(SeekFrom::Start(to - first))?;
        }
        self.at = to;
        Ok(to)
    }
}

#[cfg(test)]
#[path = "remux_edit_tests.rs"]
mod tests;
