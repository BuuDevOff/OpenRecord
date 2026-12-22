//! Audio kept live past Instant Delay (`TASK.md` 17.9b, ADR-0243,
//! `docs/architecture/instant-delay.md` § 10).
//!
//! A destination that keeps some sources live (a microphone, music,
//! alerts) carries one audio track made of two mixes: the delayed part,
//! stored with the video and read by the destination's cursor, and a
//! separate mix of the kept sources that is not delayed. The delayed part
//! is decoded, the live part added sample by sample, and the sum encoded
//! again with the connection's audio settings
//! ([`crate::services::delay_live_audio`]). This port is what that needs
//! from adapters:
//!
//! - [`AudioDecoder`]: one encoded frame of the delayed part to samples.
//! - [`LiveMixCodecs`]: a decoder and an encoder for each segment of the
//!   output (a splice starts both afresh).
//! - [`LiveMixFeed`]: the live mix, read by capture time, never waiting.

use std::collections::BTreeSet;

use openrecord_domain::audio_routing::InputId;
use thiserror::Error;

use crate::ports::encoding::AudioEncoder;

/// Why a codec of the live mix failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LiveAudioError {
    /// A frame of the delayed part could not be decoded.
    #[error("could not decode the delayed audio: {0}")]
    Decode(String),
    /// A decoder or an encoder could not be opened.
    #[error("could not open a codec of the live mix: {0}")]
    Open(String),
}

/// Decoder of the delayed part's track.
pub trait AudioDecoder: Send + std::fmt::Debug {
    /// Decode one raw frame, appending its interleaved `f32` samples to
    /// `out`: the samples of this frame, which stand for the frame's own
    /// timestamp onward (the timing contract of
    /// [`AudioEncoder`](crate::ports::encoding::AudioEncoder)).
    ///
    /// # Errors
    ///
    /// The frame cannot be decoded.
    fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), LiveAudioError>;
}

/// The codecs of one destination's mixed track. Every segment of the
/// output gets a new pair, so no state crosses a splice.
pub trait LiveMixCodecs: Send {
    /// A decoder of the stored delayed part.
    ///
    /// # Errors
    ///
    /// The decoder cannot be opened.
    fn open_decoder(&self) -> Result<Box<dyn AudioDecoder>, LiveAudioError>;

    /// An encoder with the connection's audio settings, whose
    /// configuration record must be the one the connection announced.
    ///
    /// # Errors
    ///
    /// The encoder cannot be opened.
    fn open_encoder(&self) -> Result<Box<dyn AudioEncoder>, LiveAudioError>;
}

/// The mix of the sources kept live, which is not delayed.
///
/// The audio engine fills it as it mixes; the lane reads it by capture
/// time on the media clock, the clock the stored packets' capture times
/// use. A read never waits: what is not there yet is left out.
pub trait LiveMixFeed: Send {
    /// The inputs this mix holds; it holds nothing else.
    fn inputs(&self) -> &BTreeSet<InputId>;

    /// Sample rate, in Hertz.
    fn sample_rate(&self) -> u32;

    /// Channels of the interleaved samples.
    fn channels(&self) -> u8;

    /// Copy the samples captured from `from_ns` on into `out`
    /// (interleaved, `out.len() / channels` frames; the first is the first
    /// sample captured at or after `from_ns`), where they are held, and
    /// return how many frames were copied. Frames not held are left as
    /// they are; the caller zeroes `out` first.
    fn read(&mut self, from_ns: i64, out: &mut [f32]) -> usize;
}
