//! The buffer sizes chosen in Settings > Audio, kept between runs
//! (TASK.md 6.10b, ADR-0285).
//!
//! A size is kept per input of the routing, by the input's stable
//! identifier ([`SourceKey`]), as frames at the device's rate
//! ([`BufferSize`]). An input
//! with no entry uses its device's own period. The sizes are kept apart
//! from the routing document, so choosing one is not a routing edit and
//! is not undone with the routing.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use crate::errors::ApplicationError;
use crate::ports::audio::BufferSize;
use crate::ports::audio_engine::SourceKey;

/// The sizes chosen, by input.
pub type ChosenBufferSizes = BTreeMap<SourceKey, BufferSize>;

/// Where the chosen buffer sizes are kept.
pub trait BufferSizeStore: Send + Sync {
    /// The sizes kept.
    ///
    /// # Errors
    ///
    /// Why they could not be read; no size is then used.
    fn load(&self) -> Result<ChosenBufferSizes, ApplicationError>;

    /// Keep `sizes` in place of every size kept so far.
    ///
    /// # Errors
    ///
    /// Why they could not be written; what was kept is then unchanged.
    fn save(&self, sizes: &ChosenBufferSizes) -> Result<(), ApplicationError>;
}

/// Sizes kept in memory for the run only: a session whose routing is not
/// kept on disk, and tests.
#[derive(Debug, Default)]
pub struct InMemoryBufferSizes {
    sizes: Mutex<ChosenBufferSizes>,
}

impl BufferSizeStore for InMemoryBufferSizes {
    fn load(&self) -> Result<ChosenBufferSizes, ApplicationError> {
        Ok(self
            .sizes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn save(&self, sizes: &ChosenBufferSizes) -> Result<(), ApplicationError> {
        sizes.clone_into(&mut self.sizes.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(frames: u32) -> BufferSize {
        BufferSize {
            frames,
            sample_rate: 48_000,
        }
    }

    #[test]
    fn the_sizes_kept_in_memory_are_replaced_whole() {
        let store = InMemoryBufferSizes::default();
        assert!(store.load().unwrap().is_empty());
        store
            .save(&ChosenBufferSizes::from([
                (SourceKey(1), size(128)),
                (SourceKey(2), size(480)),
            ]))
            .unwrap();
        store
            .save(&ChosenBufferSizes::from([(SourceKey(2), size(240))]))
            .unwrap();
        assert_eq!(
            store.load().unwrap(),
            ChosenBufferSizes::from([(SourceKey(2), size(240))])
        );
    }
}
