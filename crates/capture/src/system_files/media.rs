//! What a container holds, in the terms every reader here shares.

use std::fmt;
use std::io;

use openrecord_media_core::HdrMetadata;

/// How the bytes of a packet are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    /// As the codec makes them.
    Plain,
    /// NAL units after their length, of this many bytes.
    Lengths(u8),
    /// NAL units after start codes.
    StartCodes,
}

/// Samples as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pcm {
    /// Whole numbers of this many bytes, little-endian when `true`.
    /// Those of one byte are unsigned.
    Whole(u8, bool),
    /// Floating point of 4 or 8 bytes, little-endian when `true`.
    Float(u8, bool),
}

/// How a track is encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Codec {
    H264,
    Hevc,
    Av1,
    Aac,
    Opus,
    Flac,
    Mp3,
    Pcm(Pcm),
    /// A video format nothing here decodes, and its name.
    OtherVideo(Option<&'static str>),
    /// A sound format nothing here decodes.
    OtherSound,
}

impl Codec {
    pub(crate) const fn is_video(self) -> bool {
        matches!(
            self,
            Self::H264 | Self::Hevc | Self::Av1 | Self::OtherVideo(_)
        )
    }

    /// The name of a video format, for the user.
    pub(crate) const fn name(self) -> Option<&'static str> {
        match self {
            Self::H264 => Some("H.264"),
            Self::Hevc => Some("HEVC"),
            Self::Av1 => Some("AV1"),
            Self::OtherVideo(name) => name,
            _ => None,
        }
    }
}

/// The colour of a video as H.273 codes; 0 and 2 are "not said".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Colour {
    pub(crate) primaries: u8,
    pub(crate) transfer: u8,
    pub(crate) matrix: u8,
    pub(crate) full: Option<bool>,
}

impl Colour {
    /// This colour, with what it does not say taken from `other`.
    pub(crate) const fn or(self, other: Self) -> Self {
        const fn said(first: u8, second: u8) -> u8 {
            if first == 0 || first == 2 {
                second
            } else {
                first
            }
        }
        Self {
            primaries: said(self.primaries, other.primaries),
            transfer: said(self.transfer, other.transfer),
            matrix: said(self.matrix, other.matrix),
            full: if self.full.is_some() {
                self.full
            } else {
                other.full
            },
        }
    }
}

/// One track of a container.
#[derive(Debug, Clone)]
pub(crate) struct Track {
    pub(crate) codec: Codec,
    /// The codec's own setup: an `avcC`, `hvcC` or `av1C` record, an
    /// `AudioSpecificConfig`, an `OpusHead`, FLAC's metadata.
    pub(crate) setup: Vec<u8>,
    pub(crate) layout: Layout,
    /// Of a video: its size when the container says it, or 0.
    pub(crate) size: (u32, u32),
    pub(crate) colour: Colour,
    pub(crate) hdr: HdrMetadata,
    /// Of a sound: its rate and its channels, or 0.
    pub(crate) rate: u32,
    pub(crate) channels: u16,
}

impl Track {
    pub(crate) fn new(codec: Codec) -> Self {
        Self {
            codec,
            setup: Vec::new(),
            layout: Layout::Plain,
            size: (0, 0),
            colour: Colour::default(),
            hdr: HdrMetadata::default(),
            rate: 0,
            channels: 0,
        }
    }
}

/// One packet of a track. Times are in nanoseconds from the start of the
/// file; before 0 is what is decoded for what follows but never given.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Packet {
    pub(crate) at: i64,
    /// No later packet is shown before this, when the container says.
    pub(crate) from: Option<i64>,
    pub(crate) lasts: Option<u64>,
    /// Decoding can start here.
    pub(crate) key: bool,
    /// Sound at its end that is not part of the track, in nanoseconds.
    pub(crate) padding: u64,
    pub(crate) data: Vec<u8>,
}

impl fmt::Debug for Packet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Packet")
            .field("at", &self.at)
            .field("key", &self.key)
            .field("bytes", &self.data.len())
            .finish_non_exhaustive()
    }
}

/// Why a container cannot be read.
#[derive(Debug)]
pub(crate) enum Trouble {
    /// None of the kinds read here.
    Unknown,
    /// It is not as its kind says; what of it.
    Damaged(&'static str),
    /// Its bytes could not be read.
    Io(io::Error),
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Self::Damaged("ends too early")
        } else {
            Self::Io(error)
        }
    }
}

/// An open container. Each reader of a file opens its own and reads one
/// track of it.
pub(crate) trait Container: Send {
    fn tracks(&self) -> &[Track];

    /// How long the file is, when it is known.
    fn length_ns(&self) -> Option<u64>;

    /// The next packet of `track` in the order they are decoded, `None`
    /// after the last one.
    fn next(&mut self, track: usize) -> Result<Option<Packet>, Trouble>;

    /// Go to where `track` can be decoded from to give what is at `at`:
    /// the last place decoding can start that is not after it, else the
    /// first one.
    fn seek(&mut self, track: usize, at: i64) -> Result<(), Trouble>;
}

/// `ticks` of `scale` a second, in nanoseconds.
pub(crate) fn nanos(ticks: i64, scale: u32) -> i64 {
    let scale = i128::from(scale.max(1));
    let ns = (i128::from(ticks) * 1_000_000_000 + scale / 2).div_euclid(scale);
    i64::try_from(ns).unwrap_or(if ns < 0 { i64::MIN } else { i64::MAX })
}
