//! Whether the welcome was shown (ADR-0373): the first steps the window
//! offers, once on each computer.

use crate::errors::ApplicationError;

/// Where it is kept between runs.
pub trait WelcomeStore: Send + Sync {
    /// Whether the welcome was finished or skipped here.
    fn seen(&self) -> bool;

    /// Do not show it by itself any more.
    ///
    /// # Errors
    ///
    /// It could not be kept: the next start shows the welcome again.
    fn set_seen(&self) -> Result<(), ApplicationError>;
}
