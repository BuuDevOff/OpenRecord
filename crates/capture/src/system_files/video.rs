//! Pictures decoded here (ADR-0394): what every decoder gives, and which
//! one takes a track.

mod av1;
mod colour;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod order;
pub(crate) mod stream;
// Its rows are converted with AVX2 where the processor has it.
#[allow(unsafe_code)]
#[path = "../video_file/yuv.rs"]
pub(crate) mod yuv;

use std::fmt;

use super::media::{Codec, Colour, Packet, Track};
use super::refusals;

pub(crate) use colour::Painter;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use order::Order;

/// A picture in memory: a plane of luma, then one of Cb and Cr side by
/// side at half the width and half the height. Samples of `ten` bits take
/// two bytes, in their high bits (P010); the others one (NV12).
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Planes {
    pub(crate) ten: bool,
    pub(crate) luma: Vec<u8>,
    pub(crate) luma_pitch: usize,
    pub(crate) chroma: Vec<u8>,
    pub(crate) chroma_pitch: usize,
}

/// Where a decoded picture is until it is read. One that is not wanted
/// never is.
pub(crate) trait Surface: Send {
    /// Read it; `None` when the graphics card does not let it be.
    fn planes(&self) -> Option<Planes>;
}

/// A decoded picture.
pub(crate) struct Picture {
    /// The time of its packet.
    pub(crate) at: i64,
    pub(crate) size: (u32, u32),
    /// What the codec's own headers say of its colour.
    pub(crate) colour: Colour,
    pub(crate) surface: Box<dyn Surface>,
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picture")
            .field("at", &self.at)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

/// What is wrong with a packet or with the decoder, for the log.
pub(crate) type Fault = &'static str;

/// A decoder of one track.
pub(crate) trait PictureDecoder: Send {
    /// Give it the next packet, in the order of the track.
    fn send(&mut self, packet: &Packet) -> Result<(), Fault>;

    /// The next picture in the order they are shown; `None` until more
    /// packets are given.
    fn receive(&mut self) -> Result<Option<Picture>, Fault>;

    /// There are no more packets: every picture left can be received.
    fn finish(&mut self) -> Result<(), Fault>;

    /// Forget what was given: the next packet is a key one from elsewhere.
    fn reset(&mut self);
}

/// Open a decoder for `track`, or say in one sentence why none is.
pub(crate) fn open(track: &Track) -> Result<Box<dyn PictureDecoder>, String> {
    let none = || refusals::no_decoder(track.codec.name());
    match track.codec {
        Codec::Av1 => av1::Av1::open(&track.setup)
            .map(|decoder| Box::new(decoder) as Box<dyn PictureDecoder>)
            .ok_or_else(none),
        #[cfg(target_os = "linux")]
        Codec::H264 | Codec::Hevc => {
            // NVIDIA's driver has no VA-API.
            super::vaapi::open(track).or_else(|_| super::nvdec::open(track))
        }
        #[cfg(target_os = "macos")]
        Codec::H264 | Codec::Hevc => super::apple::video_toolbox::open(track),
        _ => Err(none()),
    }
}
