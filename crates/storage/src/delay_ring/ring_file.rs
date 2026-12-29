//! The ring file medium (`TASK.md` 17.3a).
//!
//! Logical positions of the packet store map to blocks: position `p` is
//! byte `p % payload` of block `p / payload`, which lives in slot
//! `(block - first) % blocks` of the file, `first` being the first block
//! ever written: a store that moves here keeps its positions, and starting
//! at the slot they fall in would have the first write wait while the file
//! system fills everything before it with zeros (NTFS does so inside that
//! write: seconds for hundreds of megabytes). The capacity the store sees is
//! `blocks × payload`, so the store's own rule (it writes only past every
//! byte a reader may still read) means a slot is written again only once
//! the store let go of everything in the block it held.
//!
//! **Writes.** The block being filled (the open block) lives in memory.
//! When a write reaches the next block, the open block gets its header
//! (sequence and CRC-32, see [`super::block`]) and goes to the file in one
//! positioned write of the whole block, then into the read cache with a
//! spare buffer for the open block, when a reader is near enough to come to
//! it there; otherwise its buffer is used again at once, and the cache takes
//! no memory while nobody reads (ADR-0430). A block is written once per lap,
//! whole and sector aligned, in the file and in memory (unbuffered I/O
//! needs both, see [`super::aligned`]). A failed write leaves the open block as it
//! was, so the store's next write at the same position tries again; a
//! write that goes back to a block already written (after a failure
//! further on) reads it back first.
//!
//! **Reads.** The open block is read from memory, so the store reads the
//! bytes it has just written. Any other block is read whole into a slot
//! of a small cache (the bounded read-ahead: one block per slot, the
//! least recently used slot reused) and checked there once; cursors at
//! the same place share it. Bytes never written read as zero, as the port
//! says. A RAM index of the sequence last written to each slot tells a
//! block never written from one written over and from one that fails its
//! check:
//!
//! - written over (the store let it go, or a read raced the writer): the
//!   read fails and is counted; the store's own check then reports the
//!   cursor overrun;
//! - failing its check: the read fails, the block is counted and logged by
//!   sequence (never by path), and the store skips it as a damaged record
//!   (a cursor seeks the next keyframe, the writer pushes it out). A block
//!   that fails again in a row is counted once.
//!
//! Locks: the open block, the cache index and each cache slot have their
//! own. The writer holds the open block's lock while it writes a block to
//! the file, but the open block's number is also published on its own, so
//! a read of an older block never takes that lock: it waits for a block
//! write only when it reads the open block itself, or when it finds its
//! slot being written or its block failing a check. Such a read is tried
//! again under the open block's lock, where no block is being written, so
//! a read torn by a concurrent write is never reported as corrupt. Locks
//! are taken in the order open block, cache index, cache slot. Once warm
//! (the open block and every cache slot allocated), nothing allocates.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_application::ports::packet_store::{MediumError, PacketMedium};
use tracing::warn;

use super::aligned::AlignedBlock;
use super::block::{self, BlockFault, BLOCK_HEADER};
use super::io::BlockIo;
use super::{RemoveOnDrop, RingLayout};

/// No block.
const NONE: u64 = u64::MAX;
/// A slot of the file being written: what it held is gone.
const WRITING: u64 = u64::MAX;

const OVERWRITTEN: &str = "a block of the delay ring was written over before it was read";
const CORRUPT: &str = "a block of the delay ring failed its check";

/// What a ring file did, for the storage health of Instant Delay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RingReport {
    /// Blocks written to the file.
    pub blocks_written: u64,
    /// Blocks read from the file (each checked once).
    pub blocks_read: u64,
    /// Reads served by a block already in memory.
    pub cache_hits: u64,
    /// Blocks that failed their check: damaged on disk.
    pub corrupt_blocks: u64,
    /// The sequence of the last block that failed its check.
    pub last_corrupt: Option<u64>,
    /// Reads of a block written over meanwhile.
    pub overwritten_reads: u64,
    /// Block writes the disk refused.
    pub write_failures: u64,
    /// Block reads the disk refused.
    pub read_failures: u64,
    /// Bytes of memory the block buffers hold.
    pub memory: u64,
}

#[derive(Debug)]
struct Counters {
    blocks_written: AtomicU64,
    blocks_read: AtomicU64,
    cache_hits: AtomicU64,
    corrupt_blocks: AtomicU64,
    last_corrupt: AtomicU64,
    overwritten_reads: AtomicU64,
    write_failures: AtomicU64,
    read_failures: AtomicU64,
    memory: AtomicU64,
}

impl Default for Counters {
    fn default() -> Self {
        Self {
            blocks_written: AtomicU64::new(0),
            blocks_read: AtomicU64::new(0),
            cache_hits: AtomicU64::new(0),
            corrupt_blocks: AtomicU64::new(0),
            last_corrupt: AtomicU64::new(NONE),
            overwritten_reads: AtomicU64::new(0),
            write_failures: AtomicU64::new(0),
            read_failures: AtomicU64::new(0),
            memory: AtomicU64::new(0),
        }
    }
}

fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

/// A handle on a ring file's counters, kept by whoever reports storage
/// health while the packet store owns the file.
#[derive(Debug, Clone, Default)]
pub struct RingHealth(Arc<Counters>);

impl RingHealth {
    /// What the ring file did so far.
    #[must_use]
    pub fn report(&self) -> RingReport {
        let counters = &self.0;
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        let last = read(&counters.last_corrupt);
        RingReport {
            blocks_written: read(&counters.blocks_written),
            blocks_read: read(&counters.blocks_read),
            cache_hits: read(&counters.cache_hits),
            corrupt_blocks: read(&counters.corrupt_blocks),
            last_corrupt: (last != NONE).then_some(last),
            overwritten_reads: read(&counters.overwritten_reads),
            write_failures: read(&counters.write_failures),
            read_failures: read(&counters.read_failures),
            memory: read(&counters.memory),
        }
    }
}

/// The block being filled.
struct Open {
    sequence: u64,
    block: AlignedBlock,
}

/// Which block a cache slot holds, and when it was last used.
#[derive(Clone, Copy)]
struct Entry {
    sequence: u64,
    used: u64,
}

/// A cache slot: a whole block, checked.
struct Cached {
    sequence: u64,
    block: AlignedBlock,
}

/// A ring file; see the module documentation. Dropping it closes the file
/// and, for a file it created, deletes it.
pub struct RingFile {
    // Declared first, so the file is closed before `_remove` deletes it.
    io: Box<dyn BlockIo>,
    layout: RingLayout,
    session: u64,
    open: Mutex<Open>,
    /// The open block's sequence, for readers that do not lock it.
    open_sequence: AtomicU64,
    /// The first block written, in slot 0; [`NONE`] before any write.
    first: AtomicU64,
    /// Per slot of the file: 1 + the sequence of the block last written
    /// there, 0 before any, [`WRITING`] while written or after a failed
    /// write.
    written: Box<[AtomicU64]>,
    index: Mutex<Vec<Entry>>,
    cache: Box<[Mutex<Cached>]>,
    /// The open block when a read last came so near to it that a block
    /// sealed then is still cached once the reader is there; [`NONE`]
    /// before.
    near: AtomicU64,
    clock: AtomicU64,
    health: RingHealth,
    /// The file bypasses the system cache.
    unbuffered: bool,
    /// Deletes the file once `io` closed it; held for its drop only.
    _remove: Option<RemoveOnDrop>,
}

impl fmt::Debug for RingFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The path names the user's account: never printed.
        f.debug_struct("RingFile")
            .field("layout", &self.layout)
            .field("read_blocks", &self.cache.len())
            .field("unbuffered", &self.unbuffered)
            .field("report", &self.health.report())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A copy or a block read cannot leave a buffer invalid.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl RingFile {
    /// A ring over `io`, laid out as `layout`, with `read_blocks` blocks
    /// of read cache (at least one), for session `session`.
    pub(crate) fn with_io(
        io: Box<dyn BlockIo>,
        layout: RingLayout,
        read_blocks: usize,
        session: u64,
        remove: Option<RemoveOnDrop>,
    ) -> Self {
        let read_blocks = read_blocks.max(1);
        let health = RingHealth::default();
        let size = layout.block_size() as usize;
        health.0.memory.store(size as u64, Ordering::Relaxed);
        Self {
            io,
            layout,
            session,
            open: Mutex::new(Open {
                sequence: 0,
                block: AlignedBlock::zeroed(size),
            }),
            open_sequence: AtomicU64::new(0),
            first: AtomicU64::new(NONE),
            written: (0..layout.blocks()).map(|_| AtomicU64::new(0)).collect(),
            index: Mutex::new(vec![
                Entry {
                    sequence: NONE,
                    used: 0
                };
                read_blocks
            ]),
            cache: (0..read_blocks)
                .map(|_| {
                    Mutex::new(Cached {
                        sequence: NONE,
                        block: AlignedBlock::empty(),
                    })
                })
                .collect(),
            near: AtomicU64::new(NONE),
            clock: AtomicU64::new(1),
            health,
            unbuffered: false,
            _remove: remove,
        }
    }

    /// The layout of the file.
    #[must_use]
    pub fn layout(&self) -> RingLayout {
        self.layout
    }

    /// Whether the file bypasses the system cache (unbuffered I/O, see
    /// [`super::RingIo`]).
    #[must_use]
    pub fn unbuffered(&self) -> bool {
        self.unbuffered
    }

    /// Mark the file as opened around the system cache.
    pub(crate) fn set_unbuffered(&mut self) {
        self.unbuffered = true;
    }

    /// A handle on the counters, valid after the file is gone.
    #[must_use]
    pub fn health(&self) -> RingHealth {
        self.health.clone()
    }

    fn payload(&self) -> usize {
        self.layout.block_size() as usize - BLOCK_HEADER
    }

    fn slot(&self, sequence: u64) -> usize {
        let blocks = u64::from(self.layout.blocks());
        let first = match self.first.load(Ordering::SeqCst) {
            NONE => 0,
            first => first,
        };
        // Counted round the ring, so blocks before the first have theirs.
        let slot = (sequence % blocks + blocks - first % blocks) % blocks;
        // Below `blocks`, a u32.
        usize::try_from(slot).unwrap_or(0)
    }

    fn too_long(&self, length: usize) -> Result<(), MediumError> {
        let capacity = self.layout.capacity();
        if length as u64 > capacity {
            return Err(MediumError::TooLong {
                length: length as u64,
                capacity,
            });
        }
        Ok(())
    }

    /// Call `each(sequence, offset in its payload, range start, length)`
    /// for every block a range of `length` bytes from `position` touches.
    fn pieces(
        &self,
        position: u64,
        length: usize,
        mut each: impl FnMut(u64, usize, usize, usize) -> Result<(), MediumError>,
    ) -> Result<(), MediumError> {
        self.too_long(length)?;
        let payload = self.payload();
        let mut at = position;
        let mut done = 0;
        while done < length {
            let sequence = at / payload as u64;
            // Below the payload, a usize.
            let offset = usize::try_from(at % payload as u64).unwrap_or(0);
            let piece = (payload - offset).min(length - done);
            each(sequence, offset, done, piece)?;
            done += piece;
            at += piece as u64;
        }
        Ok(())
    }

    /// Make block `sequence` the open block.
    fn move_open(&self, open: &mut Open, sequence: u64) -> Result<(), MediumError> {
        if sequence > open.sequence {
            self.seal(open)?;
        } else {
            // The store writes again where a write failed: the block goes
            // back into memory as it was written. A block that cannot be
            // read back starts from zeros; the store's records in it then
            // fail their own checks and are skipped.
            if self
                .read_written(sequence, 0, &mut open.block[BLOCK_HEADER..], true)
                .is_err()
            {
                open.block.fill(0);
            }
            self.invalidate_from(sequence);
        }
        open.sequence = sequence;
        self.open_sequence.store(sequence, Ordering::SeqCst);
        Ok(())
    }

    /// Whether a reader at block `from` finds the blocks sealed up to `to` in
    /// the read cache when it comes to them. One further than half the slots
    /// does not: the blocks it has read were used after those were sealed, so
    /// the one it needs next is let go first.
    fn within_cache(&self, from: u64, to: u64) -> bool {
        to.checked_sub(from)
            .is_some_and(|blocks| blocks <= self.cache.len().div_ceil(2) as u64)
    }

    /// Write the open block to its slot, and hand it to the read cache when
    /// a reader is near.
    fn seal(&self, open: &mut Open) -> Result<(), MediumError> {
        let sequence = open.sequence;
        let slot = self.slot(sequence);
        block::seal(&mut open.block, self.session, sequence);
        self.written[slot].store(WRITING, Ordering::SeqCst);
        if let Err(error) = self.io.write_all_at(self.layout.offset(slot), &open.block) {
            bump(&self.health.0.write_failures);
            warn!(kind = ?error.kind(), "a delay ring block could not be written");
            return Err(MediumError::Failed(format!(
                "the delay ring could not be written ({:?})",
                error.kind()
            )));
        }
        self.written[slot].store(sequence + 1, Ordering::SeqCst);
        bump(&self.health.0.blocks_written);
        if self.within_cache(self.near.load(Ordering::Relaxed), sequence) {
            self.cache_insert(sequence, &mut open.block);
        }
        let size = self.layout.block_size() as usize;
        if open.block.len() == size {
            open.block.fill(0);
        } else {
            open.block.resize(size);
            self.health
                .0
                .memory
                .fetch_add(size as u64, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Read from block `sequence`, which is not the open block. `settled`
    /// says the caller holds the open block's lock, so no block is being
    /// written; without it, a slot being written or a block failing its
    /// check returns `Ok(false)`: read again under the lock.
    fn read_written(
        &self,
        sequence: u64,
        offset: usize,
        out: &mut [u8],
        settled: bool,
    ) -> Result<bool, MediumError> {
        let slot = self.slot(sequence);
        let written = self.written[slot].load(Ordering::SeqCst);
        if written == WRITING && !settled {
            return Ok(false);
        }
        if written > sequence + 1 {
            bump(&self.health.0.overwritten_reads);
            return Err(MediumError::Failed(OVERWRITTEN.to_owned()));
        }
        if written < sequence + 1 {
            // Never written in this lap.
            out.fill(0);
            return Ok(true);
        }
        // A hit.
        if let Some(index) = self.find(sequence) {
            let cached = lock(&self.cache[index]);
            if cached.sequence == sequence {
                out.copy_from_slice(&cached.block[BLOCK_HEADER + offset..][..out.len()]);
                bump(&self.health.0.cache_hits);
                return Ok(true);
            }
        }
        // A miss: the slot is claimed for this block first, so readers of
        // the same block wait for this read instead of reading it again.
        let index = self.claim(sequence);
        let mut cached = lock(&self.cache[index]);
        if cached.sequence == sequence {
            out.copy_from_slice(&cached.block[BLOCK_HEADER + offset..][..out.len()]);
            bump(&self.health.0.cache_hits);
            return Ok(true);
        }
        cached.sequence = NONE;
        let size = self.layout.block_size() as usize;
        if cached.block.len() != size {
            cached.block.resize(size);
            self.health
                .0
                .memory
                .fetch_add(size as u64, Ordering::Relaxed);
        }
        if let Err(error) = self
            .io
            .read_exact_at(self.layout.offset(slot), &mut cached.block[..])
        {
            drop(cached);
            self.unclaim(index, sequence);
            bump(&self.health.0.read_failures);
            warn!(kind = ?error.kind(), "a delay ring block could not be read");
            return Err(MediumError::Failed(format!(
                "the delay ring could not be read ({:?})",
                error.kind()
            )));
        }
        match block::verify(&cached.block, self.session, sequence) {
            Ok(()) => {
                cached.sequence = sequence;
                out.copy_from_slice(&cached.block[BLOCK_HEADER + offset..][..out.len()]);
                bump(&self.health.0.blocks_read);
                Ok(true)
            }
            Err(fault) => {
                drop(cached);
                self.unclaim(index, sequence);
                if fault == BlockFault::Overwritten
                    || self.written[slot].load(Ordering::SeqCst) != sequence + 1
                {
                    bump(&self.health.0.overwritten_reads);
                    return Err(MediumError::Failed(OVERWRITTEN.to_owned()));
                }
                if !settled {
                    // Perhaps torn by the writer writing this block again.
                    return Ok(false);
                }
                let previous = self.health.0.last_corrupt.swap(sequence, Ordering::Relaxed);
                if previous != sequence {
                    bump(&self.health.0.corrupt_blocks);
                    warn!(
                        block = sequence,
                        "a delay ring block failed its check and is skipped"
                    );
                }
                Err(MediumError::Failed(CORRUPT.to_owned()))
            }
        }
    }

    fn tick(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed)
    }

    /// The cache slot holding `sequence`, marked as just used.
    fn find(&self, sequence: u64) -> Option<usize> {
        let mut index = lock(&self.index);
        let found = index.iter().position(|entry| entry.sequence == sequence)?;
        index[found].used = self.tick();
        Some(found)
    }

    /// The cache slot for `sequence`: the one that holds or loads it, or
    /// the least recently used one, now keyed to it.
    fn claim(&self, sequence: u64) -> usize {
        let mut index = lock(&self.index);
        let found = index
            .iter()
            .position(|entry| entry.sequence == sequence)
            .unwrap_or_else(|| {
                index
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, entry)| entry.used)
                    .map_or(0, |(slot, _)| slot)
            });
        index[found] = Entry {
            sequence,
            used: self.tick(),
        };
        found
    }

    fn unclaim(&self, slot: usize, sequence: u64) {
        let mut index = lock(&self.index);
        if index[slot].sequence == sequence {
            index[slot].sequence = NONE;
        }
    }

    /// Put sealed block `sequence` in the cache in exchange for a spare
    /// buffer, left in `block` (empty the first time a slot is used).
    fn cache_insert(&self, sequence: u64, block: &mut AlignedBlock) {
        let index = self.claim(sequence);
        let mut cached = lock(&self.cache[index]);
        std::mem::swap(&mut cached.block, block);
        cached.sequence = sequence;
    }

    /// Forget every cached block from `sequence` on: they are written
    /// again.
    fn invalidate_from(&self, sequence: u64) {
        let mut index = lock(&self.index);
        for (slot, entry) in index.iter_mut().enumerate() {
            if entry.sequence != NONE && entry.sequence >= sequence {
                entry.sequence = NONE;
                lock(&self.cache[slot]).sequence = NONE;
            }
        }
    }
}

impl PacketMedium for RingFile {
    fn capacity(&self) -> u64 {
        self.layout.capacity()
    }

    /// The file's bytes and the memory of the block buffers.
    fn allocated(&self) -> u64 {
        self.layout.file_bytes() + self.health.0.memory.load(Ordering::Relaxed)
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        let mut open = lock(&self.open);
        self.pieces(position, bytes.len(), |sequence, offset, start, length| {
            if self.first.load(Ordering::SeqCst) == NONE {
                // The file begins here, whatever the position.
                self.first.store(sequence, Ordering::SeqCst);
                open.sequence = sequence;
                self.open_sequence.store(sequence, Ordering::SeqCst);
            }
            if sequence != open.sequence {
                self.move_open(&mut open, sequence)?;
            }
            open.block[BLOCK_HEADER + offset..][..length]
                .copy_from_slice(&bytes[start..start + length]);
            Ok(())
        })
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.pieces(position, out.len(), |sequence, offset, start, length| {
            let target = &mut out[start..start + length];
            let newest = self.open_sequence.load(Ordering::SeqCst);
            if self.within_cache(sequence, newest) {
                self.near.store(newest, Ordering::Relaxed);
            }
            // An older block, without waiting for a block write.
            if sequence < newest && self.read_written(sequence, offset, target, false)? {
                return Ok(());
            }
            let open = lock(&self.open);
            if sequence == open.sequence {
                target.copy_from_slice(&open.block[BLOCK_HEADER + offset..][..length]);
                return Ok(());
            }
            if sequence > open.sequence {
                // Past everything written.
                target.fill(0);
                return Ok(());
            }
            self.read_written(sequence, offset, target, true)
                .map(|_| ())
        })
    }
}
