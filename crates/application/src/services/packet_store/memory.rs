//! The RAM-only medium of the packet store (spec § 4.4).
//!
//! The capacity is split into segments, each given memory the first time
//! it is written. Once the store holds none of its bytes, its memory
//! serves the next segment written: an idle store takes no memory, a warm
//! one allocates nothing, and the medium takes what the store held at most
//! rather than its capacity. Each segment has its own lock, held for
//! one copy, so the writer and a reader contend only when they touch the
//! same segment at the same time.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::ports::packet_store::{MediumError, PacketMedium};

/// The default segment: 64 KiB.
pub const DEFAULT_SEGMENT: usize = 64 * 1024;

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
            memory.fill(0);
            return memory;
        }
        self.allocated.fetch_add(size as u64, Ordering::Relaxed);
        vec![0; size]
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
                    spare.segments.push(memory);
                }
            }
            at = end;
        }
        spare.from = at;
    }
}
