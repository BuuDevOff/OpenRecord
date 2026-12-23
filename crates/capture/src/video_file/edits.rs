//! When the tracks of an MP4 or MOV file start, where Media Foundation
//! says otherwise (ADR-0333).
//!
//! Each track of such a file has an *edit list*: how long it waits before
//! it starts (empty edits), and which instant of its media it then starts
//! at. A video whose pictures are not stored in the order they are shown
//! starts one to three pictures into its media, and an AAC track after
//! the samples its encoder adds. Media Foundation follows only a part of
//! it, measured on Windows 11: it never waits, and it starts at the
//! beginning of the media when the track has a single edit that says its
//! length, which is what most programs write. The sound then comes a
//! picture or two before its picture, or as early as it should have
//! waited.
//!
//! [`Shifts::of`] reads the edit lists and says what is left to add to the
//! times Media Foundation gives. Anything it does not know, or a file
//! that is damaged or of another kind, is left as Media Foundation reads
//! it. Matroska files have a delay instead ([`matroska`]).

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

use super::matroska;

/// Media Foundation's time units in one second.
const UNITS: i128 = 10_000_000;

/// Boxes looked at in one place of the file, and edits in one list.
const MOST: usize = 1_024;

/// Longest shift believed: ten minutes.
const LONGEST: i64 = 600 * 10_000_000;

/// What to add to the times of the first video track and of the first
/// audio track, in Media Foundation's units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Shifts {
    pub(crate) video: i64,
    pub(crate) audio: i64,
}

impl Shifts {
    /// The shifts of the file at `path`: none when it has no edit list and
    /// no codec delay, or cannot be read.
    pub(crate) fn of(path: &Path) -> Self {
        File::open(path)
            .ok()
            .and_then(|file| {
                let mut file = BufReader::with_capacity(512, file);
                if bytes(&mut file)? == matroska::MAGIC {
                    matroska::shifts(&mut file)
                } else {
                    read(&mut file)
                }
            })
            .unwrap_or_default()
    }
}

type Kind = [u8; 4];

/// A box of the file: its kind and where what it holds is.
type Found = (Kind, Range<u64>);

/// One entry of an edit list.
#[derive(Clone, Copy)]
struct Edit {
    /// Its length, in the movie's time scale.
    length: u64,
    /// The instant of the media it starts at; `None` for an empty edit.
    from: Option<u64>,
}

/// A video or audio track.
struct Track {
    kind: Kind,
    /// Its media's time units in one second.
    scale: u32,
    /// The length of its media in them; 0 when it does not say.
    length: u64,
    edits: Vec<Edit>,
}

pub(super) fn bytes<const N: usize>(file: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn number(file: &mut impl Read, long: bool) -> Option<u64> {
    if long {
        bytes(file).map(u64::from_be_bytes)
    } else {
        bytes(file).map(|read| u64::from(u32::from_be_bytes(read)))
    }
}

/// The boxes in `within`, up to the first one of kind `last`.
fn boxes(
    file: &mut (impl Read + Seek),
    within: &Range<u64>,
    last: Option<Kind>,
) -> Option<Vec<Found>> {
    let mut found = Vec::new();
    let mut at = within.start;
    while at + 8 <= within.end && found.len() < MOST {
        file.seek(SeekFrom::Start(at)).ok()?;
        let short = number(file, false)?;
        let kind: Kind = bytes(file)?;
        let (header, size) = match short {
            0 => (8, within.end - at),
            1 => (16, number(file, true)?),
            size => (8, size),
        };
        let end = at.checked_add(size)?;
        if size < header || end > within.end {
            return None;
        }
        found.push((kind, at + header..end));
        if last == Some(kind) {
            break;
        }
        at = end;
    }
    Some(found)
}

/// Go to what the first of `boxes` of kind `kind` holds.
fn enter(file: &mut impl Seek, boxes: &[Found], kind: Kind) -> Option<Range<u64>> {
    let (_, held) = boxes.iter().find(|(found, _)| *found == kind)?;
    file.seek(SeekFrom::Start(held.start)).ok()?;
    Some(held.clone())
}

/// The time scale and the length an `mvhd` or `mdhd` box says.
fn clock(file: &mut (impl Read + Seek)) -> Option<(u32, u64)> {
    let [version, ..] = bytes::<4>(file)?;
    let long = version == 1;
    // Its two dates.
    file.seek(SeekFrom::Current(if long { 16 } else { 8 }))
        .ok()?;
    let scale = u32::from_be_bytes(bytes(file)?);
    let length = number(file, long)?;
    (scale > 0).then_some((scale, length))
}

/// The entries of an `elst` box.
fn edits(file: &mut impl Read) -> Option<Vec<Edit>> {
    let [version, ..] = bytes::<4>(file)?;
    let long = version == 1;
    let count = usize::try_from(number(file, false)?).ok()?;
    (0..count)
        .map(|_| {
            let length = number(file, long)?;
            let from = number(file, long)?;
            let empty = if long { u64::MAX } else { u64::from(u32::MAX) };
            // Played at another speed: not followed.
            let normal = bytes::<4>(file)? == [0, 1, 0, 0];
            normal.then_some(Edit {
                length,
                from: (from != empty).then_some(from),
            })
        })
        .take(MOST)
        .collect()
}

fn track(file: &mut (impl Read + Seek), within: &Range<u64>) -> Option<Track> {
    let parts = boxes(file, within, None)?;
    let media = enter(file, &parts, *b"mdia")?;
    let media = boxes(file, &media, None)?;
    enter(file, &media, *b"hdlr")?;
    let [.., a, b, c, d] = bytes::<12>(file)?;
    enter(file, &media, *b"mdhd")?;
    let (scale, length) = clock(file)?;
    let mut track = Track {
        kind: [a, b, c, d],
        scale,
        length,
        edits: Vec::new(),
    };
    if let Some(list) = enter(file, &parts, *b"edts") {
        let list = boxes(file, &list, None)?;
        enter(file, &list, *b"elst")?;
        track.edits = edits(file)?;
    }
    Some(track)
}

impl Track {
    /// How long the track waits, and how much later than it should Media
    /// Foundation starts its media, in its units. `None` when its edits
    /// are more than a wait and one run of the media.
    fn wait_and_late(&self, movie: u32) -> Option<(i64, i64)> {
        let units = |ticks: u64, scale: u32| {
            i64::try_from(i128::from(ticks) * UNITS / i128::from(scale)).ok()
        };
        let Some((run, waits)) = self.edits.split_last() else {
            return Some((0, 0));
        };
        let wait = waits.iter().try_fold(0_u64, |wait, edit| {
            edit.from.is_none().then(|| wait.checked_add(edit.length))?
        })?;
        let from = run.from?;
        if self.length > 0 && from >= self.length {
            // Past its end: nothing of the track would be left.
            return None;
        }
        let ignored = waits.is_empty() && run.length > 0;
        let late = if ignored { from } else { 0 };
        Some((units(wait, movie)?, units(late, self.scale)?))
    }
}

fn read(file: &mut (impl Read + Seek)) -> Option<Shifts> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let top = boxes(file, &(0..end), Some(*b"moov"))?;
    let movie = enter(file, &top, *b"moov")?;
    let parts = boxes(file, &movie, None)?;
    enter(file, &parts, *b"mvhd")?;
    let (movie, _) = clock(file)?;
    let mut tracks = Vec::new();
    for (_, within) in parts.iter().filter(|(kind, _)| kind == b"trak") {
        // A track of another kind may lack what these have.
        tracks.extend(track(file, within));
    }
    // Both tracks are moved, or none: moving one alone could part them.
    let of = |kind: &Kind| match tracks.iter().find(|track| track.kind == *kind) {
        Some(track) => track.wait_and_late(movie).map(Some),
        None => Some(None),
    };
    let (video, audio) = (of(b"vide")?, of(b"soun")?);
    // What both of them wait is not waited: the file starts at once.
    let both = [video, audio].into_iter().flatten();
    let base = both.map(|(wait, _)| wait).min()?;
    let shift = |track: Option<(i64, i64)>| {
        let (wait, late) = track.unwrap_or((base, 0));
        let shift = (wait - base).checked_sub(late)?;
        (shift.abs() <= LONGEST).then_some(shift)
    };
    Some(Shifts {
        video: shift(video)?,
        audio: shift(audio)?,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// A box of `kind` holding `parts`.
    fn boxed(kind: Kind, parts: &[Vec<u8>]) -> Vec<u8> {
        let held = parts.concat();
        let size = u32::try_from(held.len() + 8).unwrap();
        [size.to_be_bytes().to_vec(), kind.to_vec(), held].concat()
    }

    fn words(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_be_bytes()).collect()
    }

    const EMPTY: u32 = u32::MAX;
    const NORMAL: u32 = 0x0001_0000;

    /// A track of three seconds at `scale` with `edits`, each a length and
    /// where it starts.
    fn track_of(kind: Kind, scale: u32, edits: &[(u32, u32)]) -> Vec<u8> {
        let clock = boxed(*b"mdhd", &[words(&[0, 0, 0, scale, 3 * scale, 0])]);
        let handler = boxed(*b"hdlr", &[words(&[0, 0]), kind.to_vec(), words(&[0; 4])]);
        let media = boxed(*b"mdia", &[clock, handler]);
        if edits.is_empty() {
            return boxed(*b"trak", &[media]);
        }
        let mut list = words(&[0, u32::try_from(edits.len()).unwrap()]);
        for &(length, from) in edits {
            list.extend(words(&[length, from, NORMAL]));
        }
        let list = boxed(*b"edts", &[boxed(*b"elst", &[list])]);
        boxed(
            *b"trak",
            &[boxed(*b"tkhd", &[words(&[0; 21])]), list, media],
        )
    }

    /// A file whose movie counts in milliseconds, its index after its data
    /// as a program that writes once does.
    fn file(tracks: &[Vec<u8>]) -> Vec<u8> {
        let head = boxed(*b"mvhd", &[words(&[0, 0, 0, 1_000, 3_000, 0])]);
        let movie = boxed(*b"moov", &[vec![head], tracks.to_vec()].concat());
        let mut data = words(&[1]);
        data.extend(b"mdat");
        data.extend((16_u64 + 500).to_be_bytes());
        data.extend([0; 500]);
        [boxed(*b"ftyp", &[b"isom".to_vec()]), data, movie].concat()
    }

    fn shifts(tracks: &[Vec<u8>]) -> Option<(i64, i64)> {
        let shifts = read(&mut Cursor::new(file(tracks)))?;
        Some((shifts.video / 10_000, shifts.audio / 10_000))
    }

    #[test]
    fn a_track_starts_where_its_single_edit_says() {
        // Two pictures at 30 fps, and 1024 samples.
        let video = track_of(*b"vide", 15_360, &[(3_000, 1_024)]);
        let audio = track_of(*b"soun", 48_000, &[(3_000, 1_024)]);
        assert_eq!(shifts(&[video.clone(), audio]), Some((-66, -21)));
        assert_eq!(shifts(&[video]), Some((-66, 0)));
        // Of no length, as fragmented files have it: followed already.
        let video = track_of(*b"vide", 15_360, &[(0, 1_024)]);
        assert_eq!(shifts(&[video]), Some((0, 0)));
        assert_eq!(shifts(&[track_of(*b"vide", 600, &[])]), Some((0, 0)));
    }

    #[test]
    fn a_track_that_waits_does_but_not_for_what_both_wait() {
        let video = track_of(*b"vide", 15_360, &[(3_000, 1_024)]);
        let late = track_of(*b"soun", 48_000, &[(500, EMPTY), (3_000, 1_024)]);
        assert_eq!(shifts(&[video, late.clone()]), Some((-66, 500)));
        let later = track_of(*b"vide", 600, &[(2_000, EMPTY), (3_000, 0)]);
        assert_eq!(shifts(&[late, later]), Some((1_500, 0)));
    }

    #[test]
    fn what_is_not_known_or_damaged_is_left_alone() {
        let video = track_of(*b"vide", 15_360, &[(3_000, 1_024)]);
        let cut = track_of(*b"soun", 48_000, &[(1_000, 0), (1_000, 96_000)]);
        assert_eq!(shifts(&[video.clone(), cut]), None, "two runs");
        let past = track_of(*b"soun", 48_000, &[(3_000, 144_000)]);
        assert_eq!(shifts(&[video.clone(), past]), None, "past its end");
        let ages = track_of(*b"soun", 48_000, &[(u32::MAX - 1, EMPTY), (3_000, 0)]);
        assert_eq!(shifts(&[video.clone(), ages]), None, "weeks of silence");
        assert_eq!(shifts(&[track_of(*b"tmcd", 600, &[])]), None);
        let whole = file(&[video]);
        for length in 0..whole.len() {
            let _ = read(&mut Cursor::new(&whole[..length]));
        }
        for at in 0..whole.len() {
            for with in [0, 1, u8::MAX] {
                let mut damaged = whole.clone();
                damaged[at] = with;
                let _ = read(&mut Cursor::new(damaged));
            }
        }
    }
}
