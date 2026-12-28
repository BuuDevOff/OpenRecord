//! Files of one sound track without a container of its own kind: WAV,
//! FLAC, and AAC in ADTS frames. MP3 files are read by their decoder
//! (`sound::mpeg`): here they are only known for what they are.

mod adts;
mod flac;
mod wav;

use super::super::media::{Codec, Container, Packet, Track, Trouble};
use super::super::source::{peek, Source};

pub(crate) use adts::Header as AdtsHeader;

/// Open the file that starts with `head`.
pub(super) fn open(
    mut source: Box<dyn Source>,
    head: &[u8],
) -> Result<Box<dyn Container>, Trouble> {
    if matches!(head.first_chunk(), Some(b"RIFF" | b"RF64")) && head.get(8..12) == Some(b"WAVE") {
        return Ok(Box::new(wav::Wav::open(source)?));
    }
    // Tags may come first.
    let from = tags(head);
    let first = if from == 0 {
        head.to_vec()
    } else {
        peek(source.as_mut(), from, 2_048)?
    };
    if first.starts_with(b"fLaC") {
        return Ok(Box::new(flac::Flac::open(source, from)?));
    }
    if adts::is_one(&first) {
        return Ok(Box::new(adts::Adts::open(source, from)?));
    }
    if nanomp3::detect(&first) {
        return Ok(Box::new(Mpeg(Track::new(Codec::Mp3))));
    }
    Err(Trouble::Unknown)
}

/// The length of the ID3v2 tag `head` starts with, or 0.
fn tags(head: &[u8]) -> u64 {
    let Some(header) = head.first_chunk::<10>() else {
        return 0;
    };
    if !header.starts_with(b"ID3") {
        return 0;
    }
    let size = header[6..]
        .iter()
        .fold(0_u64, |size, &byte| size << 7 | u64::from(byte & 0x7F));
    let footer = if header[5] & 0x10 == 0 { 0 } else { 10 };
    size + 10 + footer
}

/// An MP3 file, for who looks for a video in it.
struct Mpeg(Track);

impl Container for Mpeg {
    fn tracks(&self) -> &[Track] {
        std::slice::from_ref(&self.0)
    }

    fn length_ns(&self) -> Option<u64> {
        None
    }

    fn next(&mut self, _track: usize) -> Result<Option<Packet>, Trouble> {
        Err(Trouble::Unknown)
    }

    fn seek(&mut self, _track: usize, _at: i64) -> Result<(), Trouble> {
        Err(Trouble::Unknown)
    }
}
