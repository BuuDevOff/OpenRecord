//! How late Media Foundation plays the sound of a Matroska file (ADR-0350).
//!
//! An AAC encoder puts samples before the first one it was given. A
//! Matroska track says how long they last in its `CodecDelay`, to be taken
//! off the time of every one of its blocks. Media Foundation does not: the
//! sound comes as much later than the pictures, 21 ms for the 1024 samples
//! most encoders add at 48 kHz.
//!
//! [`shifts`] reads that delay from the header of the file. A track that
//! does not say it, or a file that is damaged, is left as Media Foundation
//! reads it. So is any codec but AAC: the others were not measured, and a
//! decoder may take the delay off itself, as Opus's own header asks.

use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

use super::edits::{bytes, Shifts};

/// The first bytes of every Matroska or WebM file.
pub(super) const MAGIC: [u8; 4] = [0x1a, 0x45, 0xdf, 0xa3];

const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
const TRACK: u32 = 0xae;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const CODEC_DELAY: u32 = 0x56aa;

/// `TrackType` of an audio track.
const AUDIO: u64 = 2;

/// Elements looked at in one place of the file.
const MOST: usize = 1_024;

/// Longest delay believed, in nanoseconds: a second.
const LONGEST_NS: u64 = 1_000_000_000;

/// An element: its identifier and where what it holds is.
type Element = (u32, Range<u64>);

/// A number of variable length and how many bytes it took, at most
/// `longest`: an identifier as it is written, or a size without its length
/// marker, `u64::MAX` when the file does not know it.
fn variable(file: &mut impl Read, longest: u32, size: bool) -> Option<(u64, u64)> {
    let [first] = bytes::<1>(file)?;
    let more = first.leading_zeros();
    if more >= longest {
        return None;
    }
    let below_marker = (0x80_u8 >> more) - 1;
    let mut unknown = first & below_marker == below_marker;
    let mut value = u64::from(if size { first & below_marker } else { first });
    for _ in 0..more {
        let [next] = bytes::<1>(file)?;
        unknown &= next == 0xff;
        value = value << 8 | u64::from(next);
    }
    let value = if size && unknown { u64::MAX } else { value };
    Some((value, u64::from(more) + 1))
}

/// The elements in `within`, up to the first one of kind `last` or the
/// first pictures.
fn elements(
    file: &mut (impl Read + Seek),
    within: &Range<u64>,
    last: Option<u32>,
) -> Option<Vec<Element>> {
    let mut found = Vec::new();
    let mut at = within.start;
    while at < within.end && found.len() < MOST {
        file.seek(SeekFrom::Start(at)).ok()?;
        let (id, id_length) = variable(file, 4, false)?;
        let (size, size_length) = variable(file, 8, true)?;
        let held = at + id_length + size_length;
        let end = held.saturating_add(size).min(within.end);
        let id = u32::try_from(id).ok()?;
        if id == CLUSTER {
            break;
        }
        found.push((id, held..end));
        if last == Some(id) {
            break;
        }
        at = end;
    }
    Some(found)
}

fn find(elements: &[Element], id: u32) -> Option<Range<u64>> {
    let (_, held) = elements.iter().find(|(found, _)| *found == id)?;
    Some(held.clone())
}

/// The unsigned number of the element of kind `id`.
fn number(file: &mut (impl Read + Seek), elements: &[Element], id: u32) -> Option<u64> {
    let held = find(elements, id)?;
    let length = held.end - held.start;
    if length > 8 {
        return None;
    }
    file.seek(SeekFrom::Start(held.start)).ok()?;
    (0..length).try_fold(0_u64, |value, _| {
        let [next] = bytes::<1>(file)?;
        Some(value << 8 | u64::from(next))
    })
}

/// Whether the codec of a track is AAC, whatever its profile.
fn is_aac(file: &mut (impl Read + Seek), track: &[Element]) -> Option<bool> {
    let held = find(track, CODEC_ID)?;
    file.seek(SeekFrom::Start(held.start)).ok()?;
    let name = bytes::<5>(file)?;
    Some(held.end - held.start >= 5 && &name == b"A_AAC")
}

/// What to add to the times of the tracks of the Matroska file `file`.
pub(super) fn shifts(file: &mut (impl Read + Seek)) -> Option<Shifts> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let top = elements(file, &(0..end), Some(SEGMENT))?;
    let parts = elements(file, &find(&top, SEGMENT)?, Some(TRACKS))?;
    for (id, within) in elements(file, &find(&parts, TRACKS)?, None)? {
        if id != TRACK {
            continue;
        }
        let track = elements(file, &within, None)?;
        if number(file, &track, TRACK_TYPE) != Some(AUDIO) {
            continue;
        }
        // Only the first audio track is heard.
        let aac = is_aac(file, &track)?;
        let delay = number(file, &track, CODEC_DELAY).filter(|_| aac)?;
        let units = i64::try_from(delay.checked_div(100)?).ok()?;
        return (delay <= LONGEST_NS).then_some(Shifts {
            video: 0,
            audio: -units,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// An element of kind `id` holding `parts`, its size on `long` bytes.
    fn element(id: u32, long: usize, parts: &[Vec<u8>]) -> Vec<u8> {
        let held = parts.concat();
        let size = held.len() as u64 | 1 << (7 * long);
        let mut made: Vec<u8> = id
            .to_be_bytes()
            .into_iter()
            .skip_while(|b| *b == 0)
            .collect();
        made.extend(&size.to_be_bytes()[8 - long..]);
        made.extend(held);
        made
    }

    /// A track of `kind` and `codec`, its delay written before its type as
    /// ffmpeg does.
    fn track(kind: u8, codec: &str, delay_ns: Option<u32>) -> Vec<u8> {
        let mut parts = vec![element(CODEC_ID, 1, &[codec.as_bytes().to_vec()])];
        if let Some(delay) = delay_ns {
            parts.push(element(CODEC_DELAY, 1, &[delay.to_be_bytes().to_vec()]));
        }
        parts.push(element(TRACK_TYPE, 1, &[vec![kind]]));
        element(TRACK, 8, &parts)
    }

    fn file(tracks: &[Vec<u8>]) -> Vec<u8> {
        let magic = u32::from_be_bytes(MAGIC);
        let mut file = element(magic, 1, &[vec![0; 9]]);
        // An unknown element, then the tracks, in a segment of a length
        // that is not known, as a live recording has.
        file.extend(SEGMENT.to_be_bytes());
        file.extend([0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
        file.extend(element(0xec, 2, &[vec![7; 300]]));
        file.extend(element(TRACKS, 4, tracks));
        file.extend(CLUSTER.to_be_bytes());
        file
    }

    fn read(file: &[u8]) -> Option<Shifts> {
        shifts(&mut Cursor::new(file))
    }

    const NONE: Option<u32> = None;

    #[test]
    fn the_delay_of_the_first_aac_track_is_taken_off() {
        let made = file(&[
            track(1, "V_MPEG4/ISO/AVC", NONE),
            track(2, "A_AAC", Some(21_333_333)),
            track(2, "A_AAC", Some(5)),
        ]);
        let expected = Shifts {
            video: 0,
            audio: -213_333,
        };
        assert_eq!(read(&made), Some(expected));
        // Cut anywhere, it is read as before or not at all.
        for end in 0..made.len() {
            assert!(read(&made[..end]).is_none_or(|read| read == expected));
        }
    }

    #[test]
    fn what_is_not_said_or_not_measured_is_left_alone() {
        let video = || track(1, "V_VP9", NONE);
        assert_eq!(read(&file(&[video(), track(2, "A_AAC", NONE)])), None);
        let opus = track(2, "A_OPUS", Some(6_500_000));
        assert_eq!(read(&file(&[video(), opus])), None);
        let absurd = track(2, "A_AAC", Some(u32::MAX));
        assert_eq!(read(&file(&[video(), absurd])), None);
        assert_eq!(read(&file(&[video()])), None, "no sound");
        assert_eq!(read(&[]), None);
    }
}
