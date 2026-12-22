//! A seeded generator for the property runs of this module: xorshift64*
//! (Vigna, 2016), written here so no property-testing crate is needed
//! and every failure names its seed.

use crate::services::delay_controller::Keyframe;

pub(super) const SECOND: i64 = 1_000_000_000;

pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub(super) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// A value in `low..=high`.
    pub(super) fn between(&mut self, low: i64, high: i64) -> i64 {
        let span = u64::try_from(high - low).expect("low <= high") + 1;
        low + i64::try_from(self.below(span)).expect("below the span")
    }

    pub(super) fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// A keyframe index: GOPs of 0.5 to 4 s from `start_ns`, positions 1000
/// apart, a new epoch now and then.
pub(super) fn index(rng: &mut Rng, start_ns: i64, count: usize) -> Vec<Keyframe<u32>> {
    let mut keys = Vec::with_capacity(count);
    let mut capture = start_ns;
    let mut epoch = 1;
    let mut position = 0_u64;
    for _ in 0..count {
        keys.push(Keyframe {
            position,
            epoch,
            capture_ns: capture,
        });
        if rng.chance(3) {
            epoch += 1;
        }
        position += 1000 + rng.below(500);
        capture += rng.between(SECOND / 2, 4 * SECOND);
    }
    keys
}
