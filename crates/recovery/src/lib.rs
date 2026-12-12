//! Open Record — Smart Recovery.
//!
//! Planned capabilities:
//!
//! - Crash-resistant segmented or fragmented recording with keyframe
//!   alignment.
//! - Durable recovery journal with configurable 15-second encoded packet
//!   buffer and explicit memory cap.
//! - Disk-space monitoring and preallocated emergency reserve.
//! - Startup recovery scanner, repair/remux to a separate output, and a
//!   user-facing recovery report.
//!
//! Open Record never blindly truncates arbitrary MP4 bytes. See `TASK.md`
//! section 8.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Placeholder for the recovery service.
#[derive(Debug, Default)]
pub struct Recovery;
