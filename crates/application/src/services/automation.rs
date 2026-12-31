//! Advanced Automation: follows the user's rules (ADR-0466).
//!
//! [`AutomationService`] keeps the rules, and one thread that looks at them
//! ([`engine`]). The thread starts with the first rule that is on, the first
//! condition edited or the first run by hand. It sleeps until something is
//! told (a change of the scenes, [`AutomationService::set_outputs`],
//! [`AutomationService::tell_plugin_event`], the watch of the programs), or
//! until the time a rule waits for. Only a rule that listens to a sound
//! makes it look ten times a second.
//!
//! The thread ends once no rule is on, no run goes on and no condition is
//! edited ([`Engine::rests`]): a change of the scenes then wakes nothing
//! and reads nothing. The engine outlives it, so the next thread finds the
//! variables, the history and the rules turned off as they were.
//!
//! What it is told merges: many changes of the scenes while it works are one
//! look. Events are kept in order, [`MOST_EVENTS`] at most.
//!
//! Slow steps (a recording, a clip) run on threads of their own, at most
//! [`MOST_SLOW`] together, so that no rule waits for the disk or a device of
//! another.
//!
//! The names of programs and the titles of windows are never logged.

pub mod engine;
mod facts;
mod status;
#[cfg(test)]
mod tests;
mod world;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::JoinHandle;
use std::time::Duration;

use futures::channel::mpsc;
use futures::StreamExt;
use openrecord_domain::automation::{Automation, Command, Group, Moment, Needs};
use openrecord_domain::ids::RuleId;
use tracing::{error, info, warn};

use self::engine::{Engine, Next, LEVELS_EVERY};
use crate::errors::ApplicationError;
use crate::ports::automation::{AutomationActions, AutomationStore, StepProblem};
use crate::ports::programs::{ProgramWatch, ProgramsSeen, ProgramsWanted, ProgramsWatched};

pub use facts::{Event, Facts, OnAir, OutputsNow, ProjectNow, World};
pub use status::{
    AutomationStatus, Cause, HistoryEntry, Outcome, RuleStatus, Standing, Tripped, HISTORY,
};
pub use world::{ProjectWorld, WallClock};

/// The most events that wait to be looked at; more are not taken.
pub const MOST_EVENTS: usize = 64;

/// The most slow steps done together.
pub const MOST_SLOW: usize = 4;

/// The looks in a row after which the interface is told again: a series of
/// steps can be long.
const LOOKS_IN_A_ROW: usize = 32;

/// Why the rules were not changed.
#[derive(Debug, thiserror::Error)]
pub enum AutomationError {
    /// A rule or a variable is not right, or there are too many.
    #[error("these rules cannot be kept")]
    Invalid,
    /// They could not be written; those before stay.
    #[error(transparent)]
    NotSaved(#[from] ApplicationError),
}

/// Told when a rule is turned off for running without end, on the rules'
/// thread: the rule's name. It must not wait.
pub type TrippedHook = Arc<dyn Fn(&str) + Send + Sync>;

/// What the service works with.
pub struct AutomationParts {
    /// The rules kept.
    pub rules: Automation,
    /// Where they are kept.
    pub store: Arc<dyn AutomationStore>,
    /// What the rules see.
    pub world: Arc<dyn World>,
    /// Who does what they say.
    pub actions: Arc<dyn AutomationActions>,
    /// Who tells the programs.
    pub programs: Arc<dyn ProgramWatch>,
    /// Told when a rule is turned off.
    pub tripped: TrippedHook,
    /// Whether something tells the events of plugins: the interface offers
    /// to wait for them then.
    pub plugin_events: bool,
    /// Follow no rule in this run: a safe start.
    pub resting: bool,
}

impl std::fmt::Debug for AutomationParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutomationParts").finish_non_exhaustive()
    }
}

/// What the thread is told of the condition being edited.
#[derive(Default)]
enum Draft {
    /// Nothing new.
    #[default]
    Same,
    /// There is none.
    None,
    /// Read this one.
    Read(Group),
}

/// What the thread was told since it last looked.
#[allow(clippy::struct_excessive_bools)] // Each is told on its own.
#[derive(Default)]
struct Told {
    changed: bool,
    rules: bool,
    stop: bool,
    outputs: OutputsNow,
    programs: Option<ProgramsSeen>,
    events: VecDeque<Event>,
    lost: u64,
    by_hand: VecDeque<RuleId>,
    done: Vec<(u64, Result<(), StepProblem>)>,
    draft: Draft,
    /// Whether the thread runs.
    started: bool,
}

struct Shared {
    parts: AutomationParts,
    rules: Mutex<Arc<Automation>>,
    /// One change of the rules at a time; held across the disk.
    saving: Mutex<()>,
    told: Mutex<Told>,
    wake: Condvar,
    status: Mutex<Arc<AutomationStatus>>,
    subscribers: Mutex<Vec<mpsc::Sender<()>>>,
    slow: AtomicUsize,
    /// What the rules went through. The thread holds it while it runs.
    engine: Mutex<Engine>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Tell the thread something.
    fn tell(&self, what: impl FnOnce(&mut Told)) {
        let mut told = lock(&self.told);
        what(&mut told);
        told.changed = true;
        self.wake.notify_one();
    }

    fn event(told: &mut Told, event: Event) {
        if told.events.len() < MOST_EVENTS {
            told.events.push_back(event);
        } else {
            told.lost += 1;
        }
    }

    /// What the watch saw, and what started and ended since. A program seen
    /// for the first time did neither.
    fn programs_seen(&self, seen: ProgramsSeen) {
        self.tell(|told| {
            let before = told.programs.take().unwrap_or_default();
            for (program, runs) in &seen.running {
                match before.running.get(program) {
                    Some(ran) if ran != runs => {
                        let event = if *runs { Event::Started } else { Event::Ended };
                        Self::event(told, event(program.clone()));
                    }
                    _ => {}
                }
            }
            told.programs = Some(seen);
        });
    }

    fn notify(&self) {
        lock(&self.subscribers).retain_mut(|sender| match sender.try_send(()) {
            Ok(()) => true,
            Err(error) => !error.is_disconnected(),
        });
    }

    fn publish(&self, status: &AutomationStatus) {
        let mut held = lock(&self.status);
        if **held == *status {
            return;
        }
        *held = Arc::new(status.clone());
        drop(held);
        self.notify();
    }

    /// Change the rules with `change` and keep them.
    fn edit(&self, change: impl FnOnce(&mut Automation)) -> Result<(), AutomationError> {
        let _saving = lock(&self.saving);
        let before = Arc::clone(&lock(&self.rules));
        let mut next = Automation::clone(&before);
        change(&mut next);
        if next == *before {
            return Ok(());
        }
        if !next.is_valid() {
            return Err(AutomationError::Invalid);
        }
        self.parts.store.save(&next)?;
        *lock(&self.rules) = Arc::new(next);
        self.tell(|told| told.rules = true);
        self.notify();
        Ok(())
    }

    /// Turn `rules` off and say so, once each. A rule whose switch cannot be
    /// saved is still off until the next start: the engine keeps it so.
    fn turn_off(&self, rules: &std::collections::BTreeSet<RuleId>) {
        let names: Vec<String> = {
            let held = lock(&self.rules);
            rules
                .iter()
                .filter_map(|id| held.rule(*id).map(|rule| rule.name.clone()))
                .collect()
        };
        warn!(
            rules = names.len(),
            "rules that ran without end are turned off"
        );
        let saved = self.edit(|automation| {
            for id in rules {
                if let Some(rule) = automation.rule_mut(*id) {
                    rule.enabled = false;
                }
            }
        });
        if let Err(error) = saved {
            warn!(%error, "rules turned off are on again at the next start");
        }
        for name in names {
            (self.parts.tripped)(&name);
        }
    }
}

/// Wakes on every change of the rules or of what is shown of them.
#[derive(Debug)]
pub struct AutomationSubscription(mpsc::Receiver<()>);

impl AutomationSubscription {
    /// Wait for the next change; many since the last call are one. `None`
    /// once the service is gone.
    pub async fn changed(&mut self) -> Option<()> {
        self.0.next().await
    }
}

/// The user's rules and the thread that follows them. See the module.
pub struct AutomationService {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for AutomationService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutomationService").finish_non_exhaustive()
    }
}

impl AutomationService {
    /// The rules of `parts`. Nothing is followed before [`Self::follow`].
    #[must_use]
    pub fn new(parts: AutomationParts) -> Self {
        let rules = Mutex::new(Arc::new(parts.rules.clone()));
        let engine = Mutex::new(Engine::new(parts.resting));
        Self {
            shared: Arc::new(Shared {
                engine,
                parts,
                rules,
                saving: Mutex::new(()),
                told: Mutex::default(),
                wake: Condvar::new(),
                status: Mutex::default(),
                subscribers: Mutex::default(),
                slow: AtomicUsize::new(0),
            }),
            thread: Mutex::new(None),
        }
    }

    /// Follow the rules that are on, from now on.
    pub fn follow(&self) {
        let rules = self.rules();
        if rules.on && !self.is_resting() && rules.rules.iter().any(|rule| rule.enabled) {
            self.tell(|_| {});
        }
    }

    /// Tell the thread `what`, which starts it.
    fn tell(&self, what: impl FnOnce(&mut Told)) {
        let mut thread = lock(&self.thread);
        self.shared.tell(what);
        let mut told = lock(&self.shared.told);
        if told.started || told.stop {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("openrecord-automation".to_owned())
            .spawn(move || run(&shared));
        let before = match spawned {
            Ok(handle) => {
                told.started = true;
                thread.replace(handle)
            }
            Err(error) => {
                error!(%error, "the rules are not followed: no thread");
                None
            }
        };
        drop(told);
        // One that rested has ended, or does now: it waits for nothing.
        if before.is_some_and(|before| before.join().is_err()) {
            error!("the rules' thread panicked");
        }
    }

    /// Tell the thread `what` if it runs.
    fn tell_if_running(&self, what: impl FnOnce(&mut Told)) {
        let mut told = lock(&self.shared.told);
        what(&mut told);
        if told.started {
            told.changed = true;
            self.shared.wake.notify_one();
        }
    }

    /// Whether this run follows no rule, after a safe start.
    #[must_use]
    pub fn is_resting(&self) -> bool {
        self.shared.parts.resting
    }

    /// The rules. Never waits for the disk.
    #[must_use]
    pub fn rules(&self) -> Arc<Automation> {
        Arc::clone(&lock(&self.shared.rules))
    }

    /// Change the rules with `change` and keep them. Blocks on the disk:
    /// not on the interface's thread.
    ///
    /// # Errors
    ///
    /// When they are not right or could not be written: nothing changed.
    pub fn edit(&self, change: impl FnOnce(&mut Automation)) -> Result<(), AutomationError> {
        self.shared.edit(change)?;
        self.follow();
        Ok(())
    }

    /// What the interface shows.
    #[must_use]
    pub fn status(&self) -> Arc<AutomationStatus> {
        Arc::clone(&lock(&self.shared.status))
    }

    /// Wake at every change of [`Self::rules`] and [`Self::status`].
    #[must_use]
    pub fn subscribe(&self) -> AutomationSubscription {
        let (sender, receiver) = mpsc::channel(0);
        lock(&self.shared.subscribers).push(sender);
        AutomationSubscription(receiver)
    }

    /// The recording or the stream changed.
    pub fn set_outputs(&self, outputs: OutputsNow) {
        self.tell_if_running(|told| told.outputs = outputs);
    }

    /// The plugin `plugin` tells its event `name`.
    pub fn tell_plugin_event(&self, plugin: &str, name: &str) {
        let event = Event::Plugin {
            plugin: plugin.to_owned(),
            name: name.to_owned(),
        };
        let mut told = lock(&self.shared.told);
        // Nobody waits for it before the thread runs.
        if told.started {
            Shared::event(&mut told, event);
            told.changed = true;
            self.shared.wake.notify_one();
        }
    }

    /// Run the THEN steps of `rule` now, whatever its conditions are worth.
    pub fn run_now(&self, rule: RuleId) {
        self.tell(|told| {
            if told.by_hand.len() < MOST_EVENTS {
                told.by_hand.push_back(rule);
            }
        });
    }

    /// Read `condition` too, without running anything, or no more: the one
    /// being edited.
    pub fn preview(&self, condition: Option<Group>) {
        match condition {
            Some(condition) => self.tell(|told| told.draft = Draft::Read(condition)),
            None => self.tell_if_running(|told| told.draft = Draft::None),
        }
    }

    /// The time on the wall, as the rules read it.
    #[must_use]
    pub fn moment(&self) -> Moment {
        self.shared.parts.world.look(&Needs::default()).moment
    }

    /// Whether something tells the events of plugins.
    #[must_use]
    pub fn has_plugin_events(&self) -> bool {
        self.shared.parts.plugin_events
    }

    /// Who tells the programs, for the interface.
    #[must_use]
    pub fn programs(&self) -> &Arc<dyn ProgramWatch> {
        &self.shared.parts.programs
    }

    /// Who does what the rules say, for the interface.
    #[must_use]
    pub fn actions(&self) -> &Arc<dyn AutomationActions> {
        &self.shared.parts.actions
    }

    /// Follow nothing any more, without waiting for a step being done.
    pub fn ask_stop(&self) {
        self.shared.tell(|told| told.stop = true);
    }

    /// Follow nothing any more and wait for the thread. A slow step being
    /// done ends on its own.
    pub fn stop(&self) {
        self.ask_stop();
        let handle = lock(&self.thread).take();
        if handle.is_some_and(|handle| handle.join().is_err()) {
            error!("the rules' thread panicked");
        }
    }
}

impl Drop for AutomationService {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The watch of the programs, as the rules need it.
#[derive(Default)]
struct Watching {
    wanted: ProgramsWanted,
    watch: Option<Box<dyn ProgramsWatched>>,
}

impl Watching {
    /// Watch what `needs` asks for, or nothing.
    fn follow(&mut self, needs: &Needs, shared: &Arc<Shared>) {
        let wanted = ProgramsWanted {
            front: needs.front,
            titles: needs.titles,
            running: needs.programs.clone(),
        };
        if wanted == self.wanted {
            return;
        }
        self.watch = None;
        lock(&shared.told).programs = None;
        self.wanted = wanted.clone();
        if wanted.is_empty() {
            return;
        }
        let told: Weak<Shared> = Arc::downgrade(shared);
        self.watch = shared.parts.programs.watch(
            wanted,
            Arc::new(move |seen| {
                if let Some(shared) = told.upgrade() {
                    shared.programs_seen(seen);
                }
            }),
        );
    }
}

/// Wakes the thread when the scenes or the studio change.
struct LookAgain(Weak<Shared>);

impl Wake for LookAgain {
    fn wake(self: Arc<Self>) {
        if let Some(shared) = self.0.upgrade() {
            shared.tell(|_| {});
        }
    }
}

/// The rules' thread, until it is stopped or nothing is left to follow.
fn run(shared: &Arc<Shared>) {
    info!("the rules are followed");
    // As the thread before left it; that one is gone once this is held.
    let mut engine = lock(&shared.engine);
    engine.set_rules(&lock(&shared.rules).clone());
    let mut watching = Watching::default();
    let mut changes = shared.parts.world.changes();
    let waker = Waker::from(Arc::new(LookAgain(Arc::downgrade(shared))));
    let mut needs = engine.needs();
    watching.follow(&needs, shared);
    let mut wait = Some(Duration::ZERO);
    loop {
        // A slow step still tells how it went: it needs this thread.
        let rests = wait.is_none() && engine.rests() && shared.slow.load(Ordering::Acquire) == 0;
        let Some(mut told) = heard(shared, wait, rests) else {
            break;
        };
        // Taken before the look, so that a change during it is another one.
        let mut context = Context::from_waker(&waker);
        while let Poll::Ready(Some(())) = changes.poll_next_unpin(&mut context) {}
        if std::mem::take(&mut told.rules) {
            engine.set_rules(&lock(&shared.rules).clone());
        }
        match std::mem::take(&mut told.draft) {
            Draft::Same => {}
            Draft::None => engine.set_draft(None),
            Draft::Read(condition) => engine.set_draft(Some(condition)),
        }
        if told.lost > 0 {
            warn!(events = told.lost, "too many events at once for the rules");
        }
        let wanted = engine.needs();
        if wanted != needs {
            needs = wanted;
            watching.follow(&needs, shared);
            told.programs = None;
        }
        wait = look(shared, &mut engine, &needs, told);
        let tripped = engine.take_tripped();
        shared.publish(engine.status());
        if !tripped.is_empty() {
            shared.turn_off(&tripped);
        }
    }
    info!("the rules are no longer followed");
}

/// Wait for something told, or for `wait`, and take it. `None` once the
/// thread has to end: it is stopped, or the engine `rests` and nothing was
/// told since its last look. Whoever tells something after that starts
/// another thread, as the first one was.
fn heard(shared: &Shared, wait: Option<Duration>, rests: bool) -> Option<Told> {
    let mut told = lock(&shared.told);
    let quiet = |told: &mut Told| !told.changed && !told.stop;
    if rests && quiet(&mut told) {
        told.started = false;
        return None;
    }
    let mut told = match wait {
        Some(wait) => {
            shared
                .wake
                .wait_timeout_while(told, wait, quiet)
                .unwrap_or_else(PoisonError::into_inner)
                .0
        }
        None => shared
            .wake
            .wait_while(told, quiet)
            .unwrap_or_else(PoisonError::into_inner),
    };
    if told.stop {
        return None;
    }
    let taken = Told {
        outputs: told.outputs,
        programs: told.programs.clone(),
        started: true,
        ..Told::default()
    };
    // What it knows of the programs and the outputs stays.
    let outputs = taken.outputs;
    let programs = taken.programs.clone();
    let heard = std::mem::replace(&mut *told, taken);
    Some(Told {
        outputs,
        programs,
        ..heard
    })
}

/// Look, and again while the rules do something. Returns how long to wait
/// for the next look, `None` for ever.
fn look(shared: &Arc<Shared>, engine: &mut Engine, needs: &Needs, told: Told) -> Option<Duration> {
    for (run, result) in told.done {
        engine.done(run, result);
    }
    let mut events: Vec<Event> = told.events.into();
    let mut by_hand = told.by_hand;
    for _ in 0..LOOKS_IN_A_ROW {
        let facts = Facts {
            project: shared.parts.world.look(needs),
            outputs: told.outputs,
            programs: told.programs.clone(),
        };
        for rule in by_hand.drain(..) {
            engine.run_by_hand(rule, &facts.project);
        }
        let next = engine.step(
            &facts,
            &events,
            shared.parts.actions.as_ref(),
            &mut |run, command| do_slowly(shared, run, command),
        );
        events.clear();
        let now = facts.project.now;
        let until = match next {
            Next::Now => continue,
            Next::At(at) => Some(at.saturating_sub(now)),
            Next::WhenChanged => None,
        };
        let sounds = (!needs.sounds.is_empty()).then_some(LEVELS_EVERY);
        // The next minute, when a rule reads the clock.
        let minute = needs.clock.then(|| {
            let left = 60_u8.saturating_sub(facts.project.moment.second).max(1);
            Duration::from_secs(u64::from(left))
        });
        return [until, sounds, minute].into_iter().flatten().min();
    }
    Some(Duration::ZERO)
}

/// Do `command` on a thread of its own and tell how it went. Returns
/// whether it could be.
fn do_slowly(shared: &Arc<Shared>, run: u64, command: Command) -> bool {
    if shared.slow.fetch_add(1, Ordering::AcqRel) >= MOST_SLOW {
        shared.slow.fetch_sub(1, Ordering::AcqRel);
        return false;
    }
    let doing = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("openrecord-automation-step".to_owned())
        .spawn(move || {
            let result = doing.parts.actions.perform(&command);
            doing.slow.fetch_sub(1, Ordering::AcqRel);
            doing.tell(|told| told.done.push((run, result)));
        });
    if let Err(error) = &spawned {
        shared.slow.fetch_sub(1, Ordering::AcqRel);
        warn!(%error, "no thread for a step of a rule");
    }
    spawned.is_ok()
}
