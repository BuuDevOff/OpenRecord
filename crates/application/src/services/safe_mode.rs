//! Safe mode: a start that opens no saved sources, uses the default
//! layout and loads no plugins (ADR-0219).
//!
//! Safe mode is chosen in one of two ways:
//!
//! - **Asked for**: the `--safe-mode` argument ([`SAFE_MODE_ARG`]).
//! - **After failed starts**: when [`UNFINISHED_STARTS_FOR_SAFE_MODE`]
//!   starts in a row did not settle (see [`StartRecord`]).
//!
//! [`StartGuard::begin`] reads the [`StartHistory`], decides the mode,
//! and counts this start as unfinished before anything else opens. The
//! composition root calls [`StartGuard::settled`] once the run has gone
//! well (the window has been up for a while, or the run exits cleanly),
//! which sets the count back to zero: the next start is a normal one,
//! after a safe start too. A history that cannot be read or written never
//! stops a start: the start is a normal one unless safe mode was asked
//! for, and the failure is logged.
//!
//! Safe mode changes nothing that is saved: the saved scenes and layout
//! are left as they are, unread, and the session keeps its own in memory.

use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tracing::{info, warn};

use crate::errors::ApplicationError;
use crate::ports::start_history::{StartHistory, StartRecord};

/// The argument that asks for safe mode.
pub const SAFE_MODE_ARG: &str = "--safe-mode";

/// Starts in a row that did not settle after which the next start is a
/// safe one. Two, so that one crash (or one start killed early) is not
/// enough; a design choice, not a measured figure.
pub const UNFINISHED_STARTS_FOR_SAFE_MODE: u32 = 2;

/// How long a run is up before the composition root calls
/// [`StartGuard::settled`]: a run killed later than this (from the task
/// manager, at shutdown) is not counted as a failed start. A design
/// choice, not a measured figure.
pub const SETTLE_AFTER: Duration = Duration::from_secs(30);

/// Why this start is a safe one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SafeModeReason {
    /// The user asked for it with [`SAFE_MODE_ARG`].
    Asked,
    /// The last starts did not settle.
    FailedStarts {
        /// How many starts in a row did not settle.
        unfinished_starts: u32,
    },
}

/// How this run starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StartupMode {
    safe: Option<SafeModeReason>,
}

impl StartupMode {
    /// A normal start.
    pub const NORMAL: Self = Self { safe: None };

    /// The mode for a start where safe mode is `asked` for and `record`
    /// is what the last starts left.
    #[must_use]
    pub fn decide(asked: bool, record: StartRecord) -> Self {
        let safe = if asked {
            Some(SafeModeReason::Asked)
        } else if record.unfinished_starts >= UNFINISHED_STARTS_FOR_SAFE_MODE {
            Some(SafeModeReason::FailedStarts {
                unfinished_starts: record.unfinished_starts,
            })
        } else {
            None
        };
        Self { safe }
    }

    /// Why this is a safe start; `None` for a normal one.
    #[must_use]
    pub fn safe_mode(self) -> Option<SafeModeReason> {
        self.safe
    }

    /// Whether this is a safe start.
    #[must_use]
    pub fn is_safe(self) -> bool {
        self.safe.is_some()
    }

    /// Whether the saved scenes, and so their sources, are opened.
    #[must_use]
    pub fn opens_saved_sources(self) -> bool {
        !self.is_safe()
    }

    /// Whether the saved window layout is used instead of the default one.
    #[must_use]
    pub fn uses_saved_layout(self) -> bool {
        !self.is_safe()
    }

    /// Whether plugins are loaded.
    #[must_use]
    pub fn loads_plugins(self) -> bool {
        !self.is_safe()
    }
}

/// Whether `args` (the process arguments, the program's name included or
/// not) ask for safe mode.
pub fn safe_mode_asked<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .any(|arg| arg.as_ref() == OsStr::new(SAFE_MODE_ARG))
}

/// This start's entry in the [`StartHistory`]: counted as unfinished from
/// [`Self::begin`] until [`Self::settled`].
pub struct StartGuard {
    history: Arc<dyn StartHistory>,
    mode: StartupMode,
    settled: AtomicBool,
}

impl std::fmt::Debug for StartGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartGuard")
            .field("mode", &self.mode)
            .field("settled", &self.settled.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl StartGuard {
    /// Read `history`, decide this start's mode with safe mode `asked` or
    /// not, and count this start as unfinished.
    pub fn begin(history: Arc<dyn StartHistory>, asked: bool) -> Self {
        let record = history.load().unwrap_or_else(|error| {
            warn!(%error, "the start history could not be read; counting from zero");
            StartRecord::default()
        });
        let mode = StartupMode::decide(asked, record);
        match mode.safe_mode() {
            Some(SafeModeReason::Asked) => info!("safe mode: asked for"),
            Some(SafeModeReason::FailedStarts { unfinished_starts }) => {
                warn!(
                    unfinished_starts,
                    "safe mode: the last starts did not settle"
                );
            }
            None => {}
        }
        let counted = StartRecord {
            unfinished_starts: record.unfinished_starts.saturating_add(1),
        };
        if let Err(error) = history.save(counted) {
            warn!(%error, "this start could not be counted in the start history");
        }
        Self {
            history,
            mode,
            settled: AtomicBool::new(false),
        }
    }

    /// This start's mode.
    #[must_use]
    pub fn mode(&self) -> StartupMode {
        self.mode
    }

    /// The run went well: set the count of unfinished starts back to zero.
    /// Only the first call writes; later ones do nothing, nor does one
    /// after [`Self::failed`].
    pub fn settled(&self) -> Result<(), ApplicationError> {
        if self.settled.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let result = self.history.save(StartRecord::default());
        if result.is_err() {
            // Let a later call try again.
            self.settled.store(false, Ordering::Release);
        }
        result
    }

    /// The run failed before it could be used, such as when its window did
    /// not open: this start stays counted as unfinished, whatever
    /// [`Self::settled`] is told later. Too late once it settled.
    pub fn failed(&self) {
        self.settled.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests;
