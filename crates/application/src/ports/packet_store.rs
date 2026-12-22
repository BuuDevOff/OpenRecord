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
}
