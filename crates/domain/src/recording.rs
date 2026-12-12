//! Recording-domain types.

use crate::ids::RecordingSessionId;

/// The runtime state of a recording session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordingState {
    /// Session created but not started.
    Idle,
    /// Session is actively recording.
    Recording,
    /// Session is paused; a resume will continue the same file or a new
    /// segment, depending on configuration.
    Paused,
    /// Session is stopping and finalizing output.
    Stopping,
    /// Session completed successfully.
    Stopped,
    /// Session ended with an unrecoverable error.
    Failed,
}

/// A recording session descriptor.
#[derive(Debug, Clone)]
pub struct RecordingSession {
    /// Identifier.
    pub id: RecordingSessionId,
    /// Current state.
    pub state: RecordingState,
    /// User-facing session title.
    pub title: String,
}
