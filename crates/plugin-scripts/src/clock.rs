//! How long a call into a script may last.
//!
//! The clock runs while the script's code does, and stands still while it
//! waits for Open Record. Past the limit the engine is interrupted, which
//! ends the call with the line it was at. A script can still go on: it
//! catches the error in a loop of its own, or is inside one long search that
//! the engine cannot interrupt. A thread of its own then ends the process.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long one call into a script may last.
pub const CALL_LIMIT: Duration = Duration::from_secs(1);

/// How much longer an interrupted script may take to return. With
/// [`LOOK_EVERY`], the whole stays under the two seconds a plugin may leave
/// Open Record without an answer.
const GRACE: Duration = Duration::from_millis(250);
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// The message of a call that lasted too long.
pub(crate) const TOO_LONG: &str = "a call took longer than 1 second";

#[derive(Debug, Default)]
struct State {
    /// When the call in progress is over; none while no script code runs.
    until: Option<Instant>,
    /// Where the script was when it was first interrupted.
    place: Option<String>,
}

/// Counts one call at a time. Cheap to share.
#[derive(Debug, Clone, Default)]
pub(crate) struct Clock(Arc<Mutex<State>>);

impl Clock {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `call`, script code, against the clock.
    pub(crate) fn time<T>(&self, call: impl FnOnce() -> T) -> T {
        *self.state() = State {
            until: Some(Instant::now() + CALL_LIMIT),
            place: None,
        };
        let done = call();
        self.state().until = None;
        done
    }

    /// Run `wait`, which is no script code, with the clock stopped. Called
    /// from within [`Self::time`].
    pub(crate) fn stopped<T>(&self, wait: impl FnOnce() -> T) -> T {
        let stopped = Instant::now();
        let until = self.state().until.take();
        let done = wait();
        self.state().until = until.map(|until| until + stopped.elapsed());
        done
    }

    /// Whether the call lasted too long.
    pub(crate) fn is_over(&self) -> bool {
        let until = self.state().until;
        until.is_some_and(|until| Instant::now() >= until)
    }

    /// The script was at `place` when it was interrupted; the first time
    /// counts.
    pub(crate) fn interrupted_at(&self, place: String) {
        self.state().place.get_or_insert(place);
    }

    /// From now on call `end` with the reason once a script goes on
    /// [`GRACE`] after its limit. `end` runs with the clock held, so nothing
    /// else writes to the pipe meanwhile, and ends the process.
    pub(crate) fn watch(&self, end: impl FnOnce(&str) + Send + 'static) -> std::io::Result<()> {
        let watched = Arc::downgrade(&self.0);
        std::thread::Builder::new()
            .name("script-clock".into())
            .spawn(move || loop {
                std::thread::sleep(LOOK_EVERY);
                // The script ended, and its clock with it.
                let Some(state) = watched.upgrade() else {
                    return;
                };
                let state = state.lock().unwrap_or_else(PoisonError::into_inner);
                if state
                    .until
                    .is_some_and(|until| Instant::now() >= until + GRACE)
                {
                    let reason = match &state.place {
                        Some(place) => format!("{place}: {TOO_LONG}"),
                        None => TOO_LONG.to_owned(),
                    };
                    return end(&reason);
                }
            })
            .map(drop)
    }
}
