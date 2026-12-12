//! Open Record — Smart Recovery.
//!
//! Implemented: the recovery journal (ADR-0013), written next to each
//! recording and read back after a crash.
//!
//! Planned capabilities:
//!
//! - Configurable 15-second encoded packet buffer with an explicit memory
//!   cap.
//! - Disk-space monitoring and preallocated emergency reserve.
//! - Startup recovery scanner, repair/remux to a separate output, and a
//!   user-facing recovery report.
//!
//! Open Record never blindly truncates arbitrary MP4 bytes. See `TASK.md`
//! section 8.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

// Used by the scanner, wired in a later commit of this series.
#[allow(dead_code)]
mod bmff;
// Used by the scanner, wired in a later commit of this series.
#[allow(dead_code)]
mod classify;
mod journal;
// Used by the scanner, wired in a later commit of this series.
#[allow(dead_code)]
mod naming;
#[cfg(test)]
mod testing;
// Used by the scanner, wired in a later commit of this series.
#[allow(dead_code)]
mod walk;

pub use journal::{
    crc32, create_durable_file, create_journal_file, journal_path_for, read_journal,
    JournalCheckpoint, JournalHeader, JournalReadError, JournalState, JournalWriter,
    JOURNAL_EXTENSION, JOURNAL_VERSION,
};

/// Placeholder for the recovery service.
#[derive(Debug, Default)]
pub struct Recovery;
