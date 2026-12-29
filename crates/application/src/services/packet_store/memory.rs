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
//!
//! [`MemoryMedium::freeze`] shares the segments with a reader. A segment
//! shared this way is never written again: the writer goes on in another
//! one, so what a slow save takes is what was written meanwhile, not a copy
//! of everything held.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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

/// The memory of a segment, shared with the media frozen meanwhile; none
/// before the first write.
type Segment = Option<Arc<Vec<u8>>>;

/// A medium in memory; see the module documentation.
#[derive(Debug)]
pub struct MemoryMedium {
    capacity: u64,
    segment: usize,
    segments: Vec<Mutex<Segment>>,
    spare: Mutex<Spare>,
    allocated: AtomicU64,
}

/// The memory of the segments the store holds nothing of any more.
#[derive(Debug, Default)]
struct Spare {
    /// The logical position of the first segment not taken back yet.
    from: u64,
    segments: Vec<Arc<Vec<u8>>>,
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
            segments: (0..count).map(|_| Mutex::default()).collect(),
            spare: Mutex::default(),
            allocated: AtomicU64::new(0),
        }
    }

    /// The segments the capacity is split into.
    #[must_use]
    pub fn segments(&self) -> usize {
        self.segments.len()
    }

    /// Give back the memory of segment `index`: its bytes read as zero from
    /// now on. For a writer that knows nobody needs them.
    pub fn forget(&self, index: usize) {
        if let Some(memory) = self.lock(index).take() {
            self.allocated
                .fetch_sub(memory.len() as u64, Ordering::Relaxed);
        }
    }

    fn segment_len(&self, index: usize) -> usize {
        let start = index as u64 * self.segment as u64;
        usize::try_from((self.capacity - start).min(self.segment as u64)).unwrap_or(self.segment)
    }

    fn lock(&self, index: usize) -> MutexGuard<'_, Segment> {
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
    fn memory(&self, size: usize) -> Arc<Vec<u8>> {
        let mut spare = self.spare();
        let fits = spare.segments.iter().rposition(|kept| kept.len() == size);
        if let Some(index) = fits {
            let mut memory = spare.segments.swap_remove(index);
            spare.bytes -= size as u64;
            // Nobody shares the memory taken back.
            Arc::make_mut(&mut memory).fill(0);
            return memory;
        }
        self.allocated.fetch_add(size as u64, Ordering::Relaxed);
        Arc::new(vec![0; size])
    }

    /// `segment`'s memory, of `size` bytes, for a write: its own, or that of
    /// another one with the same bytes when a frozen medium reads it.
    fn own<'a>(&self, segment: &'a mut Segment, size: usize) -> &'a mut Vec<u8> {
        if segment
            .as_mut()
            .is_some_and(|it| Arc::get_mut(it).is_none())
        {
            let mut other = self.memory(size);
            if let (Some(shared), Some(other)) = (&*segment, Arc::get_mut(&mut other)) {
                other.copy_from_slice(shared);
            }
            *segment = Some(other);
            self.allocated.fetch_sub(size as u64, Ordering::Relaxed);
        }
        // Not shared, as was just seen to: nothing is copied here.
        Arc::make_mut(segment.get_or_insert_with(|| self.memory(size)))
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
            let memory = self.own(&mut segment, self.segment_len(index));
            memory[offset..offset + length].copy_from_slice(&bytes[start..start + length]);
        })
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.pieces(position, out.len(), |index, offset, start, length| {
            let segment = self.lock(index);
            let target = &mut out[start..start + length];
            match &*segment {
                Some(memory) => target.copy_from_slice(&memory[offset..offset + length]),
                None => target.fill(0),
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
                let memory = self.lock(index).take();
                if let Some(mut memory) = memory {
                    let size = memory.len() as u64;
                    if Arc::get_mut(&mut memory).is_some() {
                        spare.bytes += size;
                        spare.segments.push(memory);
                    } else {
                        // It goes with the frozen medium that reads it.
                        self.allocated.fetch_sub(size, Ordering::Relaxed);
                    }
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

    fn freeze(&self) -> Option<Box<dyn PacketMedium>> {
        let mut allocated = 0;
        let segments = (0..self.segments.len())
            .map(|index| {
                let segment = self.lock(index).clone();
                allocated += segment.as_ref().map_or(0, |memory| memory.len() as u64);
                Mutex::new(segment)
            })
            .collect();
        Some(Box::new(Self {
            capacity: self.capacity,
            segment: self.segment,
            segments,
            spare: Mutex::default(),
            allocated: AtomicU64::new(allocated),
        }))
    }
}
