//! What a sequence says of its colour and of the order of its pictures
//! (video usability information).

use super::super::media::Colour;
use super::Bits;

/// The start both codecs share, up to the place of the chroma samples.
pub(super) fn colour(bits: &mut Bits) -> Option<Colour> {
    if bits.flag()? && bits.bits(8)? == 255 {
        // The shape of the pixels, which are drawn square, as on Windows.
        bits.skip(32)?;
    }
    if bits.flag()? {
        // Overscan.
        bits.skip(1)?;
    }
    let mut colour = Colour::default();
    if bits.flag()? {
        bits.skip(3)?;
        colour.full = Some(bits.flag()?);
        if bits.flag()? {
            colour.primaries = bits.byte(8)?;
            colour.transfer = bits.byte(8)?;
            colour.matrix = bits.byte(8)?;
        }
    }
    if bits.flag()? {
        bits.ue()?;
        bits.ue()?;
    }
    Some(colour)
}

/// H.264's own part, from the timing on: how many pictures are stored
/// ahead of one shown before them, when it says.
pub(super) fn h264_reorder(bits: &mut Bits) -> Option<u8> {
    if bits.flag()? {
        bits.skip(65)?;
    }
    let mut hrd = false;
    for _ in 0..2 {
        if !bits.flag()? {
            continue;
        }
        hrd = true;
        let count = bits.upto(31)?;
        bits.skip(8)?;
        for _ in 0..=count {
            bits.ue()?;
            bits.ue()?;
            bits.skip(1)?;
        }
        bits.skip(20)?;
    }
    if hrd {
        bits.skip(1)?;
    }
    bits.skip(1)?;
    if !bits.flag()? {
        return None;
    }
    bits.skip(1)?;
    for _ in 0..4 {
        bits.ue()?;
    }
    bits.small(16)
}
