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
//!
//! **Only while it serves.** A cursor further back than the window never
//! reads from it. Once a whole window of content was written with no read
//! that near to the newest bytes, the window's memory goes back and writes
//! go to the file alone. The next read that near has the window fill again,
//! from the next write on ([`HybridMedium::keep`], ADR-0430).

use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use openrecord_application::ports::packet_store::{MediumError, PacketMedium};
use openrecord_application::services::packet_store::MemoryMedium;

/// Nowhere: the window holds nothing, or nothing was written yet.
const NONE: u64 = u64::MAX;

/// Segments of the window given back at each write, once it serves nobody: a
/// large window at once would keep the writer from its packets.
const FORGOTTEN_AT_ONCE: usize = 16;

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
    /// `filled - size .. filled` once it is filled, from `from` on.
    filled: AtomicU64,
    /// Where what the window holds begins, [`NONE`] while it holds nothing.
    /// Raised before its memory goes back.
    from: AtomicU64,
    /// `filled` when a read last came within a window of the newest bytes;
    /// [`NONE`] before the first write.
    wanted: AtomicU64,
    /// The next segment of the window to give back while it holds nothing.
    forgotten: AtomicUsize,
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
            from: AtomicU64::new(NONE),
            wanted: AtomicU64::new(NONE),
            forgotten: AtomicUsize::new(0),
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

    /// Whether the window takes the bytes written at `position`: it goes on
    /// while it serves, stops once a whole window went by without a read of
    /// it, and begins again there after one.
    fn serves(&self, position: u64) -> bool {
        if self.wanted.load(Ordering::SeqCst) == NONE {
            // The first write, wherever the store begins.
            self.filled.store(position, Ordering::SeqCst);
            self.wanted.store(position, Ordering::SeqCst);
        }
        let filled = self.filled.load(Ordering::Relaxed);
        let unread = filled.saturating_sub(self.wanted.load(Ordering::SeqCst));
        let holds = self.from.load(Ordering::Relaxed) != NONE;
        if unread <= self.size {
            if !holds {
                self.from.store(filled.max(position), Ordering::SeqCst);
            }
            return true;
        }
        if holds {
            self.from.store(NONE, Ordering::SeqCst);
            self.forgotten.store(0, Ordering::Relaxed);
        }
        let next = self.forgotten.load(Ordering::Relaxed);
        let end = (next + FORGOTTEN_AT_ONCE).min(self.window.segments());
        (next..end).for_each(|index| self.window.forget(index));
        self.forgotten.store(end, Ordering::Relaxed);
        false
    }

    /// Copy `bytes`, written at `position`, into the window where they
    /// belong to it. Only the writer calls this.
    fn keep(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        if !self.serves(position) {
            let end = position + bytes.len() as u64;
            let newest = self.filled.load(Ordering::Relaxed).max(end);
            self.claimed.store(newest, Ordering::SeqCst);
            self.filled.store(newest, Ordering::SeqCst);
            return Ok(());
        }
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
            self.wanted.store(filled, Ordering::SeqCst);
            if self.from.load(Ordering::SeqCst) <= position {
                self.window.read_at(position, out)?;
                // None of the bytes read was reused by a newer write, or
                // given back.
                if self.claimed.load(Ordering::SeqCst) <= position + self.size
                    && self.from.load(Ordering::SeqCst) <= position
                {
                    self.window_reads.fetch_add(1, Ordering::Relaxed);
                    return Ok(());
                }
            }
        }
        self.file_reads.fetch_add(1, Ordering::Relaxed);
        self.back.read_at(position, out)
    }
}
