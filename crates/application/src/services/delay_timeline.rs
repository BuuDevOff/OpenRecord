//! Output timeline and splice rules of a delayed cursor (ADR-0089 § 5,
//! ADR-0213, `docs/architecture/instant-delay.md` § 5, `TASK.md` 17.4a
//! and 17.4b).
//!
//! A cursor of the store of encoded packets sends stored content to a
//! lane in segments: delayed content, filler replayed from the store, the
//! content after an Instant Skip. Each segment starts at a stored keyframe
//! of the connection's epoch. [`OutputTimeline`] gives every packet its
//! output timestamps so the lane sees one continuous, monotonic DTS and
//! PTS per track across every splice, with PTS − DTS and the A/V alignment
//! of the stored content kept and no drift however long the session.
//! [`splice`] chooses where to splice: the keyframe for a delay, rounded
//! toward older content, and the AAC frame that goes with it.
//!
//! The code reads an abstract [`TimelinePacket`] (timestamps, track,
//! keyframe flag, epoch, capture time), not the store's records, so it
//! does not depend on how the store lays them out. Pure: no clock, no
//! thread, no I/O. [`feed`] is the cursor that reads the store through
//! a timeline and feeds one destination's lane (TASK.md 17.4c).

mod exact;
pub mod feed;
mod output;
mod packet;
pub mod splice;

#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod splice_tests;
#[cfg(test)]
mod tests;

use thiserror::Error;

pub use output::{Mapped, OutputTimeline, OutputTimes, Shift, Skipped, Splice};
pub use packet::{
    GivenBefore, TimelineLayout, TimelinePacket, Track, TrackEnd, TrackTiming, AAC_FRAME_SAMPLES,
};

/// Why the timeline refused a splice or a packet. The timeline is left as
/// it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum TimelineError {
    /// A time base or frame duration of zero, or a frame shorter than one
    /// tick.
    #[error("invalid track timing")]
    InvalidTiming,
    /// The layout's time bases share too few factors for one exact unit.
    #[error("the track timings do not fit one exact time unit")]
    UnitOverflow,
    /// A timestamp not counted in its track's time base.
    #[error("timestamp in another time base than its track's")]
    TimeBase,
    /// A timestamp left 64 bits once moved to the output timeline.
    #[error("timestamp overflow")]
    Overflow,
    /// A packet of an epoch whose sequence headers the connection has not
    /// sent: it needs new headers or the slate.
    #[error("epoch {packet} differs from the connection's epoch {connection}")]
    EpochMismatch {
        /// The connection's epoch.
        connection: u32,
        /// The packet's epoch.
        packet: u32,
    },
    /// A splice asked at a packet that is not a video keyframe.
    #[error("a splice must start at a video keyframe")]
    NotAVideoKeyframe,
    /// The first video packet of a segment is not the keyframe it started
    /// at.
    #[error("the segment does not start with its keyframe")]
    MissingKeyframe,
    /// A packet fed before any splice.
    #[error("no segment started")]
    NoSegment,
    /// A packet whose DTS is not after the previous one of its track in
    /// the segment.
    #[error("packet out of order")]
    OutOfOrder,
    /// An audio track the layout does not have, or more than 256 of them.
    #[error("unknown track")]
    UnknownTrack,
}
