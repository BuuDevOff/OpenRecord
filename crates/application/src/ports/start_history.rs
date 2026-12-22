//! How the last starts of Open Record ended, for safe mode (ADR-0219).
//!
//! The record counts the starts in a row that never settled: each start
//! adds one before the window opens, and a start that runs long enough or
//! exits cleanly sets it back to zero. A count that stays up means the
//! last starts crashed or were killed early.

use std::sync::{Mutex, PoisonError};

use crate::errors::ApplicationError;

/// The count kept between runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct StartRecord {
    /// Starts in a row that did not settle.
    pub unfinished_starts: u32,
}

/// Where the [`StartRecord`] is kept between runs.
pub trait StartHistory: Send + Sync {
    /// The record the last run left; the default when there is none.
    fn load(&self) -> Result<StartRecord, ApplicationError>;

    /// Keep `record` for the next run.
    fn save(&self, record: StartRecord) -> Result<(), ApplicationError>;
}

/// A [`StartHistory`] in memory, for tests and runs that keep nothing.
#[derive(Debug, Default)]
pub struct InMemoryStartHistory {
    record: Mutex<StartRecord>,
}

impl InMemoryStartHistory {
    /// A history that holds `record`.
    #[must_use]
    pub fn with(record: StartRecord) -> Self {
        Self {
            record: Mutex::new(record),
        }
    }
}

impl StartHistory for InMemoryStartHistory {
    fn load(&self) -> Result<StartRecord, ApplicationError> {
        Ok(*self.record.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn save(&self, record: StartRecord) -> Result<(), ApplicationError> {
        *self.record.lock().unwrap_or_else(PoisonError::into_inner) = record;
        Ok(())
    }
}
