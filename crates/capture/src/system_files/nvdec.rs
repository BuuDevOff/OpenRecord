//! H.264 and HEVC on Linux, decoded by an NVIDIA card through its driver's
//! own library, NVDEC (ADR-0407): that driver has no VA-API.
//!
//! The driver reads the headers itself, so little of `nal` is needed: the
//! first settings say whether a card decodes the video. The libraries are
//! loaded when a video first needs them; without them, or without a card
//! that decodes the format, the video is refused in one sentence.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod card;
mod library;
mod parser;
mod sys;

#[cfg(test)]
mod tests;

use std::ffi::c_int;

use super::media::{Codec, Layout, Packet, Track};
use super::nal::{h264, hevc, settings, units};
use super::refusals;
use super::video::{Fault, Picture, PictureDecoder};
use card::{Context, Format};
use parser::Parser;

/// Open a decoder of `track`, or say in one sentence why none is.
pub(super) fn open(track: &Track) -> Result<Box<dyn PictureDecoder>, String> {
    let setup = settings(track);
    let refused = |what: Fault| tracing::info!(what, "a video cannot be decoded");
    let opened = format(track.codec, &setup).and_then(|format| {
        let context = Context::find(format).ok_or("no card decodes it")?;
        let parser = Parser::open(context, format.codec)?;
        let mut start = Vec::new();
        with_start_codes(&mut start, setup.iter().map(Vec::as_slice));
        Ok(Decoder {
            parser,
            layout: track.layout,
            setup: start,
            starts: true,
            data: Vec::new(),
        })
    });
    opened
        .map(|decoder| Box::new(decoder) as Box<dyn PictureDecoder>)
        .inspect_err(|what| refused(what))
        .map_err(|_| refusals::no_decoder(track.codec.name()))
}

/// What the settings in `setup` ask of a card. Without any, the format most
/// videos have: the parser says what a stream is once it starts.
fn format(codec: Codec, setup: &[Vec<u8>]) -> Result<Format, Fault> {
    let (id, said): (c_int, _) = if codec == Codec::H264 {
        let mut sets = setup.iter().filter(|unit| unit[0] & 0x1F == 7);
        let sps = sets.find_map(|unit| h264::Sps::read(unit));
        let said = sps.map(|sps| {
            let size = (u32::from(sps.width) * 16, u32::from(sps.height) * 16);
            (sps.chroma, sps.depth_luma, sps.depth_chroma, size)
        });
        (sys::CODEC_H264, said)
    } else {
        let mut sets = setup.iter().filter(|unit| unit[0] >> 1 & 0x3F == 33);
        let sps = sets.find_map(|unit| hevc::Sps::read(unit));
        let said = sps.map(|sps| {
            let size = (sps.size.0.into(), sps.size.1.into());
            (sps.chroma, sps.depth_luma, sps.depth_chroma, size)
        });
        (sys::CODEC_HEVC, said)
    };
    let (ten, size) = match said {
        None | Some((1, 8, 8, _)) => (false, said.map_or((0, 0), |(.., size)| size)),
        Some((1, 10, 10, size)) => (true, size),
        Some(_) => return Err("a video that is not 4:2:0 of 8 or 10 bits"),
    };
    Ok(Format {
        codec: id,
        ten,
        size,
    })
}

/// Add `units` to `out`, a start code before each.
fn with_start_codes<'a>(out: &mut Vec<u8>, units: impl IntoIterator<Item = &'a [u8]>) {
    for unit in units {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
}

/// An open decoder.
struct Decoder {
    parser: Parser,
    layout: Layout,
    /// The settings of the track, with start codes.
    setup: Vec<u8>,
    /// The parser has yet to be given them.
    starts: bool,
    /// The packet as the parser takes it; kept for its memory.
    data: Vec<u8>,
}

impl PictureDecoder for Decoder {
    fn send(&mut self, packet: &Packet) -> Result<(), Fault> {
        let units = units(&packet.data, self.layout)?;
        self.data.clear();
        if std::mem::take(&mut self.starts) {
            self.data.extend_from_slice(&self.setup);
        }
        with_start_codes(&mut self.data, units);
        self.parser.send(&self.data, packet.at)
    }

    fn receive(&mut self) -> Result<Option<Picture>, Fault> {
        Ok(self.parser.next())
    }

    fn finish(&mut self) -> Result<(), Fault> {
        self.starts = true;
        self.parser.end()
    }

    fn reset(&mut self) {
        // What the end of the stream lets out is of the place left.
        if let Err(what) = self.finish() {
            tracing::debug!(what, "a decoder did not end what it had");
        }
        self.parser.forget();
    }
}
