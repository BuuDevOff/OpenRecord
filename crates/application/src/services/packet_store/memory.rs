//! The RAM-only medium of the packet store (spec § 4.4).
//!
//! The capacity is split into segments, each allocated the first time it
//! is written and reused afterwards: an idle store takes no memory, a
//! warm one allocates nothing. Each segment has its own lock, held for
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
    allocated: AtomicU64,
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
                let size = self.segment_len(index);
                segment.resize(size, 0);
                self.allocated.fetch_add(size as u64, Ordering::Relaxed);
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
}
