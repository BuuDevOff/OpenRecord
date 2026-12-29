//! The RAM-only medium of the packet store (spec § 4.4).
//!
//! The capacity is split into segments, each given memory the first time
//! it is written. Once the store holds none of its bytes, its memory
//! serves the next segment written: an idle store takes no memory, a warm
//! one allocates nothing, and the medium takes what the store held at most
//! rather than its capacity. When the store comes to hold less, as after a
//! busy scene, what the next seconds do not need is given back to the system
//! ([`kept`], ADR-0430). Each segment has its own lock, held for
//! one copy, so the writer and a reader contend only when they touch the
//! same segment at the same time.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::ports::packet_store::{MediumError, PacketMedium};

/// The default segment: 64 KiB.
pub const DEFAULT_SEGMENT: usize = 64 * 1024;

/// Memory let go of that is always kept for the next segments.
const MIN_KEPT: u64 = 4 * 1024 * 1024;

/// How much of the memory let go of is kept for the next segments, for a
/// store that holds `held` bytes and just let go of `back`: what came back
/// at once is what a steady scene writes before the next time, so such a
/// scene takes no new memory.
fn kept(held: u64, back: u64) -> u64 {
    MIN_KEPT.max(held / 4).max(back + back / 4)
}

/// A medium in memory; see the module documentation.
#[derive(Debug)]
pub struct MemoryMedium {
    capacity: u64,
    segment: usize,
    segments: Vec<Mutex<Vec<u8>>>,
    spare: Mutex<Spare>,
    allocated: AtomicU64,
}

/// The memory of the segments the store holds nothing of any more.
#[derive(Debug, Default)]
struct Spare {
    /// The logical position of the first segment not taken back yet.
    from: u64,
    segments: Vec<Vec<u8>>,
    /// Bytes of `segments`.
    bytes: u64,
}

impl MemoryMedium {
    /// A medium of `capacity` bytes in segments of [`DEFAULT_SEGMENT`].
    ///
    /// # Panics
    ///
    /// When `capacity` is zero.
    #[must_use]
    pub fn new(capacity: u64) -> Self {
        Self::with_segment(capacity, DEFAULT_SEGMENT)
    }

    /// A medium of `capacity` bytes in segments of `segment` bytes (the
    /// last one may be shorter).
    ///
    /// # Panics
    ///
    /// When `capacity` or `segment` is zero.
    #[must_use]
    pub fn with_segment(capacity: u64, segment: usize) -> Self {
        assert!(capacity > 0 && segment > 0, "an empty medium");
        let count = capacity.div_ceil(segment as u64);
        let count = usize::try_from(count).expect("segments fit in memory");
        Self {
            capacity,
            segment,
            segments: (0..count).map(|_| Mutex::new(Vec::new())).collect(),
            spare: Mutex::default(),
            allocated: AtomicU64::new(0),
        }
    }

    fn segment_len(&self, index: usize) -> usize {
        let start = index as u64 * self.segment as u64;
        usize::try_from((self.capacity - start).min(self.segment as u64)).unwrap_or(self.segment)
    }

    fn lock(&self, index: usize) -> MutexGuard<'_, Vec<u8>> {
        // A copy cannot leave a segment invalid.
        self.segments[index]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn spare(&self) -> MutexGuard<'_, Spare> {
        self.spare.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Zeroed memory for a segment of `size` bytes: that of one taken back,
    /// or new.
    fn memory(&self, size: usize) -> Vec<u8> {
        let mut spare = self.spare();
        let fits = spare.segments.iter().rposition(|kept| kept.len() == size);
        if let Some(index) = fits {
            let mut memory = spare.segments.swap_remove(index);
            spare.bytes -= size as u64;
            memory.fill(0);
            return memory;
        }
        self.allocated.fetch_add(size as u64, Ordering::Relaxed);
        vec![0; size]
    }

    /// Give back what `spare` has beyond `keep` bytes.
    fn trim(&self, spare: &mut Spare, keep: u64) {
        let mut over = 0;
        while spare.bytes > keep {
            let Some(memory) = spare.segments.get(over) else {
                break;
            };
            spare.bytes -= memory.len() as u64;
            self.allocated
                .fetch_sub(memory.len() as u64, Ordering::Relaxed);
            over += 1;
        }
        spare.segments.drain(..over);
    }

    /// Call `each(segment, offset in it, range start in the call, length)`
    /// for every piece of `length` bytes from `position`.
    fn pieces(
        &self,
        position: u64,
        length: usize,
        mut each: impl FnMut(usize, usize, usize, usize),
    ) -> Result<(), MediumError> {
        if length as u64 > self.capacity {
            return Err(MediumError::TooLong {
                length: length as u64,
                capacity: self.capacity,
            });
        }
        let mut at = position % self.capacity;
        let mut done = 0;
        while done < length {
            let index = usize::try_from(at / self.segment as u64).unwrap_or(0);
            let offset = usize::try_from(at % self.segment as u64).unwrap_or(0);
            let piece = (self.segment_len(index) - offset).min(length - done);
            each(index, offset, done, piece);
            done += piece;
            at = (at + piece as u64) % self.capacity;
        }
        Ok(())
    }
}

impl PacketMedium for MemoryMedium {
    fn capacity(&self) -> u64 {
        self.capacity
    }

    fn allocated(&self) -> u64 {
        self.allocated.load(Ordering::Relaxed)
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        self.pieces(position, bytes.len(), |index, offset, start, length| {
            let mut segment = self.lock(index);
            if segment.is_empty() {
                *segment = self.memory(self.segment_len(index));
            }
            segment[offset..offset + length].copy_from_slice(&bytes[start..start + length]);
        })
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.pieces(position, out.len(), |index, offset, start, length| {
            let segment = self.lock(index);
            let target = &mut out[start..start + length];
            if segment.is_empty() {
                target.fill(0);
            } else {
                target.copy_from_slice(&segment[offset..offset + length]);
            }
        })
    }

    fn release(&self, oldest: u64, newest: u64) {
        let mut spare = self.spare();
        // A store that moved here starts far from zero: at most one turn
        // of the ring can hold memory to take back.
        let turn = (oldest / self.capacity).saturating_sub(1) * self.capacity;
        let mut at = spare.from.max(turn);
        let before = spare.bytes;
        loop {
            let index = usize::try_from(at % self.capacity / self.segment as u64).unwrap_or(0);
            let end = at + self.segment_len(index) as u64;
            if end > oldest {
                break;
            }
            // Written again already, one turn later: it is held.
            if at + self.capacity >= newest {
                let memory = std::mem::take(&mut *self.lock(index));
                if !memory.is_empty() {
                    spare.bytes += memory.len() as u64;
                    spare.segments.push(memory);
                }
            }
            at = end;
        }
        spare.from = at;
        let back = spare.bytes - before;
        if back > 0 {
            self.trim(&mut spare, kept(newest.saturating_sub(oldest), back));
        }
    }
}
