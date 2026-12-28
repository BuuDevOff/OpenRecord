//! The elements of a Matroska or WebM file (RFC 8794, RFC 9559).

use std::io;

use super::super::super::media::Trouble;
use super::super::super::source::{fill, peek, Source};

/// The names of the elements read here.
pub(super) mod id {
    pub(crate) const EBML: u32 = 0x1A45_DFA3;
    pub(crate) const SEGMENT: u32 = 0x1853_8067;
    pub(crate) const SEEK_HEAD: u32 = 0x114D_9B74;
    pub(crate) const SEEK: u32 = 0x4DBB;
    pub(crate) const SEEK_ID: u32 = 0x53AB;
    pub(crate) const SEEK_POSITION: u32 = 0x53AC;
    pub(crate) const INFO: u32 = 0x1549_A966;
    pub(crate) const TIMESTAMP_SCALE: u32 = 0x002A_D7B1;
    pub(crate) const DURATION: u32 = 0x4489;
    pub(crate) const TRACKS: u32 = 0x1654_AE6B;
    pub(crate) const TRACK: u32 = 0xAE;
    pub(crate) const NUMBER: u32 = 0xD7;
    pub(crate) const TYPE: u32 = 0x83;
    pub(crate) const CODEC: u32 = 0x86;
    pub(crate) const PRIVATE: u32 = 0x63A2;
    pub(crate) const CODEC_DELAY: u32 = 0x56AA;
    pub(crate) const DEFAULT_DURATION: u32 = 0x0023_E383;
    pub(crate) const VIDEO: u32 = 0xE0;
    pub(crate) const WIDTH: u32 = 0xB0;
    pub(crate) const HEIGHT: u32 = 0xBA;
    pub(crate) const COLOUR: u32 = 0x55B0;
    pub(crate) const MATRIX: u32 = 0x55B1;
    pub(crate) const RANGE: u32 = 0x55B9;
    pub(crate) const TRANSFER: u32 = 0x55BA;
    pub(crate) const PRIMARIES: u32 = 0x55BB;
    pub(crate) const MAX_CLL: u32 = 0x55BC;
    pub(crate) const MAX_FALL: u32 = 0x55BD;
    pub(crate) const MASTERING: u32 = 0x55D0;
    /// The first of eight chromaticities, red to white, then the most and
    /// the least light.
    pub(crate) const RED_X: u32 = 0x55D1;
    pub(crate) const AUDIO: u32 = 0xE1;
    pub(crate) const RATE: u32 = 0xB5;
    pub(crate) const CHANNELS: u32 = 0x9F;
    pub(crate) const BITS: u32 = 0x6264;
    pub(crate) const ENCODINGS: u32 = 0x6D80;
    pub(crate) const ENCODING: u32 = 0x6240;
    pub(crate) const COMPRESSION: u32 = 0x5034;
    pub(crate) const COMPRESSION_KIND: u32 = 0x4254;
    pub(crate) const COMPRESSION_SETTINGS: u32 = 0x4255;
    pub(crate) const CUES: u32 = 0x1C53_BB6B;
    pub(crate) const CUE: u32 = 0xBB;
    pub(crate) const CUE_TIME: u32 = 0xB3;
    pub(crate) const CUE_PLACES: u32 = 0xB7;
    pub(crate) const CUE_CLUSTER: u32 = 0xF1;
    pub(crate) const CLUSTER: u32 = 0x1F43_B675;
    pub(crate) const TIMESTAMP: u32 = 0xE7;
    pub(crate) const SIMPLE_BLOCK: u32 = 0xA3;
    pub(crate) const GROUP: u32 = 0xA0;
    pub(crate) const BLOCK: u32 = 0xA1;
    pub(crate) const BLOCK_DURATION: u32 = 0x9B;
    pub(crate) const REFERENCE: u32 = 0xFB;
    pub(crate) const DISCARD: u32 = 0x75A2;
}

/// A number of variable length at the start of `bytes`, and the bytes it
/// takes. With its marker for an identifier, without for a size, whose
/// `u64::MAX` is "not known".
fn number(bytes: &[u8], longest: u32, size: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let more = first.leading_zeros();
    if more >= longest {
        return None;
    }
    let mask = if size { (0x80_u8 >> more) - 1 } else { 0xFF };
    let mut unknown = first & mask == mask;
    let mut value = u64::from(first & mask);
    for &byte in bytes.get(1..=more as usize)? {
        unknown &= byte == 0xFF;
        value = value << 8 | u64::from(byte);
    }
    let value = if size && unknown { u64::MAX } else { value };
    Some((value, more as usize + 1))
}

/// A size at the start of `bytes`, and the bytes it takes.
pub(super) fn size(bytes: &[u8]) -> Option<(u64, usize)> {
    number(bytes, 8, true)
}

fn name(bytes: &[u8]) -> Option<(u32, usize)> {
    let (value, length) = number(bytes, 4, false)?;
    Some((u32::try_from(value).ok()?, length))
}

/// An element of the file: its name, where what it holds starts, and how
/// long that is when it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Element {
    pub(super) id: u32,
    pub(super) from: u64,
    pub(super) size: Option<u64>,
}

impl Element {
    /// Where the element after this one starts.
    pub(super) fn end(&self) -> Option<u64> {
        self.from.checked_add(self.size?)
    }
}

/// The element at `at`; `None` at the end of the file, or where a cut
/// short one ends it.
pub(super) fn element(source: &mut dyn Source, at: u64) -> Result<Option<Element>, Trouble> {
    let header = match peek(source, at, 12) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    };
    if header.len() < 2 {
        return Ok(None);
    }
    let damaged = || Trouble::Damaged("has a damaged element");
    let (id, named) = name(&header).ok_or_else(damaged)?;
    let Some((size, sized)) = size(&header[named..]) else {
        return if header.len() < 12 {
            Ok(None)
        } else {
            Err(damaged())
        };
    };
    Ok(Some(Element {
        id,
        from: at + (named + sized) as u64,
        size: (size != u64::MAX).then_some(size),
    }))
}

/// What a small element holds: at most `most` bytes.
pub(super) fn held(
    source: &mut dyn Source,
    element: &Element,
    most: u64,
) -> Result<Vec<u8>, Trouble> {
    let size = element.size.filter(|size| *size <= most);
    let size = size.ok_or(Trouble::Damaged("has too large an element"))?;
    let mut bytes = vec![0; usize::try_from(size).unwrap_or(0)];
    fill(source, element.from, &mut bytes)?;
    Ok(bytes)
}

/// The elements one after another in `bytes`.
pub(super) fn inside(bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let (id, named) = name(rest)?;
        let (size, sized) = size(&rest[named..])?;
        let held = &rest[named + sized..];
        let size = usize::try_from(size).unwrap_or(usize::MAX).min(held.len());
        let (held, after) = held.split_at(size);
        rest = after;
        Some((id, held))
    })
}

/// The first element named `wanted` in `bytes`.
pub(super) fn find(bytes: &[u8], wanted: u32) -> Option<&[u8]> {
    inside(bytes)
        .find(|(id, _)| *id == wanted)
        .map(|(_, held)| held)
}

/// A whole number.
pub(super) fn whole(held: &[u8]) -> u64 {
    held.iter()
        .take(8)
        .fold(0, |value, &byte| value << 8 | u64::from(byte))
}

/// A whole number with a sign.
pub(super) fn signed(held: &[u8]) -> i64 {
    let bits = 8 * u32::try_from(held.len().clamp(1, 8)).unwrap_or(8);
    (whole(held) << (64 - bits)).cast_signed() >> (64 - bits)
}

/// A number with a fraction.
pub(super) fn real(held: &[u8]) -> f64 {
    match *held {
        [a, b, c, d] => f64::from(f32::from_be_bytes([a, b, c, d])),
        [a, b, c, d, e, f, g, h] => f64::from_be_bytes([a, b, c, d, e, f, g, h]),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_every_length() {
        assert_eq!(size(&[0x81]), Some((1, 1)));
        assert_eq!(size(&[0x40, 0x02]), Some((2, 2)));
        assert_eq!(size(&[0xFF]), Some((u64::MAX, 1)));
        assert_eq!(size(&[0x01, 0, 0, 0, 0, 0, 0, 9]), Some((9, 8)));
        assert_eq!(size(&[0x40]), None);
        assert_eq!(size(&[0]), None);
        assert_eq!(name(&[0x1A, 0x45, 0xDF, 0xA3]), Some((id::EBML, 4)));
        assert_eq!(signed(&[0xFF]), -1);
        assert_eq!(signed(&[0x01, 0x00]), 256);
    }

    #[test]
    fn elements_are_read_one_after_another() {
        let bytes = [0xD7, 0x81, 5, 0x83, 0x82, 1, 2, 0x86, 0x85, b'x'];
        let read: Vec<_> = inside(&bytes).collect();
        assert_eq!(read[0], (id::NUMBER, &[5][..]));
        assert_eq!(read[1], (id::TYPE, &[1, 2][..]));
        assert_eq!(read[2], (id::CODEC, &b"x"[..]), "cut short");
    }
}
