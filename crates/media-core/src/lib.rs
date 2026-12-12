//! Open Record — shared media primitives.
//!
//! This crate contains types shared by every media-handling crate:
//! timestamps, rational clocks, pixel and sample formats, color space
//! descriptors and the opaque frame types that cross trait boundaries.
//! It intentionally does **not** depend on platform SDKs, codecs or the
//! domain layer, so it can be used from any adapter.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod color;
mod format;
mod frame;
mod time;

pub use color::{ColorPrimaries, ColorRange, ColorSpace, MatrixCoefficients, TransferFunction};
pub use format::{ChannelLayout, PixelFormat, SampleFormat};
pub use frame::{AudioFrame, GpuTextureHandle, VideoFrame};
pub use time::{FrameRate, Timestamp};

use thiserror::Error;

/// Errors related to media primitives.
#[derive(Debug, Error)]
pub enum MediaError {
    /// A format negotiation failed because no common ground exists.
    #[error("no compatible format")]
    NoCompatibleFormat,

    /// A time-base conversion overflowed.
    #[error("time-base conversion overflow")]
    TimeBaseOverflow,
}
