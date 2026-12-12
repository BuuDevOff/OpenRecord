//! Where reconnection delays get their jitter.
//!
//! The application crate has no random-number crate (ADR-0002's
//! allow-list), and the jitter needs no cryptographic quality: it only
//! keeps destinations that failed together from reconnecting in lockstep.
//! [`RandomJitter`] hashes the destination, the attempt and the time with
//! the standard library's randomly keyed `RandomState`. Tests inject
//! [`FixedJitter`] to know every delay exactly.

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hash, Hasher};
use std::time::Instant;

use openrecord_domain::ids::DestinationId;

/// A source of jitter units for
/// [`ReconnectPolicy::jittered_delay_before`](openrecord_domain::stream::ReconnectPolicy::jittered_delay_before).
pub trait JitterSource: Send + Sync + fmt::Debug {
    /// A value spread over the whole `u16` range for the delay before
    /// `attempt` of `destination`: 0 gives the shortest delay, `u16::MAX`
    /// the full one.
    fn unit(&self, destination: DestinationId, attempt: u32) -> u16;
}

/// Jitter from the standard library's randomly keyed hasher.
#[derive(Debug)]
pub struct RandomJitter {
    epoch: Instant,
}

impl RandomJitter {
    /// A new source.
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }
}

impl Default for RandomJitter {
    fn default() -> Self {
        Self::new()
    }
}

impl JitterSource for RandomJitter {
    fn unit(&self, destination: DestinationId, attempt: u32) -> u16 {
        // Every `RandomState::new()` gets different keys.
        let mut hasher = RandomState::new().build_hasher();
        destination.get().hash(&mut hasher);
        attempt.hash(&mut hasher);
        self.epoch.elapsed().hash(&mut hasher);
        let [high, low, ..] = hasher.finish().to_be_bytes();
        u16::from_be_bytes([high, low])
    }
}

/// The same unit every time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedJitter(pub u16);

impl JitterSource for FixedJitter {
    fn unit(&self, _: DestinationId, _: u32) -> u16 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn fixed_jitter_is_fixed() {
        let jitter = FixedJitter(1_234);
        assert_eq!(jitter.unit(DestinationId::from_raw(1), 1), 1_234);
        assert_eq!(jitter.unit(DestinationId::from_raw(2), 9), 1_234);
    }

    #[test]
    fn random_jitter_spreads_its_values() {
        let jitter = RandomJitter::new();
        let units: HashSet<u16> = (0..64)
            .map(|attempt| jitter.unit(DestinationId::from_raw(1), attempt))
            .collect();
        // 64 draws from 65536 values: a handful of collisions at most.
        assert!(units.len() > 48, "{} distinct values", units.len());
        let low = units.iter().filter(|unit| **unit < 32_768).count();
        assert!(
            (8..=56).contains(&low),
            "{low} of {} below half",
            units.len()
        );
    }
}
