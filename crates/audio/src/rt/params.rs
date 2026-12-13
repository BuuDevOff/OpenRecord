//! Gain targets shared by the control thread and the mixer (ADR-0021).
//!
//! Every fader, connection gain and balance of the graph has a slot. The
//! control thread writes the target of a slot; the mixer reads it at the
//! start of each block and ramps from the value it reached at the end of
//! the previous block (kept in its own array, never shared) to the
//! target, over one block. A gain-only change of the routing is therefore
//! a few atomic stores: no command, no new graph.
//!
//! Targets are `f32` bits in relaxed atomics: a block may see some
//! targets of a change and the next block the rest, never a torn value.

use std::sync::atomic::{AtomicU32, Ordering};

/// Targets of every parameter slot.
#[derive(Debug)]
pub struct ParamBank {
    targets: Box<[AtomicU32]>,
}

impl ParamBank {
    /// A bank of `capacity` slots, all at 0.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            targets: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
        }
    }

    /// Number of slots.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.targets.len()
    }

    /// Set the target of `slot` (control thread).
    pub fn set(&self, slot: u32, value: f32) {
        if let Some(target) = self.targets.get(slot as usize) {
            target.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    /// The target of `slot` (mixer thread); 0 for a slot out of range.
    #[inline]
    #[must_use]
    pub fn get(&self, slot: u32) -> f32 {
        self.targets
            .get(slot as usize)
            .map_or(0.0, |t| f32::from_bits(t.load(Ordering::Relaxed)))
    }

    /// Bytes held by the bank.
    #[must_use]
    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(&*self.targets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_round_trip_and_out_of_range_reads_zero() {
        let bank = ParamBank::new(4);
        bank.set(2, 0.25);
        assert!((bank.get(2) - 0.25).abs() < f32::EPSILON);
        assert!(bank.get(1).abs() < f32::EPSILON);
        bank.set(9, 1.0);
        assert!(bank.get(9).abs() < f32::EPSILON);
        assert_eq!(bank.capacity(), 4);
        assert_eq!(bank.bytes(), 16);
    }
}
