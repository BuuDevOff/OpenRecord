//! Open Record — Smart Recovery.
//!
//! Implemented:
//!
//! - The recovery journal (ADR-0013), written next to each recording and
//!   read back after a crash.
//! - The startup recovery scanner (ADR-0025): [`FileRecovery`] finds the
//!   recordings of a directory, walks their fragmented MP4 structure
//!   without decoding, cross-checks it with the journal and says what can
//!   be recovered. A scan only reads files.
//! - Repair to a separate file (ADR-0025): the complete fragments are
//!   copied to `<stem>.recovered.<ext>`, published with `create_new` and a
//!   rename after a free-space check ([`SpaceProbe`]). The recording and
//!   its journal are only read.
//! - Validation of a repaired copy against its recording, and a discard of
//!   the recording that only a passing validation made by the same
//!   [`FileRecovery`] allows.
//! - Salvage past damage (ADR-0073): the whole fragments after a damaged
//!   or missing one are kept, renumbered in the copy, and the validation
//!   checks the copy against the bytes the recording gives for it.
//! - Per-fragment CRC-32 checksums in journal version 2 (ADR-0073), read
//!   back from the recording by [`JournalWriter`] and checked by the scan,
//!   the repair and the validation. Version 1 journals still read.
//! - Progress of repairs and validations, cancellable from inside a
//!   report (ADR-0073), and scans of subfolders down to a depth limit
//!   that never follow links or junctions.
//! - Matroska and WebM recordings (ADR-0073): the scan walks their
//!   clusters without decoding, a complete cluster being the checkpoint;
//!   the repaired copy ends at the last complete cluster, with its sizes
//!   filled in, a `Duration`, a `SeekHead` and `Cues`, and the validation
//!   rebuilds those bytes to compare. Checksums are not journaled for
//!   them.
//! - Classic MP4 and MOV files cut before their `moov` are reported as
//!   not recoverable, with the reason. A recording chosen as classic MP4
//!   or MOV is written as fragmented MP4 under a journal that names the
//!   classic container and finished in place at its stop (ADR-0264): cut
//!   before then it is recovered as the fragmented MP4 it is, with its
//!   checksums, and finished it is whole.
//! - Dismissal of a recording nothing can be recovered from (ADR-0126): a
//!   small versioned marker, `<recording>.ordismissed`, binds the choice
//!   to the recording and its journal as they were, and later scans report
//!   the recording as dismissed while both stay so.
//! - The recording library (ADR-0228): [`FileRecordingLibrary`] lists a
//!   recordings folder through the scanner, with the size, duration,
//!   tracks and state of each recording and of each repaired copy, whose
//!   headers it reads the same way, and with those of the classic MP4 and
//!   MOV files Open Record wrote, read from their `moov`. It says which
//!   files Open Record made (ADR-0354).
//!
//! The desktop app scans its recordings folder with one [`FileRecovery`]
//! at startup and shows the report, with a confirmation before any
//! removal (ADR-0031).
//!
//! Planned capabilities:
//!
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
mod classic;
mod classify;
mod dismissal;
mod ebml;
mod journal;
mod library;
mod matroska;
mod naming;
mod origin;
mod progress;
mod repair;
mod scanner;
mod space;
mod splice;
#[cfg(test)]
mod testing;
mod validate;
mod walk;

pub use adapter::{FileRecovery, RecoveryConfig};
pub use journal::{
    crc32, create_durable_file, create_journal_file, create_recording_file, journal_container,
    journal_path_for, read_journal, FragmentChecksum, JournalCheckpoint, JournalHeader,
    JournalReadError, JournalState, JournalWriter, RecordingFile, JOURNAL_EXTENSION,
    JOURNAL_VERSION, OLDEST_JOURNAL_VERSION,
};
pub use library::FileRecordingLibrary;
pub use space::{SpaceProbe, SystemSpace};
