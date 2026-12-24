//! What a classic MP4 or MOV file holds, read from its `moov` for the
//! recording library (ADR-0122, ADR-0264).
//!
//! The walker reads fragmented files; it takes a classic one for whole or
//! for nothing to repair without looking at its `moov`. The library lists
//! such files too: a recording finished in place, and a classic MP4 Open
//! Record made (a conversion, or a recording whose journal stayed behind
//! when it was moved or renamed). This module reads their duration and
//! tracks, and says whether Open Record wrote them: its muxers name the
//! video handler "Open Record video", which other programs' files do not
//! carry.
//!
//! Only headers are read, never the sample tables, whose size grows with
//! the length of the file. Every offset is checked: a file that is not
//! what it seems gives `None`.

use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::Path;
use std::time::Duration;

use openrecord_application::ports::recovery::{Content, TrackContent, TrackKind};

use crate::bmff::{children, read_body, read_header, BoxHeader, Fields, HeaderRead};
use crate::walk::fourcc_label;

/// The name Open Record's muxers give the handler of the video track.
const VIDEO_HANDLER: &[u8] = b"Open Record video";
/// Boxes looked at in one parent, or at the top of the file.
const MAX_BOXES: usize = 4_096;
/// Tracks read.
const MAX_TRACKS: usize = 64;
/// The largest header box held in memory (`mvhd`, `hdlr`, `stsd`…).
const MAX_BODY: u64 = 1 << 20;

/// What the `moov` of a classic file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClassicMovie {
    /// Its duration and tracks; no fragments, and no sample counted.
    pub content: Content,
    /// Whether Open Record's muxers wrote its video track.
    pub ours: bool,
}

/// Read the classic MP4 or MOV file at `path`; `None` when it cannot be
/// opened, or holds no `moov` this module can read.
pub(crate) fn read_classic(path: &Path) -> Option<ClassicMovie> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    read_movie(&mut file, len).ok().flatten()
}

fn read_movie<R: Read + Seek>(source: &mut R, len: u64) -> io::Result<Option<ClassicMovie>> {
    let Some(moov) = child(source, (0, len), *b"moov")? else {
        return Ok(None);
    };
    let Some(duration) = body(source, moov, *b"mvhd")?.and_then(|body| movie_duration(&body))
    else {
        return Ok(None);
    };
    let mut tracks = Vec::new();
    let mut ours = false;
    let mut at = moov.body_start();
    for _ in 0..MAX_BOXES {
        let Some(found) = next(source, at, moov.end)? else {
            break;
        };
        at = found.end;
        if found.kind == *b"trak" && tracks.len() < MAX_TRACKS {
            let Some((track, named_ours)) = read_track(source, found)? else {
                return Ok(None);
            };
            tracks.push(track);
            ours |= named_ours;
        }
    }
    Ok((!tracks.is_empty()).then(|| ClassicMovie {
        content: Content {
            bytes: len,
            duration,
            tracks,
            ..Content::default()
        },
        ours,
    }))
}

/// The track `trak`, and whether Open Record's muxers wrote its video.
fn read_track<R: Read + Seek>(
    source: &mut R,
    trak: BoxHeader,
) -> io::Result<Option<(TrackContent, bool)>> {
    let Some(mdia) = child(source, range(trak), *b"mdia")? else {
        return Ok(None);
    };
    let track_id = body(source, trak, *b"tkhd")?.and_then(|body| track_id(&body));
    let duration = body(source, mdia, *b"mdhd")?.and_then(|body| movie_duration(&body));
    let handler = body(source, mdia, *b"hdlr")?;
    let mut entries = None;
    if let Some(minf) = child(source, range(mdia), *b"minf")? {
        if let Some(stbl) = child(source, range(minf), *b"stbl")? {
            entries = body(source, stbl, *b"stsd")?;
        }
    }
    let codec = entries.and_then(|stsd| {
        let entry = children(stsd.get(8..)?).next()?.ok()?;
        Some(fourcc_label(entry.kind))
    });
    let (Some(track_id), Some(duration), Some(handler), Some(codec)) =
        (track_id, duration, handler, codec)
    else {
        return Ok(None);
    };
    let kind = match handler.get(8..12) {
        Some(b"vide") => TrackKind::Video,
        Some(b"soun") => TrackKind::Audio,
        _ => TrackKind::Other,
    };
    let ours = kind == TrackKind::Video && named_ours(&handler);
    let content = TrackContent {
        track_id,
        kind,
        codec,
        samples: 0,
        duration,
    };
    Ok(Some((content, ours)))
}

/// Whether the `hdlr` payload `handler` carries [`VIDEO_HANDLER`]: as a C
/// string in MP4, after its length in QuickTime.
fn named_ours(handler: &[u8]) -> bool {
    let name = handler.get(24..).unwrap_or_default();
    name.starts_with(VIDEO_HANDLER)
        || name
            .get(1..)
            .is_some_and(|name| name.starts_with(VIDEO_HANDLER))
}

/// The duration of an `mvhd` or `mdhd` payload, which begin alike. One
/// that says it is unknown (all ones) has none.
fn movie_duration(payload: &[u8]) -> Option<Duration> {
    let mut fields = Fields::new(payload);
    let (timescale, ticks) = match fields.version_and_flags()?.0 {
        0 => {
            fields.skip(8)?;
            let timescale = fields.u32()?;
            let ticks = fields.u32().filter(|&ticks| ticks != u32::MAX)?;
            (timescale, u64::from(ticks))
        }
        1 => {
            fields.skip(16)?;
            let timescale = fields.u32()?;
            (timescale, fields.u64().filter(|&ticks| ticks != u64::MAX)?)
        }
        _ => return None,
    };
    let scale = u64::from(timescale);
    let seconds = ticks.checked_div(scale)?;
    let nanos = (ticks % scale) * 1_000_000_000 / scale;
    Some(Duration::new(seconds, u32::try_from(nanos).ok()?))
}

fn track_id(tkhd: &[u8]) -> Option<u32> {
    let mut fields = Fields::new(tkhd);
    match fields.version_and_flags()?.0 {
        0 => fields.skip(8)?,
        1 => fields.skip(16)?,
        _ => return None,
    }
    fields.u32()
}

/// Where the children of `parent` lie.
fn range(parent: BoxHeader) -> (u64, u64) {
    (parent.body_start(), parent.end)
}

/// The box at `at`, whole before `end`; `None` at the end or where no
/// whole box starts.
fn next<R: Read + Seek>(source: &mut R, at: u64, end: u64) -> io::Result<Option<BoxHeader>> {
    Ok(match read_header(source, at, end)? {
        HeaderRead::Box(header) if header.end <= end => Some(header),
        _ => None,
    })
}

/// The first box of type `kind` between the offsets `within`.
fn child<R: Read + Seek>(
    source: &mut R,
    within: (u64, u64),
    kind: [u8; 4],
) -> io::Result<Option<BoxHeader>> {
    let (mut at, end) = within;
    for _ in 0..MAX_BOXES {
        match next(source, at, end)? {
            Some(header) if header.kind == kind => return Ok(Some(header)),
            Some(header) => at = header.end,
            None => break,
        }
    }
    Ok(None)
}

/// The payload of the first box of type `kind` in `parent`, unless it is
/// larger than a header is.
fn body<R: Read + Seek>(
    source: &mut R,
    parent: BoxHeader,
    kind: [u8; 4],
) -> io::Result<Option<Vec<u8>>> {
    match child(source, range(parent), kind)? {
        Some(header) if header.body_len() <= MAX_BODY => read_body(source, &header).map(Some),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    //! Files the app's own writers make are read in
    //! `tests/library_classic.rs`.

    use std::io::Cursor;

    use super::*;
    use crate::bmff::tests::{bx, full};

    fn movie(handler: &[u8]) -> Vec<u8> {
        let times = |timescale: u32, ticks: u32| {
            let mut body = vec![0; 8];
            body.extend_from_slice(&timescale.to_be_bytes());
            body.extend_from_slice(&ticks.to_be_bytes());
            body
        };
        let mut tkhd = vec![0; 8];
        tkhd.extend_from_slice(&1_u32.to_be_bytes());
        let mut hdlr = vec![0; 4];
        hdlr.extend_from_slice(b"vide");
        hdlr.extend_from_slice(&[0; 12]);
        hdlr.extend_from_slice(handler);
        let mut stsd = 1_u32.to_be_bytes().to_vec();
        stsd.extend(bx(*b"avc1", &[0; 4]));
        let stbl = bx(*b"stbl", &full(*b"stsd", 0, 0, &stsd));
        let mdia = [
            full(*b"mdhd", 0, 0, &times(30, 75)),
            full(*b"hdlr", 0, 0, &hdlr),
            bx(*b"minf", &stbl),
        ]
        .concat();
        let trak = [full(*b"tkhd", 0, 3, &tkhd), bx(*b"mdia", &mdia)].concat();
        let moov = [
            full(*b"mvhd", 0, 0, &times(1_000, 2_500)),
            bx(*b"trak", &trak),
        ]
        .concat();
        [
            bx(*b"ftyp", b"isom"),
            bx(*b"mdat", &[7; 9]),
            bx(*b"moov", &moov),
        ]
        .concat()
    }

    fn read(file: &[u8]) -> Option<ClassicMovie> {
        read_movie(&mut Cursor::new(file), file.len() as u64).unwrap()
    }

    #[test]
    fn only_a_video_open_record_wrote_is_its_own() {
        let ours = read(&movie(b"Open Record video\0")).unwrap();
        assert!(ours.ours);
        assert_eq!(ours.content.duration, Duration::from_millis(2_500));
        assert_eq!(ours.content.tracks.len(), 1);
        assert_eq!(ours.content.tracks[0].codec, "avc1");
        assert_eq!(ours.content.tracks[0].kind, TrackKind::Video);
        assert!(read(&movie(b"\x11Open Record video")).unwrap().ours);
        assert!(!read(&movie(b"VideoHandler\0")).unwrap().ours);
    }

    #[test]
    fn a_file_cut_anywhere_gives_nothing_and_never_panics() {
        let file = movie(b"Open Record video\0");
        for len in 0..file.len() {
            assert_eq!(read(&file[..len]), None, "cut at {len}");
        }
        // Any one byte changed is read or refused, never a panic.
        for at in 0..file.len() {
            let mut damaged = file.clone();
            damaged[at] ^= 0xFF;
            let _ = read(&damaged);
        }
    }
}
