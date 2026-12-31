//! What the user does with the keyboard, the mouse and the gamepads,
//! shared with the plugins that show it (ADR-0461).
//!
//! An [`InputShare`] stands between the [`InputWatcher`] of the system and
//! the plugins, and decides what may be told:
//!
//! - the system is watched only while a plugin that asked is shown in a
//!   scene and the user does not hide the inputs;
//! - nothing is told while the user hides them, while a text field of Open
//!   Record has the focus, nor while the watcher says that what is typed is
//!   private (or has not said yet that it is not);
//! - a key pressed meanwhile is not told until it is let go and pressed
//!   again, even when it repeats.
//!
//! What it holds is what waits for the next [`InputShare::round`], a few
//! hundredths of a second, and which keys are down. Nothing is written
//! anywhere, and nothing here is logged.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use futures::channel::mpsc;
use futures::StreamExt as _;

use crate::ports::input_watch::{
    InputEvent, InputKinds, InputSink, InputUnavailable, InputWatch, InputWatcher, NoInputWatcher,
};

/// Most events told at once.
pub const MAX_TOLD: usize = 64;

/// The shortest time between two times something is told: 60 a second.
const BETWEEN: Duration = Duration::from_micros(16_666);

/// Most events that wait. Past it, what is pressed is left out until it is
/// pressed again; what is let go never is.
const MAX_WAITING: usize = 256;

/// How long after the system refused it is asked again.
const TRY_AGAIN: Duration = Duration::from_secs(5);

/// A plugin that asked to be told, at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listener {
    /// Its name, for the sign.
    pub name: String,
    /// What it asked for.
    pub kinds: InputKinds,
    /// Whether a source of it is shown.
    pub shown: bool,
}

/// What the plugins are told at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Round {
    /// Whether they are told of anything; if not, everything held counts as
    /// let go.
    pub open: bool,
    /// What was done since the last time, in order, of every kind: at most
    /// [`MAX_TOLD`], none while not `open`.
    pub events: Vec<InputEvent>,
}

/// What the interface shows of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputStatus {
    /// The plugins shown in a scene that asked to be told.
    pub plugins: Vec<String>,
    /// The user hides the inputs.
    pub hidden: bool,
    /// Why the plugins are told of nothing, if the system is why.
    pub problem: Option<InputUnavailable>,
}

impl InputStatus {
    /// Whether there is something to show the user.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.hidden || !self.plugins.is_empty()
    }
}

/// Wakes who shows the status, from [`InputShare::changes`].
#[derive(Debug)]
pub struct InputChanges(mpsc::Receiver<()>);

impl InputChanges {
    /// Wait until the status changed since the last call; changes close
    /// together may share one wake. `false` once the share is gone.
    pub async fn next(&mut self) -> bool {
        self.0.next().await.is_some()
    }
}

/// Something with two positions.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Key(&'static str),
    Button(u8),
    Pad(u8, &'static str),
}

/// The place of `event` and whether it is held, for one that has.
const fn place(event: &InputEvent) -> Option<(Place, bool)> {
    match *event {
        InputEvent::Key { code, down } => Some((Place::Key(code), down)),
        InputEvent::Button { button, down } => Some((Place::Button(button), down)),
        InputEvent::PadButton { pad, button, down } => Some((Place::Pad(pad, button), down)),
        InputEvent::Move { .. } | InputEvent::Wheel { .. } | InputEvent::PadAxis { .. } => None,
    }
}

#[derive(Default)]
struct State {
    status: InputStatus,
    /// The fields of Open Record that have the focus, by their number.
    fields: HashSet<u64>,
    /// The number of the watch whose events are taken; none while nothing
    /// is watched.
    watch: Option<u64>,
    watches: u64,
    /// What that watch said last.
    private: bool,
    waiting: Vec<InputEvent>,
    /// What the plugins know is held.
    held: HashSet<Place>,
    /// What went down while nothing was told, until it is let go.
    unseen: HashSet<Place>,
    told: Option<Instant>,
    changes: Vec<mpsc::Sender<()>>,
}

impl State {
    /// Whether what the user does now may be told.
    fn is_open(&self) -> bool {
        self.watch.is_some() && !self.private && !self.status.hidden && self.fields.is_empty()
    }

    /// Do `change`; if nothing may be told after it, drop what waits.
    fn settle(&mut self, change: impl FnOnce(&mut Self)) {
        change(self);
        if !self.is_open() {
            self.waiting.clear();
            self.unseen.extend(self.held.drain());
        }
        if self.watch.is_none() {
            // Nobody will say when they are let go.
            self.unseen.clear();
        }
    }

    fn take(&mut self, event: InputEvent) {
        let open = self.is_open();
        let Some((place, down)) = place(&event) else {
            if open {
                self.merge(event);
            }
            return;
        };
        if !down {
            if !self.unseen.remove(&place) && self.held.remove(&place) {
                self.waiting.push(event);
            }
        } else if self.held.contains(&place) || self.unseen.contains(&place) {
            // It repeats.
        } else if open && self.waiting.len() < MAX_WAITING {
            self.held.insert(place);
            self.waiting.push(event);
        } else {
            self.unseen.insert(place);
        }
    }

    /// Add what moved to what waits: one move, one turn of the wheel and one
    /// value for each axis.
    fn merge(&mut self, event: InputEvent) {
        for waiting in &mut self.waiting {
            match (waiting, event) {
                (InputEvent::Move { dx, dy }, InputEvent::Move { dx: x, dy: y }) => {
                    *dx = dx.saturating_add(x);
                    *dy = dy.saturating_add(y);
                    return;
                }
                (InputEvent::Wheel { dy }, InputEvent::Wheel { dy: y }) => {
                    *dy = dy.saturating_add(y);
                    return;
                }
                (
                    InputEvent::PadAxis { pad, axis, value },
                    InputEvent::PadAxis {
                        pad: of,
                        axis: along,
                        value: now,
                    },
                ) if (*pad, *axis) == (of, along) => {
                    *value = now;
                    return;
                }
                _ => {}
            }
        }
        self.waiting.push(event);
    }

    /// Wake who shows the status, if `status` is another one.
    fn show(&mut self, status: InputStatus) {
        if self.status == status {
            return;
        }
        self.settle(|state| state.status = status);
        self.changes.retain_mut(|change| {
            // Full: it was woken and has not looked yet.
            !change
                .try_send(())
                .is_err_and(|error| error.is_disconnected())
        });
    }
}

type Shared = Arc<Mutex<State>>;

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where one watch hands what it sees. One that ended is not listened to.
struct Tap {
    state: Weak<Mutex<State>>,
    watch: u64,
}

impl Tap {
    fn with(&self, act: impl FnOnce(&mut State)) {
        if let Some(state) = self.state.upgrade() {
            let mut state = lock(&state);
            if state.watch == Some(self.watch) {
                act(&mut state);
            }
        }
    }
}

impl InputSink for Tap {
    fn event(&self, event: InputEvent) {
        self.with(|state| state.take(event));
    }

    fn private(&self, private: bool) {
        self.with(|state| state.settle(|state| state.private = private));
    }
}

/// The watch that runs, or when the system last refused one.
#[derive(Default)]
struct Watching {
    runs: Option<(InputKinds, InputWatch)>,
    refused: Option<(InputKinds, Instant)>,
}

/// Decides what the plugins are told of what the user does.
pub struct InputShare {
    watcher: Arc<dyn InputWatcher>,
    state: Shared,
    /// Held while a watch starts or ends, never with `state` by who waits
    /// for it.
    watching: Mutex<Watching>,
}

impl fmt::Debug for InputShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InputShare").finish_non_exhaustive()
    }
}

impl Default for InputShare {
    fn default() -> Self {
        Self::new(Arc::new(NoInputWatcher))
    }
}

impl InputShare {
    /// Share what `watcher` sees. Watches nothing yet, and hides nothing.
    #[must_use]
    pub fn new(watcher: Arc<dyn InputWatcher>) -> Self {
        Self {
            watcher,
            state: Arc::default(),
            watching: Mutex::default(),
        }
    }

    /// Why nothing can be told on this computer, if nothing can.
    #[must_use]
    pub fn unavailable(&self) -> Option<InputUnavailable> {
        self.watcher.unavailable()
    }

    /// What to show the user.
    #[must_use]
    pub fn status(&self) -> InputStatus {
        lock(&self.state).status.clone()
    }

    /// Wakes when [`Self::status`] changed since it last woke.
    #[must_use]
    pub fn changes(&self) -> InputChanges {
        // One slot for the one sender, where wakes merge.
        let (sender, receiver) = mpsc::channel(0);
        lock(&self.state).changes.push(sender);
        InputChanges(receiver)
    }

    /// Hide the inputs from every plugin, from this moment and until it is
    /// called again with `false`.
    pub fn hide(&self, hidden: bool) {
        let mut state = lock(&self.state);
        let status = InputStatus {
            hidden,
            ..state.status.clone()
        };
        state.show(status);
    }

    /// Hide them, or tell them again; whether they are hidden now.
    pub fn toggle(&self) -> bool {
        let hidden = !self.status().hidden;
        self.hide(hidden);
        hidden
    }

    /// The text field of Open Record numbered `field` has the focus, or has
    /// it no more. Nothing is told while one has it.
    pub fn typing(&self, field: u64, focused: bool) {
        lock(&self.state).settle(|state| {
            if focused {
                state.fields.insert(field);
            } else {
                state.fields.remove(&field);
            }
        });
    }

    /// What to tell `listeners` at `now`, and watch what they need from now
    /// on: called again and again while a plugin runs, and once with none
    /// when none does. It may wait for the system as a watch starts or ends.
    pub fn round(&self, listeners: &[Listener], now: Instant) -> Round {
        let shown = listeners.iter().filter(|one| one.shown);
        let wanted = shown
            .clone()
            .fold(InputKinds::default(), |all, one| all.or(one.kinds));
        let hidden = self.status().hidden;
        let needed = if hidden {
            InputKinds::default()
        } else {
            wanted
        };
        let problem = self.watch(needed, now);
        let mut state = lock(&self.state);
        let status = InputStatus {
            plugins: shown.map(|one| one.name.clone()).collect(),
            hidden: state.status.hidden,
            problem: problem.filter(|_| needed.any()),
        };
        state.show(status);
        if !state.is_open() {
            return Round::default();
        }
        let soon = |told| now.saturating_duration_since(told) < BETWEEN;
        if state.waiting.is_empty() || state.told.is_some_and(soon) {
            return Round {
                open: true,
                events: Vec::new(),
            };
        }
        state.told = Some(now);
        let most = state.waiting.len().min(MAX_TOLD);
        Round {
            open: true,
            events: state.waiting.drain(..most).collect(),
        }
    }

    /// Have `needed` watched and nothing more; why it is not, if it is not.
    fn watch(&self, needed: InputKinds, now: Instant) -> Option<InputUnavailable> {
        let mut watching = self.watching.lock().unwrap_or_else(PoisonError::into_inner);
        if watching.runs.as_ref().map(|(kinds, _)| *kinds) == Some(needed) {
            return None;
        }
        if watching.runs.is_some() {
            // First deaf to it, then ended.
            lock(&self.state).settle(|state| state.watch = None);
            watching.runs = None;
        }
        if !needed.any() {
            return None;
        }
        if let Some(why) = self.watcher.unavailable() {
            return Some(why);
        }
        let too_soon = |(kinds, at): (InputKinds, Instant)| {
            kinds == needed && now.saturating_duration_since(at) < TRY_AGAIN
        };
        if watching.refused.is_some_and(too_soon) {
            return Some(InputUnavailable::Failed);
        }
        let number = {
            let mut state = lock(&self.state);
            state.watches += 1;
            state.private = true;
            state.watch = Some(state.watches);
            state.watches
        };
        let tap = Tap {
            state: Arc::downgrade(&self.state),
            watch: number,
        };
        match self.watcher.watch(needed, Arc::new(tap)) {
            Ok(watch) => {
                watching.runs = Some((needed, watch));
                watching.refused = None;
                None
            }
            Err(why) => {
                lock(&self.state).settle(|state| state.watch = None);
                watching.refused = Some((needed, now));
                Some(why)
            }
        }
    }
}

#[cfg(test)]
#[path = "input_share_tests.rs"]
mod tests;
