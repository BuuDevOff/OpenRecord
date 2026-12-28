//! The containers video and sound files, and the streams of the network,
//! come in.

mod elementary;
mod matroska;
mod mp4;
mod ogg;
mod transport;

use super::media::{Container, Trouble};
use super::source::{peek, Source};

pub(crate) use elementary::AdtsHeader;
pub(crate) use ogg::samples as opus_samples;

/// Open what `source` holds, known by its first bytes.
pub(crate) fn open(mut source: Box<dyn Source>) -> Result<Box<dyn Container>, Trouble> {
    let head = peek(source.as_mut(), 0, 2_048)?;
    if matroska::is_one(&head) {
        return Ok(Box::new(matroska::Matroska::open(source)?));
    }
    if mp4::is_one(&head) {
        return Ok(Box::new(mp4::Mp4::open(source)?));
    }
    if ogg::is_one(&head) {
        return Ok(Box::new(ogg::Ogg::open(source)?));
    }
    if transport::is_one(&head) {
        return Ok(Box::new(transport::Transport::open(source)?));
    }
    elementary::open(source, &head)
}
