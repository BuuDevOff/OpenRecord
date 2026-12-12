//! Recovery ports (ADR-0013).

use std::fmt;
use std::io;

use async_trait::async_trait;

use crate::errors::ApplicationError;
use crate::ports::muxing::{Checkpoint, MuxSummary};

/// Durable record of a recording's progress, kept next to the recording
/// so that a later run can tell how much of it is sound.
///
/// Invariant: a record marked durable never claims more than the
/// recording file already holds on stable storage. The caller syncs the
/// container before passing `durable = true`.
pub trait RecoveryJournal: Send + fmt::Debug {
    /// The container holds `checkpoint` in complete units. With `durable`,
    /// the container was synced first, and the journal syncs this record
    /// before returning.
    fn checkpoint(&mut self, checkpoint: &Checkpoint, durable: bool) -> io::Result<()>;

    /// The container was finished cleanly with `summary`. With `durable`,
    /// the container was synced first, and the journal syncs this record.
    fn finalize(&mut self, summary: &MuxSummary, durable: bool) -> io::Result<()>;
}

/// A recovery journal entry summary (details are opaque to the application
/// layer and are owned by the recovery adapter).
#[derive(Debug, Clone)]
pub struct RecoveryEntry {
    /// Opaque entry identifier.
    pub id: String,
    /// Absolute path to the segment or journal this entry refers to.
    pub path: String,
    /// Whether the entry is finalized or still pending repair.
    pub finalized: bool,
}

/// Recovery adapter port.
#[async_trait]
pub trait RecoveryPort: Send + Sync {
    /// Scan the user's recording directory for recoverable sessions.
    async fn scan(&self) -> Result<Vec<RecoveryEntry>, ApplicationError>;
}
