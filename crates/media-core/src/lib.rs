//! Open Record — shared media primitives.
//!
//! This crate contains types shared by every media-handling crate:
//! timestamps, rational clocks, pixel and sample formats, and capability
//! identifiers. It intentionally does **not** depend on platform SDKs,
//! codecs or the domain layer, so it can be used from any adapter.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::fmt;

use thiserror::Error;

/// A monotonic timestamp in a given time base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Timestamp {
    /// Number of time-base ticks since the media epoch.
    pub ticks: i64,
    /// Time base in Hertz (ticks per second).
    pub time_base_hz: u32,
}

impl Timestamp {
    /// Build a new timestamp.
    #[must_use]
    pub const fn new(ticks: i64, time_base_hz: u32) -> Self {
        Self {
            ticks,
            time_base_hz,
        }
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}Hz", self.ticks, self.time_base_hz)
    }
}

/// Supported pixel formats. This list is non-exhaustive; platforms expose
/// additional ones through adapter-specific negotiation. Reject invalid
/// container/codec/pixel-format combinations early.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// NV12 (4:2:0, 8-bit).
    Nv12,
    /// P010 (4:2:0, 10-bit).
    P010,
    /// BGRA8 (4:4:4:4, 8-bit per channel).
    Bgra8,
    /// RGBA8.
    Rgba8,
}

/// Supported sample formats for audio buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SampleFormat {
    /// 16-bit signed integer, interleaved.
    I16Interleaved,
    /// 32-bit float, interleaved.
    F32Interleaved,
    /// 32-bit float, planar.
    F32Planar,
}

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
