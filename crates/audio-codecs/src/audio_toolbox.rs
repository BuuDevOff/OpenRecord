//! AAC-LC through Apple's AudioToolbox (macOS, ADR-0386): the encoder and
//! the decoder, at parity with the Media Foundation ones of Windows.
//!
//! Both are one `AudioConverter`, which asks for its input through a
//! callback. What the codec feeds waits in a buffer the callback reads; an
//! empty buffer answers a status of this module's own, so the converter
//! keeps what it holds and goes on at the next call. Only the end of the
//! stream answers no data, which makes the converter finish.

mod converter;
mod decoder;
mod encoder;

pub use decoder::AtAacDecoder;
pub(crate) use encoder::encoder_available;
pub use encoder::AtAacEncoder;
