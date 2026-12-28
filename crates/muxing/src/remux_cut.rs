//! Cut a finished file between two of its times without decoding it
//! (`TASK.md` 18.4b, ADR-0390).
//!
//! [`plan_cut`] reads a fragmented MP4, a classic MP4 or MOV, a Matroska or
//! a WebM file as the remuxes do, keeps the samples of the part asked for
//! and plans a classic file of them, which
//! [`write_defragmented`](super::write_defragmented) writes.
//!
//! A video can only start at a keyframe: the part starts at the last one
//! shown at or before the start asked for. It ends with the last picture
//! shown before the end asked for, and with the ones decoded before it. The
//! sound starts with the picture: the packets a decoder needs before that
//! are kept and left out by the edit list, as at the start of a recording.

use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

use super::matroska::{matroska_parts, EBML_MAGIC};
use super::{
    build, check_in_mdats, children, find, fragmented_parts, movie_of, new_ftyp, read_payload,
    read_top, u32_at, u64_at, DefragmentError, Defragmented, Movie, Parts, Result, Run, Sample,
    Track, MAX_MOVIE_BOX,
};
use crate::boxes::write_box;

/// How far after the start asked for a keyframe may be and still be the one
/// meant: a position on the screen is a rounded time.
const NEAR: Duration = Duration::from_millis(20);
/// The sound an Opus decoder needs before the first that is heard
/// (RFC 7845 §4.6).
const OPUS_PREROLL: Duration = Duration::from_millis(80);

/// A cut found in a file.
#[derive(Debug)]
pub struct CutParts {
    /// What to write.
    pub file: Defragmented,
    /// Where the part starts in the source.
    pub start: Duration,
    /// Where it ends.
    pub end: Duration,
    /// Whether the new file is a QuickTime one, as its source is.
    pub quicktime: bool,
}

/// Plan the part of `input`, a finished file, from `start` to `end`. Reads
/// only.
///
/// # Errors
///
/// Why it cannot be cut: what the remuxes refuse, a classic file whose edit
/// lists hold more than an empty edit or one edit, or nothing between the
/// two times.
pub fn plan_cut<R: Read + Seek>(input: &mut R, start: Duration, end: Duration) -> Result<CutParts> {
    let mut parts = read_parts(input)?;
    let quicktime = parts.ftyp.get(..4) == Some(&b"qt  "[..]);
    let lead = parts
        .movie
        .tracks
        .iter()
        .position(is_video)
        .or_else(|| {
            parts
                .movie
                .tracks
                .iter()
                .position(|t| !t.samples.is_empty())
        })
        .ok_or(DefragmentError::Unsupported("a file without samples"))?;
    let kept = lead_range(&parts.movie.tracks[lead], start, end)?;
    let start = kept.start;
    let end = kept.end;
    let mut ranges = Vec::with_capacity(parts.movie.tracks.len());
    for (index, track) in parts.movie.tracks.iter_mut().enumerate() {
        let range = if index == lead {
            kept.samples
        } else {
            range_within(track, start, end)
        };
        ranges.push(range);
    }
    let runs = cut_runs(&parts.movie.tracks, &parts.runs, &ranges);
    for (track, range) in parts.movie.tracks.iter_mut().zip(&ranges) {
        keep(track, *range, start)?;
    }
    let ftyp = if quicktime {
        let mut out = Vec::new();
        write_box(&mut out, *b"ftyp", |out| out.extend_from_slice(&parts.ftyp));
        out
    } else {
        new_ftyp(&parts.ftyp)
    };
    Ok(CutParts {
        file: build(ftyp, &parts.movie, runs, parts.source_len)?,
        start,
        end,
        quicktime,
    })
}

/// Read `input` whatever its container is.
pub(super) fn read_parts<R: Read + Seek>(input: &mut R) -> Result<Parts> {
    let len = input.seek(SeekFrom::End(0))?;
    input.seek(SeekFrom::Start(0))?;
    let mut magic = [0; 4];
    input.read_exact(&mut magic)?;
    if magic == EBML_MAGIC {
        return matroska_parts(input);
    }
    let mut at = 0;
    while at < len {
        let top = read_top(input, at, len)?;
        if &top.kind == b"moov" {
            let payload = read_payload(input, &top, MAX_MOVIE_BOX)?;
            return if find(&children(&payload)?, *b"mvex").is_some() {
                fragmented_parts(input)
            } else {
                classic_parts(input, payload, len)
            };
        }
        at = top.at + top.size;
    }
    Err(DefragmentError::Unsupported("a file without moov"))
}

pub(super) fn is_video(track: &Track) -> bool {
    let handler = || {
        let boxes = children(&track.trak).ok()?;
        let mdia = children(find(&boxes, *b"mdia")?.payload).ok()?;
        find(&mdia, *b"hdlr")?
            .payload
            .get(8..12)
            .map(<[u8]>::to_vec)
    };
    !track.samples.is_empty() && handler().as_deref() == Some(b"vide")
}

/// The four letters of the track's codec.
fn codec(track: &Track) -> Option<[u8; 4]> {
    let boxes = children(&track.trak).ok()?;
    let mdia = children(find(&boxes, *b"mdia")?.payload).ok()?;
    let minf = children(find(&mdia, *b"minf")?.payload).ok()?;
    let stbl = children(find(&minf, *b"stbl")?.payload).ok()?;
    find(&stbl, *b"stsd")?.payload.get(12..16)?.try_into().ok()
}

/// `time` in ticks of `timescale`, rounded to the nearest.
pub(super) fn ticks(time: Duration, timescale: u32) -> i64 {
    let ticks = (time.as_nanos() * u128::from(timescale) + 500_000_000) / 1_000_000_000;
    i64::try_from(ticks).unwrap_or(i64::MAX)
}

/// The first tick at or after `time`, but for a hundredth of a tick: a
/// picture's time in nanoseconds is a rounded one.
pub(super) fn ticks_after(time: Duration, timescale: u32) -> i64 {
    let ticks = (time.as_nanos() * u128::from(timescale) + 990_000_000) / 1_000_000_000;
    i64::try_from(ticks).unwrap_or(i64::MAX)
}

pub(super) fn time(ticks: i64, timescale: u32) -> Duration {
    Duration::from_nanos(super::rescale(ticks, timescale, 1_000_000_000))
}

/// Each sample's decoding time on the recording's timeline.
pub(super) fn decoding_times(track: &Track) -> impl Iterator<Item = (i64, &Sample)> {
    let first = track.first_dts.unwrap_or(0);
    let mut next = i64::try_from(first).unwrap_or(i64::MAX);
    track.samples.iter().map(move |sample| {
        let at = next;
        next = next.saturating_add(i64::from(sample.duration));
        (at, sample)
    })
}

/// Samples of a track, from the first to before the second.
pub(super) type Range = (usize, usize);

/// What the track the cut follows keeps.
struct Lead {
    samples: Range,
    start: Duration,
    end: Duration,
}

/// The samples of `track` from the keyframe at or before `start` to what is
/// shown last before `end`.
fn lead_range(track: &Track, start: Duration, end: Duration) -> Result<Lead> {
    let near = ticks(start + NEAR, track.timescale);
    let end = ticks_after(end, track.timescale);
    // Where each sample is shown, from the start of the presentation.
    let shown: Vec<i64> = decoding_times(track)
        .map(|(at, sample)| at + i64::from(sample.offset) - track.edit)
        .collect();
    let mut keys = (0..shown.len()).filter(|index| track.samples[*index].sync);
    let first = keys
        .next()
        .ok_or(DefragmentError::Unsupported("a video without a keyframe"))?;
    let key = keys
        .take_while(|index| shown[*index] <= near)
        .last()
        .unwrap_or(first);
    let begins = shown[key];
    // Every picture shown before the end, then those shown before the last
    // of what these need: a picture may be decoded before earlier ones.
    let mut until = end;
    let mut last = key;
    loop {
        let found = (key..shown.len())
            .rev()
            .find(|index| shown[*index] < until)
            .unwrap_or(key);
        if found <= last {
            break;
        }
        last = found;
        until = shown[key..=last].iter().copied().max().unwrap_or(until);
    }
    let ends = (key..=last)
        .map(|index| shown[index].saturating_add(i64::from(track.samples[index].duration)))
        .max()
        .unwrap_or(begins);
    if end <= begins || ends <= begins {
        return Err(DefragmentError::Unsupported("nothing between the times"));
    }
    Ok(Lead {
        samples: (key, last + 1),
        start: time(begins, track.timescale),
        end: time(ends, track.timescale),
    })
}

/// The samples of `track` heard from `start` to `end`, with those its
/// decoder needs before.
pub(super) fn range_within(track: &Track, start: Duration, end: Duration) -> Range {
    let from = ticks(start, track.timescale).saturating_add(track.edit);
    let to = ticks(end, track.timescale).saturating_add(track.edit);
    let codec = codec(track);
    let needed = if codec == Some(*b"Opus") {
        ticks(OPUS_PREROLL, track.timescale)
    } else {
        0
    };
    let mut range: Option<Range> = None;
    for (index, (at, sample)) in decoding_times(track).enumerate() {
        let ends = at.saturating_add(i64::from(sample.duration));
        if ends > from.saturating_sub(needed) && at < to {
            range = Some((range.map_or(index, |(first, _)| first), index + 1));
        }
    }
    let Some((first, last)) = range else {
        return (0, 0);
    };
    // An AAC packet is heard with the one before it.
    let before = usize::from(codec == Some(*b"mp4a"));
    (first.saturating_sub(before), last)
}

/// Keep only the samples of `range`, the presentation now starting `start`
/// after where it did.
pub(super) fn keep(track: &mut Track, range: Range, start: Duration) -> Result<()> {
    let (first, last) = range;
    let times: Vec<i64> = decoding_times(track).map(|(at, _)| at).collect();
    track.first_dts = match times.get(first) {
        Some(at) if first < last => {
            Some(u64::try_from(*at).map_err(|_| DefragmentError::Malformed("time"))?)
        }
        _ => None,
    };
    track.samples.truncate(last);
    track.samples.drain(..first.min(last));
    track.edit = track.edit.saturating_add(ticks(start, track.timescale));
    track.max_pts = times[first.min(times.len())..]
        .iter()
        .zip(&track.samples)
        .map(|(at, sample)| at.saturating_add(i64::from(sample.offset)))
        .max()
        .unwrap_or(0);
    Ok(())
}

/// What `runs` hold of the samples of `ranges`, one range per track.
pub(super) fn cut_runs(tracks: &[Track], runs: &[Run], ranges: &[Range]) -> Vec<Run> {
    let mut next = vec![0_usize; tracks.len()];
    let mut cut = Vec::new();
    for run in runs {
        let begins = next[run.track];
        let ends = begins + run.count as usize;
        next[run.track] = ends;
        let (first, last) = ranges[run.track];
        let (from, to) = (first.max(begins), last.min(ends));
        if from >= to {
            continue;
        }
        let bytes = |from: usize, to: usize| -> u64 {
            tracks[run.track].samples[from..to]
                .iter()
                .map(|sample| u64::from(sample.size))
                .sum()
        };
        cut.push(Run {
            track: run.track,
            source: run.source + bytes(begins, from),
            len: bytes(from, to),
            count: u32::try_from(to - from).unwrap_or(u32::MAX),
        });
    }
    cut
}

/// A classic MP4 or MOV: its samples are in the tables of its `moov`.
fn classic_parts<R: Read + Seek>(input: &mut R, moov: Vec<u8>, len: u64) -> Result<Parts> {
    let ftyp = read_top(input, 0, len)?;
    if &ftyp.kind != b"ftyp" {
        return Err(DefragmentError::Unsupported("a file without ftyp"));
    }
    let brands = read_payload(input, &ftyp, 4_096)?;
    let mut mdats = Vec::new();
    let mut at = ftyp.size;
    while at < len {
        let top = read_top(input, at, len)?;
        if &top.kind == b"mdat" {
            mdats.push((top.at + top.header_len, top.at + top.size));
        }
        at = top.at + top.size;
    }
    let mut movie = movie_of(moov, None)?;
    let mut runs = Vec::new();
    let mut samples_left = len;
    for index in 0..movie.tracks.len() {
        classic_track(&mut movie, index, &mut runs, &mut samples_left)?;
    }
    // As they lie in the file, so that the copy reads it forwards.
    runs.sort_by_key(|run| run.source);
    check_in_mdats(&runs, &mdats)?;
    Ok(Parts {
        ftyp: brands,
        movie,
        runs,
        source_len: len,
    })
}

/// The `(count, value)` runs of `table`, an `stts` or `ctts`, each count
/// taken from `left`.
fn table_runs(table: &[u8], mut left: usize) -> Result<Vec<u32>> {
    let mut values = Vec::with_capacity(left);
    for entry in 0..u32_at(table, 4)? as usize {
        let count = u32_at(table, 8 + entry * 8)? as usize;
        let value = u32_at(table, 12 + entry * 8)?;
        left = left
            .checked_sub(count)
            .ok_or(DefragmentError::Malformed("a table of too many samples"))?;
        values.resize(values.len() + count, value);
    }
    if left == 0 {
        Ok(values)
    } else {
        Err(DefragmentError::Malformed("a table of too few samples"))
    }
}

/// Fill track `index` of `movie` from its sample tables, and add its chunks
/// to `runs`.
fn classic_track(
    movie: &mut Movie,
    index: usize,
    runs: &mut Vec<Run>,
    samples_left: &mut u64,
) -> Result<()> {
    let movie_timescale = movie.timescale;
    let track = &mut movie.tracks[index];
    let held = std::mem::take(&mut track.trak);
    let boxes = children(&held)?;
    let inside = |boxes: &[super::Child<'_>], kind: [u8; 4]| {
        find(boxes, kind)
            .map(|child| child.payload.to_vec())
            .ok_or(DefragmentError::Malformed("no sample tables"))
    };
    let mdia = inside(&boxes, *b"mdia")?;
    let minf = inside(&children(&mdia)?, *b"minf")?;
    let stbl = inside(&children(&minf)?, *b"stbl")?;
    let tables = children(&stbl)?;
    let need = |kind: [u8; 4]| {
        find(&tables, kind)
            .map(|child| child.payload)
            .ok_or(DefragmentError::Malformed("no sample table"))
    };

    let stsz = need(*b"stsz")?;
    let constant = u32_at(stsz, 4)?;
    let samples = u32_at(stsz, 8)?;
    // Every sample takes a byte at least.
    *samples_left = samples_left
        .checked_sub(u64::from(samples))
        .ok_or(DefragmentError::Malformed("more samples than bytes"))?;
    let count = samples as usize;
    if constant == 0 && stsz.len().saturating_sub(12) / 4 < count {
        return Err(DefragmentError::Malformed("stsz"));
    }
    let durations = table_runs(need(*b"stts")?, count)?;
    let offsets = find(&tables, *b"ctts")
        .map(|ctts| table_runs(ctts.payload, count))
        .transpose()?;
    let mut sync = vec![true; count];
    if let Some(stss) = find(&tables, *b"stss") {
        sync.fill(false);
        for entry in 0..u32_at(stss.payload, 4)? as usize {
            let number = u32_at(stss.payload, 8 + entry * 4)? as usize;
            *number
                .checked_sub(1)
                .and_then(|at| sync.get_mut(at))
                .ok_or(DefragmentError::Malformed("stss"))? = true;
        }
    }
    let mut list = Vec::with_capacity(count);
    for at in 0..count {
        list.push(Sample {
            size: match constant {
                0 => u32_at(stsz, 12 + at * 4)?,
                size => size,
            },
            duration: durations[at],
            offset: offsets
                .as_ref()
                .map_or(0, |offsets| offsets[at].cast_signed()),
            sync: sync[at],
        });
    }
    classic_chunks(&tables, &list, index, runs)?;
    let (empty, media_time, shown) = classic_edits(&boxes)?;
    let empty = super::rescale(
        i64::try_from(empty).unwrap_or(i64::MAX),
        movie_timescale,
        track.timescale,
    );
    if track.opus {
        if let (Some(shown), Some(last)) = (shown, list.last_mut()) {
            // The edit list leaves out what the last packet holds past the
            // sound; less than a tick of the movie is its rounding.
            let stored: u64 = durations.iter().map(|ticks| u64::from(*ticks)).sum();
            let heard = super::rescale(
                i64::try_from(shown).unwrap_or(i64::MAX),
                movie_timescale,
                track.timescale,
            );
            let silent = stored.saturating_sub(heard.saturating_add(media_time.unsigned_abs()));
            track.defaults.duration = last.duration;
            match u32::try_from(silent) {
                Ok(silent)
                    if silent > track.timescale / movie_timescale && silent < last.duration =>
                {
                    last.duration -= silent;
                }
                _ => {}
            }
        }
    }
    track.samples = list;
    track.edit = media_time;
    track.first_dts = (count > 0).then_some(empty);
    drop(boxes);
    track.trak = held;
    Ok(())
}

/// The chunks of a track of `samples`, as runs of the track `index`.
fn classic_chunks(
    tables: &[super::Child<'_>],
    samples: &[Sample],
    index: usize,
    runs: &mut Vec<Run>,
) -> Result<()> {
    let malformed = || DefragmentError::Malformed("chunks");
    let stsc = find(tables, *b"stsc").ok_or_else(malformed)?.payload;
    let (offsets, wide) = match (find(tables, *b"co64"), find(tables, *b"stco")) {
        (Some(co64), _) => (co64.payload, true),
        (None, Some(stco)) => (stco.payload, false),
        (None, None) => return Err(malformed()),
    };
    let entries = u32_at(stsc, 4)? as usize;
    let mut entry = 0;
    let mut next = 0_usize;
    let mut before = 0;
    for chunk in 0..u32_at(offsets, 4)? {
        let at = chunk as usize;
        let source = if wide {
            u64_at(offsets, 8 + at * 8)?
        } else {
            u64::from(u32_at(offsets, 8 + at * 4)?)
        };
        // The runs are put in the file's order later: a track whose chunks
        // are not would have its samples mixed.
        if source < before {
            return Err(DefragmentError::Unsupported("chunks out of order"));
        }
        before = source;
        while entry + 1 < entries && u32_at(stsc, 8 + (entry + 1) * 12)? <= chunk + 1 {
            entry += 1;
        }
        let count = u32_at(stsc, 12 + entry * 12)?;
        let held = samples
            .get(next..next.saturating_add(count as usize))
            .ok_or_else(malformed)?;
        next += held.len();
        if count > 0 {
            runs.push(Run {
                track: index,
                source,
                len: held.iter().map(|sample| u64::from(sample.size)).sum(),
                count,
            });
        }
    }
    if next == samples.len() {
        Ok(())
    } else {
        Err(malformed())
    }
}

/// The edit list of a classic track: the empty edit it starts with, in
/// movie ticks, where its one edit starts in the media, and how long that
/// edit is.
fn classic_edits(trak: &[super::Child<'_>]) -> Result<(u64, i64, Option<u64>)> {
    let Some(edts) = find(trak, *b"edts") else {
        return Ok((0, 0, None));
    };
    let edts = children(edts.payload)?;
    let Some(elst) = find(&edts, *b"elst") else {
        return Ok((0, 0, None));
    };
    let elst = elst.payload;
    let long = elst.first() == Some(&1);
    let count = u32_at(elst, 4)? as usize;
    let edit = |index: usize| -> Result<(u64, i64)> {
        if long {
            let at = 8 + index * 20;
            Ok((u64_at(elst, at)?, u64_at(elst, at + 8)?.cast_signed()))
        } else {
            let at = 8 + index * 12;
            let media_time = i64::from(u32_at(elst, at + 4)?.cast_signed());
            Ok((u64::from(u32_at(elst, at)?), media_time))
        }
    };
    let several = DefragmentError::Unsupported("an edit list of several edits");
    match count {
        0 => Ok((0, 0, None)),
        1 => match edit(0)? {
            (_, ..0) => Err(DefragmentError::Unsupported("an empty edit alone")),
            (shown, media_time) => Ok((0, media_time, Some(shown))),
        },
        2 => match (edit(0)?, edit(1)?) {
            ((empty, -1), (shown, 0)) => Ok((empty, 0, Some(shown))),
            _ => Err(several),
        },
        _ => Err(several),
    }
}

#[cfg(test)]
#[path = "remux_cut_tests.rs"]
mod tests;
