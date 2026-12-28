//! Open Record — shared media primitives.
//!
//! This crate contains types shared by every media-handling crate: the
//! media clock and timestamps, frame rates, pixel and sample formats,
//! color-space descriptors, static HDR metadata, the arithmetic between HDR
//! and SDR colour and the opaque frame types that cross trait boundaries.
//! It depends on no platform SDK, codec or other workspace crate, so any
//! layer may use it.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod bitstream;
mod color;
pub mod flac;
mod format;
mod frame;
pub mod hdr;
mod hdr_metadata;
mod time;

pub use color::{ColorPrimaries, ColorRange, ColorSpace, MatrixCoefficients, TransferFunction};
pub use format::{ChannelLayout, PixelFormat, SampleFormat};
pub use frame::{AudioFrame, FrameStorage, GpuTextureHandle, VideoFrame};
pub use hdr_metadata::{
    Chromaticity, ContentLightLevel, HdrMetadata, HdrMetadataError, MasteringDisplay,
    CHROMATICITY_UNIT, LUMINANCE_UNIT, MAX_CHROMATICITY, MAX_LUMINANCE,
};
pub use time::{
    FrameRate, ManualMediaClock, MediaClock, SystemMediaClock, Timestamp, NANOSECOND_TIME_BASE,
};

use thiserror::Error;

/// Errors related to media primitives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MediaError {
    /// A format negotiation failed because no common ground exists.
    #[error("no compatible format")]
    NoCompatibleFormat,

    /// A time base of zero ticks per second was used.
    #[error("time base must be positive")]
    InvalidTimeBase,

    /// A time-base conversion overflowed.
    #[error("time-base conversion overflow")]
    TimeBaseOverflow,
}
