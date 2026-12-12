//! Open Record — container muxing.
//!
//! Planned containers: MP4 (moov-at-end and faststart), fMP4, Matroska,
//! WebM, MOV. The muxer validates codec/container compatibility and
//! rejects invalid combinations. See `TASK.md` section 7.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the muxing facade.
#[derive(Debug, Default)]
pub struct Muxers;
