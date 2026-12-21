//! Emergency reserve (ADR-0063, `TASK.md` 8.4 and 8.5).
//!
//! While outputs write to a folder, a file of a fixed size is held on the
//! same volume. When free space falls below the critical level it is
//! deleted first, so that the muxer and the journal have room to finish
//! the last fragment before the outputs stop. The reserve is best effort:
//! a volume that cannot allocate it, or that does not free the space at
//! once when it is deleted (copy-on-write, compression), leaves the
//! outputs to stop without it.
//!
//! The reserve file never holds user data and is never a recording: its
//! name starts with a dot and ends in `.tmp`, so neither a recovery scan
//! nor the recording library takes it for one.

use std::fmt;
use std::path::Path;

use thiserror::Error;

/// 256 MiB: the free space margin ADR-0025 keeps for a repair.
pub const DEFAULT_RESERVE_BYTES: u64 = 256 * 1024 * 1024;

/// Why a reserve could not be taken or given back. The texts name no
/// folder and no file: they hold the account name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ReserveError {
    /// The folder or its drive is gone.
    #[error("The folder or its drive is not available.")]
    Unavailable,
    /// The volume has no room for the reserve.
    #[error("There is not enough free space for the emergency reserve.")]
    Full,
    /// The folder could not be written, or the file not removed.
    #[error("The emergency reserve could not be written or removed.")]
    NotWritable,
}

/// Takes reserves in folders.
pub trait EmergencyReserve: Send + Sync {
    /// Hold `bytes` on the volume of `folder`, in a new file in it. Writes
    /// to the disk: call it from a background thread.
    fn reserve(&self, folder: &Path, bytes: u64) -> Result<Box<dyn SpaceReserve>, ReserveError>;

    /// Remove the reserves a stopped or crashed process left in `folder`,
    /// never one a running process still holds, and nothing else. Returns
    /// how many were removed.
    fn clear_stale(&self, folder: &Path) -> Result<u32, ReserveError>;
}

/// A reserve held on a volume. Dropping it releases it too, ignoring a
/// failure; [`SpaceReserve::release`] reports one.
pub trait SpaceReserve: Send + fmt::Debug {
    /// The bytes held.
    fn bytes(&self) -> u64;

    /// Delete the reserve, giving its space back to the volume.
    fn release(self: Box<Self>) -> Result<(), ReserveError>;
}
