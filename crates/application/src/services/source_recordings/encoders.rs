//! The encoders the recordings of sources run on: one for all those that show
//! the same picture, encoded the same way.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crate::services::program_output::ProgramOutputs;

/// A launcher and the outputs on its pipeline, held by each recording on it.
pub struct SharedEncoder<L> {
    /// What launches the pipeline.
    pub launcher: Arc<L>,
    /// The recordings on it.
    pub outputs: Arc<ProgramOutputs>,
}

impl<L> fmt::Debug for SharedEncoder<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedEncoder").finish_non_exhaustive()
    }
}

/// The encoders in use, by what they encode.
pub struct SharedEncoders<K, L> {
    kept: Mutex<Vec<(K, Weak<SharedEncoder<L>>)>>,
}

impl<K, L> Default for SharedEncoders<K, L> {
    fn default() -> Self {
        Self {
            kept: Mutex::default(),
        }
    }
}

impl<K, L> fmt::Debug for SharedEncoders<K, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedEncoders").finish_non_exhaustive()
    }
}

impl<K: PartialEq, L> SharedEncoders<K, L> {
    /// The encoder of `key` while a recording holds it, else the one `make`
    /// makes. Two that start at once get the same.
    ///
    /// # Errors
    ///
    /// Why `make` made none.
    pub fn get<E>(
        &self,
        key: K,
        make: impl FnOnce() -> Result<SharedEncoder<L>, E>,
    ) -> Result<Arc<SharedEncoder<L>>, E> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(_, encoder)| encoder.strong_count() > 0);
        let found = kept.iter().find(|(of, _)| *of == key);
        if let Some(encoder) = found.and_then(|(_, encoder)| encoder.upgrade()) {
            return Ok(encoder);
        }
        let encoder = Arc::new(make()?);
        kept.push((key, Arc::downgrade(&encoder)));
        Ok(encoder)
    }
}
