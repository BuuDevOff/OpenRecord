//! Whether clips are being kept ready (ADR-0364, `TASK.md` 18.2): what the
//! window shows of it. The switch itself is a preference
//! ([`PreferencesStore::clipping`](super::preferences::PreferencesStore::clipping)).

/// Where the clips stand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ClipState {
    /// Turned off.
    #[default]
    Off,
    /// The last moments are being kept.
    On,
    /// Turned on, but nothing is kept: why, in one sentence for the user.
    /// It is tried again.
    Waiting(String),
}

/// Where the content of the clips waits (ADR-0404).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ClipStorage {
    /// In memory.
    #[default]
    Memory,
    /// In files on the disk.
    Disk {
        /// Their size.
        bytes: u64,
    },
    /// In memory although the disk was chosen: why, in one sentence for the
    /// user.
    Refused(String),
}

/// Says where the clips stand.
pub trait ClipStatus: Send + Sync {
    /// The state now, without waiting for the pipeline.
    fn state(&self) -> ClipState;

    /// Where the content waits, without waiting for the pipeline.
    fn storage(&self) -> ClipStorage {
        ClipStorage::Memory
    }

    /// The user turned the clips off: those a game started stop too, until
    /// that game closes.
    fn skip_game(&self) {}
}

/// A build that keeps no clips.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoClips;

impl ClipStatus for NoClips {
    fn state(&self) -> ClipState {
        ClipState::Off
    }
}
