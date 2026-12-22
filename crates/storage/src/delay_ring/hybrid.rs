//! The hybrid medium (`TASK.md` 17.3d): a short RAM window of the newest
//! bytes beside the ring file.
//!
//! Every write goes to the ring file first and then to the window, so the
//! file always holds everything and the window is only a copy of its
//! newest bytes: cursors close to live (a short delay, the replay buffer)
//! read from memory and never touch the disk, while cursors further back
//! read the file. The window is a [`MemoryMedium`] of its own size, whose
//! position `p` is the file's position `p`.
//!
//! A read in the window is checked as the store checks its own: the
//! writer raises `claimed` before it copies into the window and `filled`
//! after, and a read whose bytes the writer may have reused meanwhile
//! (`claimed` past the read's start plus the window) is read from the file
//! again. A range only partly in the window is read from the file.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::packet_store::{MediumError, PacketMedium};
use openrecord_application::services::packet_store::MemoryMedium;

/// Where a hybrid medium's reads were served from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HybridReport {
    /// Reads served by the RAM window.
    pub window_reads: u64,
    /// Reads served by the file.
    pub file_reads: u64,
}

/// A RAM window in front of another medium; see the module documentation.
pub struct HybridMedium {
    back: Box<dyn PacketMedium>,
    window: MemoryMedium,
    size: u64,
    /// The end of the newest write; the window holds
    /// `filled - size .. filled` once it is filled.
    filled: AtomicU64,
    /// Raised before the window is written, to `filled`'s next value.
    claimed: AtomicU64,
    window_reads: AtomicU64,
    file_reads: AtomicU64,
}

impl fmt::Debug for HybridMedium {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HybridMedium")
            .field("back", &self.back)
            .field("window", &self.size)
            .field("report", &self.report())
            .finish_non_exhaustive()
    }
}

impl HybridMedium {
    /// A window of `window` bytes (at most the capacity of `back`, and at
    /// least one byte) in front of `back`.
    #[must_use]
    pub fn new(back: Box<dyn PacketMedium>, window: u64) -> Self {
        let size = window.clamp(1, back.capacity());
        Self {
            back,
            window: MemoryMedium::new(size),
            size,
            filled: AtomicU64::new(0),
            claimed: AtomicU64::new(0),
            window_reads: AtomicU64::new(0),
            file_reads: AtomicU64::new(0),
        }
    }

    /// Bytes of the window.
    #[must_use]
    pub fn window(&self) -> u64 {
        self.size
    }

    /// Where the reads so far were served from.
    #[must_use]
    pub fn report(&self) -> HybridReport {
        HybridReport {
            window_reads: self.window_reads.load(Ordering::Relaxed),
            file_reads: self.file_reads.load(Ordering::Relaxed),
        }
    }

    /// Copy `bytes`, written at `position`, into the window where they
    /// belong to it. Only the writer calls this.
    fn keep(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        let filled = self.filled.load(Ordering::Relaxed);
        let end = position + bytes.len() as u64;
        let newest = filled.max(end);
        let start = newest.saturating_sub(self.size);
        if newest > filled {
            self.claimed.store(newest, Ordering::SeqCst);
            // Bytes skipped between the last write and this one were
            // never written: they read as zero.
            let hole = filled.max(start);
            if position > hole {
                let zeros = [0_u8; 4096];
                let mut at = hole;
                while at < position {
                    let length = usize::try_from(position - at)
                        .map_or(zeros.len(), |left| left.min(zeros.len()));
                    self.window.write_at(at, &zeros[..length])?;
                    at += length as u64;
                }
            }
        }
        if end > start {
            let skip = usize::try_from(start.saturating_sub(position)).unwrap_or(bytes.len());
            self.window
                .write_at(position.max(start), &bytes[skip.min(bytes.len())..])?;
        }
        if newest > filled {
            self.filled.store(newest, Ordering::SeqCst);
        }
        Ok(())
    }
}

impl PacketMedium for HybridMedium {
    fn capacity(&self) -> u64 {
        self.back.capacity()
    }

    fn allocated(&self) -> u64 {
        self.back.allocated() + self.window.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.back.write_at(position, bytes)?;
        self.keep(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        let end = position + out.len() as u64;
        let filled = self.filled.load(Ordering::SeqCst);
        if !out.is_empty() && position >= filled.saturating_sub(self.size) && end <= filled {
            self.window.read_at(position, out)?;
            // None of the bytes read was reused by a newer write.
            if self.claimed.load(Ordering::SeqCst) <= position + self.size {
                self.window_reads.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
        }
        self.file_reads.fetch_add(1, Ordering::Relaxed);
        self.back.read_at(position, out)
    }
}
