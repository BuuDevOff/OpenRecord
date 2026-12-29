//! Finish a fragmented MP4 recording in place as a classic MP4 or MOV
//! (ADR-0264).
//!
//! A recording chosen as classic MP4 or MOV is written as fragmented MP4,
//! so that a crash keeps every fragment written before it (ADR-0013). At
//! its clean stop, [`finish_in_place`] turns that file into a classic one
//! without moving a sample:
//!
//! 1. The classic `moov` is built from the recording's `moov` and its
//!    fragments, as [`plan_defragment`](super::plan_defragment) plans it,
//!    but with each chunk where the recording already holds it. It is
//!    appended after the last fragment, and the file is synced.
//! 2. One 16-byte write puts a 64-bit `mdat` header where the recording's
//!    `moov` starts: that `mdat` holds the old `moov` and every fragment,
//!    `moof` and `mdat` headers included, as bytes nobody reads. The file
//!    is now `ftyp`, `mdat`, `moov`.
//! 3. The `ftyp` brands are written again in place, for MP4 (`isom`) or
//!    QuickTime (`qt  `), and the file is synced.
//!
//! Up to step 2 the file is the fragmented recording it was, with a
//! `moov` after its fragments that players skip; from step 2 on it is a
//! classic file. A finish cut short is finished again by a later call:
//! a `moov` found after the fragments, whole or cut, is written again,
//! and a file already classic only gets its `ftyp` written again.
//!
//! QuickTime gets what the classic writer gives a MOV (ADR-0070): `mhlr`
//! and `dhlr` handlers with Pascal-string names, `nclc` colour and the
//! QuickTime sound description, holding the `esds` the fragmented writer
//! made.
//!
//! A recording that stays fragmented gets only its length, which its
//! writer could not know: [`write_length_in_place`] (ADR-0433).

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::{
    check_in_mdats, children, find, longest, movie_box, read_fragment, read_movie, read_payload,
    read_top, track_durations, u32_at, Chunks, DefragmentError, Movie, Result, Run, Track,
    FRAGMENT_BRANDS, MAX_FRAGMENT_BOX, MAX_MOVIE_BOX,
};
use crate::audio_entry::write_quicktime_sound;
use crate::boxes::{write_box, write_full_box, Put};
use crate::classic::{write_handler, ClassicFlavor};

/// AAC samples per frame when a track does not say otherwise.
const AAC_FRAME: u32 = 1024;

/// A file a recording is finished in: read, written in place, synced to
/// stable storage and cut.
pub trait FinishFile: Read + Write + Seek {
    /// Make what was written durable.
    ///
    /// # Errors
    ///
    /// The system's.
    fn sync(&mut self) -> io::Result<()>;

    /// Cut the file at `len` bytes.
    ///
    /// # Errors
    ///
    /// The system's.
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

impl FinishFile for File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.set_len(len)
    }
}

/// A finished file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finished {
    /// Its length now, in bytes.
    pub len: u64,
    /// Where its `moov` starts.
    pub movie_at: u64,
    /// Whether it was classic already: only its `ftyp` was written again.
    pub already: bool,
}

/// Finish the fragmented MP4 recording at `path` in place as `flavor`.
///
/// # Errors
///
/// As [`finish_file`]; the file is left as it was unless the error comes
/// from a write, after which a later call finishes it.
pub fn finish_in_place(path: &Path, flavor: ClassicFlavor) -> Result<Finished> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    finish_file(&mut file, flavor)
}

/// Finish the fragmented MP4 recording `file` in place as `flavor`; see
/// the module documentation.
///
/// # Errors
///
/// What [`plan_defragment`](super::plan_defragment) refuses, before
/// anything is written: a file without fragments, a structure the
/// remuxer does not handle, a gap between fragments, a box cut short
/// other than a `moov` after the fragments; or a write that failed.
pub fn finish_file<F: FinishFile>(file: &mut F, flavor: ClassicFlavor) -> Result<Finished> {
    let len = file.seek(SeekFrom::End(0))?;
    let ftyp = read_top(file, 0, len)?;
    if &ftyp.kind != b"ftyp" {
        return Err(DefragmentError::Unsupported("a file without ftyp"));
    }
    let brands = read_payload(file, &ftyp, 4_096)?;
    if brands.len() < 8 {
        return Err(DefragmentError::Malformed("ftyp"));
    }
    let head = read_top(file, ftyp.size, len)?;
    if &head.kind != b"moov" {
        // Classic already, its moov at the end: a finish cut short after
        // its head was written, or a file the classic writer wrote.
        let movie_at = classic_movie(file, head.at, len)?;
        write_brands(file, ftyp.at + ftyp.header_len, &brands, flavor)?;
        file.sync()?;
        return Ok(Finished {
            len,
            movie_at,
            already: true,
        });
    }
    let movie = read_movie(read_payload(file, &head, MAX_MOVIE_BOX)?)?;
    let Fragments { end, runs, tracks } = fragments(file, head.at + head.size, len, movie.tracks)?;
    let movie = Movie { tracks, ..movie };
    let moov = movie_box(
        &movie,
        &runs,
        Chunks::InPlace,
        flavor == ClassicFlavor::QuickTime,
    )?;
    if len - end < 8 && !begins(file, end, len, &moov)? {
        // Too short to say what it is, and not the start of this moov: a
        // fragment cut in its header.
        return Err(DefragmentError::Truncated);
    }
    let new_len = end + moov.len() as u64;
    let appended = append(file, end, &moov, new_len < len);
    if let Err(error) = appended {
        // A moov cut short (a full disk) would read as a fragment cut
        // short: the file goes back to its fragments.
        let _ = file.truncate(end).and_then(|()| file.sync());
        return Err(error);
    }
    // The commit: one mdat from the old moov to the new one.
    let mut header = [0_u8; 16];
    header[..4].copy_from_slice(&1_u32.to_be_bytes());
    header[4..8].copy_from_slice(b"mdat");
    header[8..].copy_from_slice(&(end - head.at).to_be_bytes());
    file.seek(SeekFrom::Start(head.at))?;
    file.write_all(&header)?;
    write_brands(file, ftyp.at + ftyp.header_len, &brands, flavor)?;
    file.sync()?;
    Ok(Finished {
        len: new_len,
        movie_at: end,
        already: false,
    })
}

/// Write how long the fragmented MP4 recording at `path` plays in its
/// header, in place.
///
/// # Errors
///
/// As [`write_length`].
pub fn write_length_in_place(path: &Path) -> Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    write_length(&mut file)
}

/// Write how long the fragmented MP4 recording `file` plays in its `mvhd`,
/// in place (ADR-0433): the fragmented writer leaves 0 there, which Windows'
/// player shows as a live video. The file keeps its length and stays
/// fragmented, and every other byte is left as it was.
///
/// # Errors
///
/// What [`finish_file`] refuses, before anything is written; or a write
/// that failed.
pub fn write_length<F: FinishFile>(file: &mut F) -> Result<()> {
    let len = file.seek(SeekFrom::End(0))?;
    let ftyp = read_top(file, 0, len)?;
    if &ftyp.kind != b"ftyp" {
        return Err(DefragmentError::Unsupported("a file without ftyp"));
    }
    let head = read_top(file, ftyp.size, len)?;
    if &head.kind != b"moov" {
        return Err(DefragmentError::Unsupported("a file without fragments"));
    }
    let movie = read_movie(read_payload(file, &head, MAX_MOVIE_BOX)?)?;
    let Fragments { end, tracks, .. } = fragments(file, head.at + head.size, len, movie.tracks)?;
    if end != len {
        return Err(DefragmentError::Truncated);
    }
    let movie = Movie { tracks, ..movie };
    let duration = longest(&track_durations(&movie));
    let (at, bytes) = duration_field(&movie.payload, duration)?;
    file.seek(SeekFrom::Start(head.at + head.header_len + at))?;
    file.write_all(&bytes)?;
    file.sync()?;
    Ok(())
}

/// Where the duration of the `mvhd` in the `moov` payload `movie` is, and
/// `duration` in the bytes it has there: 32 bits, or 64 in version 1.
fn duration_field(movie: &[u8], duration: u64) -> Result<(u64, Vec<u8>)> {
    let mut at = 0;
    for child in children(movie)? {
        if &child.kind == b"mvhd" {
            let (field, bytes) = if child.payload.first() == Some(&1) {
                (24, duration.to_be_bytes().to_vec())
            } else {
                let short = u32::try_from(duration)
                    .map_err(|_| DefragmentError::Unsupported("a length past 32 bits"))?;
                (16, short.to_be_bytes().to_vec())
            };
            if child.payload.len() < field + bytes.len() {
                return Err(DefragmentError::Malformed("mvhd"));
            }
            let header = child.whole.len() - child.payload.len();
            return Ok(((at + header + field) as u64, bytes));
        }
        at += child.whole.len();
    }
    Err(DefragmentError::Malformed("no mvhd"))
}

/// Write `moov` at `end`, cut what follows it when `cut`, and sync.
fn append<F: FinishFile>(file: &mut F, end: u64, moov: &[u8], cut: bool) -> Result<()> {
    file.seek(SeekFrom::Start(end))?;
    file.write_all(moov)?;
    if cut {
        file.truncate(end + moov.len() as u64)?;
    }
    file.sync()?;
    Ok(())
}

/// What the fragments of a recording hold.
struct Fragments {
    /// Where they end: at the end of the file, or at a `moov` that
    /// follows them, whole or cut (a finish cut short), which is written
    /// again.
    end: u64,
    runs: Vec<Run>,
    /// The recording's tracks, with their samples.
    tracks: Vec<Track>,
}

/// Read the fragments from `at` into `tracks`.
fn fragments<F: Read + Seek>(
    file: &mut F,
    mut at: u64,
    len: u64,
    mut tracks: Vec<Track>,
) -> Result<Fragments> {
    let mut runs = Vec::new();
    let mut mdats: Vec<(u64, u64)> = Vec::new();
    let mut fragments = 0_u64;
    let mut samples_left = len;
    let mut end = len;
    while at < len {
        // A moov here is a finish cut short; fewer bytes than a box
        // header may be one too, which the caller checks.
        if len - at < 8 || kind_at(file, at, len)? == Some(*b"moov") {
            end = at;
            break;
        }
        let top = read_top(file, at, len)?;
        match &top.kind {
            b"moof" => {
                let payload = read_payload(file, &top, MAX_FRAGMENT_BOX)?;
                read_fragment(&payload, top.at, &mut tracks, &mut runs, &mut samples_left)?;
                fragments += 1;
            }
            b"mdat" => mdats.push((top.at + top.header_len, top.at + top.size)),
            _ => {}
        }
        at = top.at + top.size;
    }
    if fragments == 0 {
        return Err(DefragmentError::Unsupported("a file without fragments"));
    }
    check_in_mdats(&runs, &mdats)?;
    Ok(Fragments { end, runs, tracks })
}

/// Whether the bytes of `file` from `at` to its end, `len`, are the start
/// of `movie`.
fn begins<F: Read + Seek>(file: &mut F, at: u64, len: u64, movie: &[u8]) -> Result<bool> {
    let mut tail = vec![0; usize::try_from(len - at).unwrap_or(usize::MAX)];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut tail)?;
    Ok(movie.starts_with(&tail))
}

/// The type of the box at `at`, when its header's first 8 bytes are in
/// the file.
fn kind_at<F: Read + Seek>(file: &mut F, at: u64, len: u64) -> Result<Option<[u8; 4]>> {
    if len - at < 8 {
        return Ok(None);
    }
    let mut header = [0_u8; 8];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut header)?;
    Ok(Some([header[4], header[5], header[6], header[7]]))
}

/// Where the `moov` of a classic file is: the last of its top-level
/// boxes from `at`, without `mvex`, after an `mdat`.
fn classic_movie<F: Read + Seek>(file: &mut F, mut at: u64, len: u64) -> Result<u64> {
    let mut last = None;
    let mut samples = false;
    while at < len {
        let top = read_top(file, at, len)?;
        at = top.at + top.size;
        samples |= &top.kind == b"mdat";
        last = Some(top);
    }
    let movie =
        last.filter(|top| samples && &top.kind == b"moov")
            .ok_or(DefragmentError::Unsupported(
                "a classic file without moov at its end",
            ))?;
    let payload = read_payload(file, &movie, MAX_MOVIE_BOX)?;
    if find(&children(&payload)?, *b"mvex").is_some() {
        return Err(DefragmentError::Unsupported(
            "a moov with fragments after the samples",
        ));
    }
    Ok(movie.at)
}

/// Write `brands`, the `ftyp` payload at `at`, again for `flavor`, in its
/// own length: the major brand and its version, then each compatible
/// brand of a fragmented file replaced (MP4), or every compatible brand
/// made QuickTime's (MOV).
fn write_brands<F: Write + Seek>(
    file: &mut F,
    at: u64,
    brands: &[u8],
    flavor: ClassicFlavor,
) -> Result<()> {
    let mut out = Vec::with_capacity(brands.len());
    let (major, compatible) = match flavor {
        ClassicFlavor::Mp4 => (*b"isom", None),
        ClassicFlavor::QuickTime => (*b"qt  ", Some(*b"qt  ")),
    };
    out.extend_from_slice(&major);
    out.put_u32(0x200);
    for brand in brands[8..].chunks(4) {
        match (compatible, <[u8; 4]>::try_from(brand)) {
            (Some(compatible), Ok(_)) => out.extend_from_slice(&compatible),
            (None, Ok(brand)) if FRAGMENT_BRANDS.contains(&&brand) => {
                out.extend_from_slice(b"isom");
            }
            _ => out.extend_from_slice(brand),
        }
    }
    file.seek(SeekFrom::Start(at))?;
    file.write_all(&out)?;
    Ok(())
}

/// A QuickTime media handler (`mhlr`) for the ISO `hdlr` payload `hdlr`,
/// with its handler type and name.
pub(super) fn quicktime_handler(out: &mut Vec<u8>, hdlr: &[u8]) -> Result<()> {
    let kind: [u8; 4] = hdlr
        .get(8..12)
        .and_then(|kind| kind.try_into().ok())
        .ok_or(DefragmentError::Malformed("hdlr"))?;
    let name = hdlr
        .get(24..)
        .unwrap_or_default()
        .split(|byte| *byte == 0)
        .next()
        .unwrap_or_default();
    write_handler(out, true, *b"mhlr", kind, &String::from_utf8_lossy(name));
    Ok(())
}

/// The QuickTime data handler a MOV's `minf` holds before its `dinf`.
pub(super) fn data_handler(out: &mut Vec<u8>) {
    write_handler(out, true, *b"dhlr", *b"url ", "DataHandler");
}

/// The `stsd` of `track` as QuickTime describes it, from the ISO `stsd`
/// payload `stsd` (one entry, as `read_track` checked).
pub(super) fn quicktime_stsd(out: &mut Vec<u8>, stsd: &[u8], track: &Track) -> Result<()> {
    let entries = children(stsd.get(8..).ok_or(DefragmentError::Malformed("stsd"))?)?;
    let entry = entries
        .first()
        .ok_or(DefragmentError::Malformed("stsd without an entry"))?;
    let mut described = Vec::with_capacity(entry.whole.len() + 64);
    if &entry.kind == b"mp4a" {
        quicktime_sound(&mut described, entry.payload, track)?;
    } else if &entry.kind == b"Opus" {
        // A recording in MOV refuses Opus before it starts (ADR-0310).
        return Err(DefragmentError::Unsupported("Opus sound in QuickTime"));
    } else {
        quicktime_picture(&mut described, entry.kind, entry.payload)?;
    }
    write_full_box(out, *b"stsd", 0, 0, |out| {
        out.put_u32(1);
        out.extend_from_slice(&described);
    });
    Ok(())
}

/// The QuickTime sound description of an ISO `mp4a` entry: its channels
/// and rate, the samples per packet from the track's first sample, and
/// its `esds`.
fn quicktime_sound(out: &mut Vec<u8>, entry: &[u8], track: &Track) -> Result<()> {
    let malformed = DefragmentError::Malformed("mp4a");
    let channels = entry
        .get(16..18)
        .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
        .and_then(|channels| u8::try_from(channels).ok())
        .ok_or(malformed.clone())?;
    let rate = u32_at(entry, 24)? >> 16;
    let boxes = children(entry.get(28..).ok_or(malformed)?)?;
    let esds = find(&boxes, *b"esds").ok_or(DefragmentError::Malformed("mp4a without esds"))?;
    let frame = match track.samples.first() {
        Some(sample) if track.timescale == rate && sample.duration > 0 => sample.duration,
        _ => AAC_FRAME,
    };
    write_quicktime_sound(out, (channels, rate, frame), |out| {
        out.extend_from_slice(esds.whole);
    });
    Ok(())
}

/// A visual sample entry of `kind` whose ISO `colr nclx` is written in
/// QuickTime's `nclc` form, without the range flag; its other boxes are
/// kept.
fn quicktime_picture(out: &mut Vec<u8>, kind: [u8; 4], entry: &[u8]) -> Result<()> {
    /// Bytes of a visual sample entry before its boxes.
    const FIXED: usize = 78;
    let fixed = entry
        .get(..FIXED)
        .ok_or(DefragmentError::Malformed("visual sample entry"))?;
    let boxes = children(&entry[FIXED..])?;
    write_box(out, kind, |out| {
        out.extend_from_slice(fixed);
        for child in &boxes {
            match child.payload.get(..10) {
                Some(colour) if &child.kind == b"colr" && colour.starts_with(b"nclx") => {
                    write_box(out, *b"colr", |out| {
                        out.extend_from_slice(b"nclc");
                        out.extend_from_slice(&colour[4..10]);
                    });
                }
                _ => out.extend_from_slice(child.whole),
            }
        }
    });
    Ok(())
}

#[cfg(test)]
#[path = "finish_tests.rs"]
mod tests;
