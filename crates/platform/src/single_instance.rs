//! One Open Record per user (ADR-0314).
//!
//! [`claim`] is asked at the start, before anything of the user's is
//! read. The first process to hold a name goes on ([`Claim::Ours`]); a
//! later one asks it to bring its window forward, waits for its answer
//! and ends ([`Claim::HandedOver`]). Three cases keep the user from being
//! locked out:
//!
//! - the first one died: the system gives its name up with it, and the
//!   next start takes it at once;
//! - the first one is ending ([`Instance::ending`]), finishing a recording
//!   or saving: the new start waits for its end, then takes the name, so
//!   the two never write the same files. An update's restart meets this;
//! - the first one hangs: it does not answer within [`Waits::answer`], and
//!   the new start goes on under the next name of a short list, where the
//!   starts after it find it.
//!
//! On Windows the names are a mutex, held by the thread that claims, and
//! events of the `Local\` namespace: they belong to the user's session,
//! need no rights and no file, and nothing is shown. The names say
//! nothing of the user: the caller gives a digest. On Linux and macOS each
//! name is a lock file and a Unix socket in a folder only the user may
//! open (ADR-0397): the system gives the lock up with the process, and the
//! next start takes over the files a crash left. Elsewhere every start goes
//! on.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::second_start::{SecondStart, SecondStartSender, SecondStarts};

#[cfg(all(test, any(windows, unix)))]
mod tests;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod win32;

/// How long a start waits for the instance that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waits {
    /// For its answer, before it is taken for hung.
    pub answer: Duration,
    /// For the end of one that said it is ending.
    pub ending: Duration,
    /// How long an instance may take to open its window and still answer
    /// for itself; one that takes longer is taken for hung.
    pub starting: Duration,
}

/// What a start is to do.
#[derive(Debug)]
pub enum Claim {
    /// Go on: no other instance runs, or none that answers.
    Ours(Instance),
    /// Quit: the instance that runs brought its window forward.
    HandedOver,
}

/// This process's hold on its name, let go when dropped, on Windows on the
/// thread that claimed it.
#[derive(Debug)]
pub struct Instance {
    #[cfg(windows)]
    held: Option<win32::Held>,
    #[cfg(unix)]
    held: Option<unix::Held>,
    sender: SecondStartSender,
    starts: Arc<SecondStarts>,
}

impl Instance {
    /// The starts that came after this one, for the window to answer.
    #[must_use]
    pub fn second_starts(&self) -> Arc<SecondStarts> {
        Arc::clone(&self.starts)
    }

    /// What brings this instance's own window forward, as another start
    /// does: for a click on one of its notifications.
    pub fn bring_forward(&self) -> impl Fn() + Send + Sync + 'static {
        let sender = self.sender.clone();
        move || sender.post(SecondStart::new(false, || {}))
    }

    /// The window closed: from now on a new start waits for the end of
    /// this process instead of asking for its window.
    pub fn ending(&self) {
        #[cfg(any(windows, unix))]
        if let Some(held) = &self.held {
            held.ending();
        }
    }

    /// An instance that holds no name: it goes on without being found.
    fn unnamed() -> Self {
        let (sender, starts) = SecondStarts::channel();
        Self {
            #[cfg(any(windows, unix))]
            held: None,
            sender,
            starts: Arc::new(starts),
        }
    }
}

/// Claim `name` for this process, or hand its start over to the instance
/// that holds it. `safe_mode` tells that instance the start asked for safe
/// mode. `name` holds letters, digits, dots and dashes.
#[cfg(windows)]
#[must_use]
pub fn claim(name: &str, safe_mode: bool, waits: Waits) -> Claim {
    win32::claim(name, safe_mode, waits)
}

/// Claim `name` for this process, or hand its start over to the instance
/// that holds it. `safe_mode` tells that instance the start asked for safe
/// mode. `name` holds letters, digits, dots and dashes.
#[cfg(unix)]
#[must_use]
pub fn claim(name: &str, safe_mode: bool, waits: Waits) -> Claim {
    unix::claim(name, safe_mode, waits)
}

/// Claim `name` for this process: this system has no implementation, so
/// every start goes on.
#[cfg(not(any(windows, unix)))]
#[must_use]
pub fn claim(_name: &str, _safe_mode: bool, _waits: Waits) -> Claim {
    Claim::Ours(Instance::unnamed())
}
