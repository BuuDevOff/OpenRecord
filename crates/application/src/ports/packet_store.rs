//! Packet store medium port (TASK.md 17.2a, ADR-0089 §1 and §3).
//!
//! The shared encoded packet store
//! ([`crate::services::packet_store`]) keeps its records in a circular
//! medium: memory for the RAM-only mode
//! ([`crate::services::packet_store::MemoryMedium`]), a preallocated ring
//! file for the SSD-first mode (TASK.md 17.3a, not built). The store owns
//! the record format, the keyframe index, the cursors and retention; a
//! medium only keeps bytes.
//!
//! Positions are logical byte offsets that only grow: a byte at position
//! `p` lives at `p % capacity` of the medium. The store never asks for a
//! range longer than the capacity, writes only past every byte a reader
//! may still read, and checks after each read whether the bytes it read
//! were overwritten meanwhile. A medium therefore needs no knowledge of
//! records or readers: it must only let one writer and any number of
//! readers call it at once, each call seeing whole writes of earlier
//! calls, and make a write that happens before a read visible to it.

use std::fmt;

use thiserror::Error;

/// Why a medium could not read or write.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MediumError {
    /// The range is longer than the medium.
    #[error("{length} bytes do not fit a medium of {capacity} bytes")]
    TooLong {
        /// Length of the range.
        length: u64,
        /// Capacity of the medium.
        capacity: u64,
    },
    /// The medium failed (a disk error, for a file).
    #[error("the packet store medium failed: {0}")]
    Failed(String),
}

/// Circular storage for the packet store; see the module documentation.
pub trait PacketMedium: Send + Sync + fmt::Debug {
    /// Bytes the medium holds; positions wrap at this. Never zero.
    fn capacity(&self) -> u64;

    /// Bytes of memory or disk the medium has taken so far, at most
    /// [`Self::capacity`] plus its own bookkeeping.
    fn allocated(&self) -> u64;

    /// Write `bytes` at logical `position`, wrapping at the capacity.
    ///
    /// # Errors
    ///
    /// [`MediumError::TooLong`] when `bytes` is longer than the
    /// capacity; [`MediumError::Failed`] when the medium fails.
    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError>;

    /// Fill `out` from logical `position`, wrapping at the capacity.
    /// Bytes never written read as zero.
    ///
    /// # Errors
    ///
    /// [`MediumError::TooLong`] when `out` is longer than the capacity;
    /// [`MediumError::Failed`] when the medium fails.
    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError>;

    /// The store holds the bytes from logical `oldest` to `newest` and
    /// nothing before: a medium may take its next bytes from the room of
    /// the others instead of growing to its capacity. Told before
    /// anything is written past `newest`. The default does nothing.
    fn release(&self, oldest: u64, newest: u64) {
        let _ = (oldest, newest);
    }

    /// The medium as it is now, for a reader: nothing written or released
    /// here later changes what it reads there, and nothing is copied for it
    /// (ADR-0430). Called while nobody writes. The default has none.
    fn freeze(&self) -> Option<Box<dyn PacketMedium>> {
        None
    }
}

/// What the holders of an awake store ask its medium for (TASK.md 17.2c,
/// 17.2d).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoreNeeds {
    /// An Instant Delay is on.
    pub delay: bool,
    /// The replay buffer is on.
    pub replay: Option<ReplayNeed>,
}

/// What the replay buffer asks of the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayNeed {
    /// The seconds a save takes.
    pub seconds: u32,
    /// The memory it may take while it is the store's only holder.
    pub max_bytes: u64,
    /// The recorded audio tracks the stream does not carry, together, in
    /// kilobits per second.
    pub extra_kbps: u32,
    /// Keep the content on the disk while the replay is the only holder,
    /// rather than in memory (ADR-0404).
    pub disk: Option<ReplayDisk>,
}

/// What a replay buffer on the disk asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayDisk {
    /// The video's rate, in kilobits per second.
    pub video_kbps: u32,
    /// Video frames per second, rounded up.
    pub frames_per_second: u32,
    /// Whether memory takes over when the disk refuses. Otherwise the
    /// refusal is the answer, and the store stays where it is.
    pub or_memory: bool,
}

/// Where the packet store's medium comes from when the store wakes up
/// (TASK.md 17.2c): memory for the RAM-only mode, the ring file of
/// `openrecord-storage` for the SSD-first and hybrid modes. A source is
/// asked once per activation, never while the store is dormant, so a
/// dormant store holds no memory and no file.
pub trait PacketMediumSource: Send + Sync + fmt::Debug {
    /// A new, empty medium for one activation of the store. Dropping it
    /// gives back its memory or deletes its file.
    ///
    /// # Errors
    ///
    /// [`MediumError::Failed`] when no medium can be made (no space, no
    /// folder, a failed allocation of the file).
    fn open(&self) -> Result<Box<dyn PacketMedium>, MediumError>;

    /// A new, empty medium for what `needs` says the store is held for:
    /// asked when the store wakes and each time that changes, and the
    /// store then moves to it. The same medium whatever the needs by
    /// default.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    fn open_for(&self, needs: &StoreNeeds) -> Result<Box<dyn PacketMedium>, MediumError> {
        let _ = needs;
        self.open()
    }

    /// Why the last medium for a replay buffer wanted on the disk is
    /// memory, as a sentence for the user; `None` when it is not.
    fn replay_in_memory(&self) -> Option<String> {
        None
    }
}

/// What a delayed stream writes, to size its storage (TASK.md 17.3e).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DelaySizing {
    /// The delay the storage must hold.
    pub delay: openrecord_domain::stream::delay::StreamDelay,
    /// The video's rate at most, in kilobits per second.
    pub video_kbps: u32,
    /// The audio tracks together, in kilobits per second.
    pub audio_kbps: u32,
    /// Video frames per second, rounded up.
    pub frames_per_second: u32,
}

/// What the storage of a delay would take, for the user to see before it
/// starts (spec § 4.2, TASK.md 17.10b, ADR-0302).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageEstimate {
    /// The video rate it is sized for, in kilobits per second.
    pub video_kbps: u32,
    /// Bytes of the ring file; 0 when the content waits in memory only.
    pub disk_bytes: u64,
    /// Bytes of memory the content takes.
    pub memory_bytes: u64,
    /// Bytes written to the disk per second.
    pub bytes_per_second: u64,
    /// Bytes written to the disk per hour of streaming.
    pub bytes_per_hour: u64,
    /// Whether the memory and disk budgets of the settings hold it.
    pub within_budget: bool,
}

/// The storage of an Instant Delay: a medium sized for a delay, in the
/// folder the user chose, after a free-space check (TASK.md 17.3e,
/// ADR-0223). The composition root gives the ring file of
/// `openrecord-storage`; tests give memory.
///
/// A refusal is a sentence for the user's screen. It never holds a path:
/// the folder names the account.
pub trait DelayStorage: Send + Sync + fmt::Debug {
    /// Whether storage for `sizing` could be made now: the folder, the
    /// free space. Nothing is created.
    ///
    /// # Errors
    ///
    /// Why it could not, in words.
    fn check(&self, sizing: &DelaySizing) -> Result<(), String>;

    /// What storage for `sizing` would take, without reading the disk;
    /// `None` when this storage does not tell.
    fn estimate(&self, sizing: &DelaySizing) -> Option<StorageEstimate> {
        let _ = sizing;
        None
    }

    /// A new, empty medium for `sizing`. Dropping it gives back its
    /// memory or deletes its file.
    ///
    /// # Errors
    ///
    /// [`MediumError::Failed`] with why, in words.
    fn open(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError>;

    /// A new, empty file on the disk for clips of `sizing`, whatever the
    /// delay's own storage is (ADR-0404). Dropping it deletes the file.
    /// Refused where this storage has no disk.
    ///
    /// # Errors
    ///
    /// [`MediumError::Failed`] with why, in words about clips.
    fn open_clips(&self, sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        let _ = sizing;
        Err(MediumError::Failed(CLIPS_NO_DISK.to_owned()))
    }
}

/// Why clips are not kept on the disk where nothing can.
pub const CLIPS_NO_DISK: &str = "Clips cannot be kept on the disk here: they stay in memory.";
