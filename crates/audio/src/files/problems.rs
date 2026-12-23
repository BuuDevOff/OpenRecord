//! Which files of the sources could not be heard, and why (ADR-0333).
//!
//! The backend writes the refusal of a file it opens or reads, the
//! follower that of the file a picture shows; the engine port reads them
//! ([`AudioEnginePort::sound_trouble`]). A source has at most one: that
//! of the file it tried last, gone once a file of it plays or once no
//! plan names it.
//!
//! [`AudioEnginePort::sound_trouble`]: openrecord_application::ports::audio_engine::AudioEnginePort::sound_trouble

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::ports::audio_engine::{SoundProblem, SoundTrouble, SourceKey};

/// The trouble of each source that has one. Never locked on a real-time
/// thread.
#[derive(Debug, Default)]
pub struct Problems(Mutex<HashMap<SourceKey, SoundTrouble>>);

impl Problems {
    fn lock(&self) -> MutexGuard<'_, HashMap<SourceKey, SoundTrouble>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The file at `path` of source `key` is not heard, for `problem`.
    pub fn refused(&self, key: SourceKey, path: &str, problem: SoundProblem) {
        let path = path.to_owned();
        self.lock().insert(key, SoundTrouble { path, problem });
    }

    /// A file of source `key` is heard.
    pub fn heard(&self, key: SourceKey) {
        self.lock().remove(&key);
    }

    /// Forget every source `keep` does not name.
    pub fn retain(&self, keep: impl Fn(SourceKey) -> bool) {
        self.lock().retain(|key, _| keep(*key));
    }

    /// The trouble of source `key`.
    #[must_use]
    pub fn of(&self, key: SourceKey) -> Option<SoundTrouble> {
        self.lock().get(&key).cloned()
    }
}
