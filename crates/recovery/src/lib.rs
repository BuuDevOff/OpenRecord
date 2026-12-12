//! Open Record — Smart Recovery.
//!
//! Implemented:
//!
//! - The recovery journal (ADR-0013), written next to each recording and
//!   read back after a crash.
//! - The startup recovery scanner (ADR-0025): [`FileRecovery`] finds the
//!   recordings of a directory, walks their fragmented MP4 structure
//!   without decoding, cross-checks it with the journal and says what can
//!   be recovered. It only reads files.
//!
//! Planned capabilities:
//!
//! - Repair to a separate file, validation and discard (ADR-0025, step 2),
//!   and a user-facing recovery report.
//! - Configurable 15-second encoded packet buffer with an explicit memory
//!   cap.
//! - Disk-space monitoring and preallocated emergency reserve.
//!
//! Open Record never blindly truncates arbitrary MP4 bytes. See `TASK.md`
//! section 8.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod adapter;
mod bmff;
mod classify;
mod journal;
mod naming;
mod repair;
mod scanner;
mod space;
#[cfg(test)]
mod testing;
mod walk;

pub use adapter::{FileRecovery, RecoveryConfig};
pub use journal::{
    crc32, create_durable_file, create_journal_file, journal_path_for, read_journal,
    JournalCheckpoint, JournalHeader, JournalReadError, JournalState, JournalWriter,
    JOURNAL_EXTENSION, JOURNAL_VERSION,
};
pub use space::{SpaceProbe, SystemSpace};
