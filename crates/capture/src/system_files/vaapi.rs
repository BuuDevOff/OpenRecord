//! H.264 and HEVC on Linux, decoded by the graphics card through VA-API
//! (ADR-0394).
//!
//! VA-API decodes the pixels alone: the headers are read, and the pictures
//! kept to predict others from, by `nal`. libva is loaded when a video
//! first needs it; without it, or without a driver that decodes the
//! format, the video is refused in one sentence.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod card;
mod h264;
mod hevc;
mod library;
mod sys;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use super::media::{Codec, Colour, Layout, Packet, Track};
use super::nal::{of_avcc, of_hvcc, units};
use super::refusals;
use super::video::{Fault, Order, Picture, PictureDecoder};
use card::{Card, Format, Shown, Slot};

/// Open a decoder of `track`, or say in one sentence why none is.
pub(super) fn open(track: &Track) -> Result<Box<dyn PictureDecoder>, String> {
    let decoder = match track.codec {
        Codec::H264 => Decoder::<h264::H264>::open(track, of_avcc),
        _ => Decoder::<hevc::Hevc>::open(track, of_hvcc),
    };
    decoder.ok_or_else(|| refusals::no_decoder(track.codec.name()))
}

/// What a codec makes of its units.
trait Syntax: Send {
    /// What a card must decode for the codec to be of use.
    const ANY: Format;

    fn new() -> Self;

    /// Keep the settings in `unit`, when it is one.
    fn set(&mut self, unit: &[u8]);

    /// The format of the settings kept.
    fn format(&self) -> Option<Result<Format, Fault>>;

    /// Decode the units of a packet. `card` is changed for one that
    /// decodes the format of the stream, when that changes.
    fn decode(&mut self, units: &[&[u8]], card: &mut Arc<Card>) -> Result<Vec<Decoded>, Fault>;
}

/// A picture given to the card.
struct Decoded {
    slot: Arc<Slot>,
    /// What is shown of it.
    area: (u32, u32, u32, u32),
    colour: Colour,
    /// Everything stored before it is shown before it.
    starts: bool,
    /// Pictures the stream stores ahead of one shown before them.
    ahead: usize,
}

/// Settings as they came, by their number.
struct Sets<const N: usize>([Option<Box<[u8]>>; N]);

impl<const N: usize> Default for Sets<N> {
    fn default() -> Self {
        Self([const { None }; N])
    }
}

impl<const N: usize> Sets<N> {
    fn put(&mut self, id: u8, unit: &[u8]) {
        if let Some(place) = self.0.get_mut(usize::from(id)) {
            *place = Some(unit.into());
        }
    }

    fn get(&self, id: u8) -> Option<&[u8]> {
        self.0.get(usize::from(id))?.as_deref()
    }

    fn any(&self) -> Option<&[u8]> {
        self.0.iter().flatten().next().map(AsRef::as_ref)
    }
}

/// Change `card` for one that decodes `format`, when it does not.
fn renew(card: &mut Arc<Card>, format: Format) -> Result<(), Fault> {
    if *card.format() != format {
        *card = Card::find(format).ok_or("no card decodes the new format of the stream")?;
    }
    Ok(())
}

/// An open decoder.
struct Decoder<S> {
    syntax: S,
    setup: Vec<Vec<u8>>,
    layout: Layout,
    card: Arc<Card>,
    order: Order,
}

impl<S: Syntax + 'static> Decoder<S> {
    fn open(
        track: &Track,
        sets: impl Fn(&[u8]) -> Option<Vec<&[u8]>>,
    ) -> Option<Box<dyn PictureDecoder>> {
        // A stream with start codes may have its settings so too.
        let setup: Vec<Vec<u8>> = if track.setup.starts_with(&[0, 0]) {
            units(&track.setup, Layout::StartCodes).ok()
        } else {
            sets(&track.setup)
        }
        .unwrap_or_default()
        .into_iter()
        .filter(|unit| !unit.is_empty())
        .map(<[u8]>::to_vec)
        .collect();
        let mut syntax = S::new();
        for unit in &setup {
            syntax.set(unit);
        }
        let format = match syntax.format() {
            Some(format) => format
                .inspect_err(|what| tracing::info!(what, "a video cannot be decoded"))
                .ok()?,
            None => S::ANY,
        };
        Some(Box::new(Self {
            syntax,
            setup,
            layout: track.layout,
            card: Card::find(format)?,
            order: Order::default(),
        }))
    }
}

impl<S: Syntax> PictureDecoder for Decoder<S> {
    fn send(&mut self, packet: &Packet) -> Result<(), Fault> {
        let units = units(&packet.data, self.layout)?;
        let decoded = self.syntax.decode(&units, &mut self.card);
        self.order.before(packet.from);
        for picture in decoded? {
            if picture.starts {
                self.order.starts_again();
            }
            self.order.set_ahead(picture.ahead);
            let (_, _, width, height) = picture.area;
            self.order.push(Picture {
                at: packet.at,
                size: (width, height),
                colour: picture.colour,
                surface: Box::new(Shown {
                    slot: picture.slot,
                    area: picture.area,
                }),
            });
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Picture>, Fault> {
        Ok(self.order.pop())
    }

    fn finish(&mut self) -> Result<(), Fault> {
        self.order.end();
        Ok(())
    }

    fn reset(&mut self) {
        self.order.clear();
        self.syntax = S::new();
        for unit in &self.setup {
            self.syntax.set(unit);
        }
    }
}
