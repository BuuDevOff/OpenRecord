//! An emergency reserve kept in memory.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::ports::emergency_reserve::{EmergencyReserve, ReserveError, SpaceReserve};

#[derive(Debug, Default)]
struct State {
    /// Bytes held by reserves not yet released.
    held: u64,
    /// Reserves taken.
    taken: u32,
    /// Reserves released, by `release` or by a drop.
    released: u32,
    /// What the next `reserve` fails with, if set.
    fail: Option<ReserveError>,
    /// What the next `release` fails with, if set; the bytes are given
    /// back all the same, as a file that is gone leaves nothing held.
    fail_release: Option<ReserveError>,
    /// Stale reserves `clear_stale` reports.
    stale: u32,
    /// Folders asked about, by `reserve` and `clear_stale`.
    asked: Vec<PathBuf>,
}

/// Holds reserves as counters, never on a disk.
#[derive(Debug, Clone, Default)]
pub struct InMemoryEmergencyReserve {
    state: Arc<Mutex<State>>,
}

impl InMemoryEmergencyReserve {
    /// A reserve that succeeds until told otherwise.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Make every later `reserve` fail with `error`, or succeed with
    /// `None`.
    pub fn fail_with(&self, error: Option<ReserveError>) {
        self.lock().fail = error;
    }

    /// Make every later `release` report `error`, or succeed with `None`.
    pub fn fail_release_with(&self, error: Option<ReserveError>) {
        self.lock().fail_release = error;
    }

    /// Have the next `clear_stale` find `count` stale reserves.
    pub fn leave_stale(&self, count: u32) {
        self.lock().stale = count;
    }

    /// Bytes held now.
    #[must_use]
    pub fn held(&self) -> u64 {
        self.lock().held
    }

    /// Reserves taken and released so far.
    #[must_use]
    pub fn counts(&self) -> (u32, u32) {
        let state = self.lock();
        (state.taken, state.released)
    }

    /// Every folder asked about, oldest first.
    #[must_use]
    pub fn asked(&self) -> Vec<PathBuf> {
        self.lock().asked.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl EmergencyReserve for InMemoryEmergencyReserve {
    fn reserve(&self, folder: &Path, bytes: u64) -> Result<Box<dyn SpaceReserve>, ReserveError> {
        let mut state = self.lock();
        state.asked.push(folder.to_path_buf());
        if let Some(error) = state.fail {
            return Err(error);
        }
        state.held += bytes;
        state.taken += 1;
        Ok(Box::new(InMemorySpaceReserve {
            state: Some(Arc::clone(&self.state)),
            bytes,
        }))
    }

    fn clear_stale(&self, folder: &Path) -> Result<u32, ReserveError> {
        let mut state = self.lock();
        state.asked.push(folder.to_path_buf());
        if let Some(error) = state.fail {
            return Err(error);
        }
        Ok(std::mem::take(&mut state.stale))
    }
}

#[derive(Debug)]
struct InMemorySpaceReserve {
    /// `None` once released.
    state: Option<Arc<Mutex<State>>>,
    bytes: u64,
}

impl InMemorySpaceReserve {
    fn give_back(&mut self) -> Result<(), ReserveError> {
        let Some(state) = self.state.take() else {
            return Ok(());
        };
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.held -= self.bytes;
        state.released += 1;
        state.fail_release.map_or(Ok(()), Err)
    }
}

impl SpaceReserve for InMemorySpaceReserve {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn release(mut self: Box<Self>) -> Result<(), ReserveError> {
        self.give_back()
    }
}

impl Drop for InMemorySpaceReserve {
    fn drop(&mut self) {
        let _ = self.give_back();
    }
}
