//! Block buffers whose bytes start on a sector boundary.
//!
//! Unbuffered I/O (`FILE_FLAG_NO_BUFFERING` on Windows) reads into and
//! writes from sector-aligned memory only, and the global allocator gives
//! no such alignment. Without `unsafe`: the buffer is one sector longer
//! than the block, and the block starts at the first sector boundary in
//! it. Moving or swapping a buffer moves its handle, never its bytes, so a
//! block stays aligned wherever it goes.

use std::ops::{Deref, DerefMut};

use super::SECTOR;

/// A block's bytes, starting on a [`SECTOR`] boundary.
pub(crate) struct AlignedBlock {
    raw: Vec<u8>,
    start: usize,
    len: usize,
}

impl AlignedBlock {
    /// No bytes, nothing allocated.
    pub(crate) const fn empty() -> Self {
        Self {
            raw: Vec::new(),
            start: 0,
            len: 0,
        }
    }

    /// `len` zero bytes.
    pub(crate) fn zeroed(len: usize) -> Self {
        let mut block = Self::empty();
        block.resize(len);
        block
    }

    /// Hold `len` zero bytes from now on; allocates a new buffer.
    pub(crate) fn resize(&mut self, len: usize) {
        let sector = SECTOR as usize;
        let raw = vec![0; len + sector];
        // A byte pointer can always be aligned; were it not, the start
        // stays at 0 and an unbuffered write fails, which the ring reports.
        let start = raw.as_ptr().align_offset(sector);
        self.start = if start < sector { start } else { 0 };
        self.raw = raw;
        self.len = len;
    }
}

impl Deref for AlignedBlock {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.raw[self.start..self.start + self.len]
    }
}

impl DerefMut for AlignedBlock {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.raw[self.start..self.start + self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aligned(block: &AlignedBlock) -> bool {
        (block.as_ptr() as usize).is_multiple_of(SECTOR as usize)
    }

    #[test]
    fn blocks_start_on_a_sector_and_stay_there_when_moved() {
        let mut first = AlignedBlock::zeroed(1 << 20);
        let mut second = AlignedBlock::empty();
        assert!(second.is_empty());
        second.resize(64 * 1024);
        assert_eq!((first.len(), second.len()), (1 << 20, 64 * 1024));
        assert!(aligned(&first) && aligned(&second));
        assert!(first.iter().all(|byte| *byte == 0));
        first[0] = 7;
        std::mem::swap(&mut first, &mut second);
        assert!(aligned(&first) && aligned(&second));
        assert_eq!((first.len(), second[0]), (64 * 1024, 7));
        let moved = Box::new(second);
        assert!(aligned(&moved));
    }
}
