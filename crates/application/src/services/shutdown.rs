//! Graceful shutdown in a fixed order, within one time budget
//! (ADR-0219).
//!
//! [`GracefulShutdown`] runs the steps the composition root gives it in
//! the order of their [`ShutdownPhase`], then in the order they were
//! added within a phase:
//!
//! 1. [`ShutdownPhase::StopOutputs`]: streams, the virtual camera and
//!    recordings stop taking frames.
//! 2. [`ShutdownPhase::FinishFiles`]: files being written are finished
//!    (trailers, remuxes cancelled or completed).
//! 3. [`ShutdownPhase::FlushJournals`]: recovery journals and unsaved
//!    settings (scenes) reach the disk.
//! 4. [`ShutdownPhase::ReleaseDevices`]: the audio engine, capture and
//!    other devices are let go.
//!
//! Each step has a limit of its own, and the whole shutdown has one
//! budget. A step runs on a thread of its own and is passed the smaller
//! of its limit and the time left in the budget, less a margin
//! ([`STEP_MARGIN`]), as the longest it should wait; the service waits for it that smaller time
//! at most. A step that does not return by then is reported
//! [`StepOutcome::TimedOut`] and left running (a thread cannot be stopped
//! from outside); a step that fails or panics is reported too. In every
//! case the next steps still run, so a stream that hangs past its limit
//! does not keep a recording from being stopped or the devices from being
//! released. Steps reached once the budget is spent are reported
//! [`StepOutcome::Skipped`] and not started: the process is about to end,
//! and the operating system releases what they held.

use std::fmt;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tracing::{info, warn};

/// What is cut from the time a step is told it has, so that a step that
/// waits its whole allowance still returns, and says why it gave up,
/// before the service stops waiting for it and starts the next step beside
/// it: a third of a wait shorter than three seconds. A machine that is
/// shutting down may take well over a tenth of a second to run a thread
/// that was woken; next to the app's limit of a minute, a second costs
/// nothing. A design choice, not a measured figure.
pub const STEP_MARGIN: Duration = Duration::from_secs(1);

/// The margin cut from a wait of `wait`.
fn margin_of(wait: Duration) -> Duration {
    STEP_MARGIN.min(wait / 3)
}

/// When a step runs, in shutdown order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShutdownPhase {
    /// Streams, the virtual camera and recordings stop.
    StopOutputs,
    /// Files being written are finished.
    FinishFiles,
    /// Recovery journals and unsaved settings are written.
    FlushJournals,
    /// Devices are released.
    ReleaseDevices,
}

/// How a step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome {
    /// It did what it had to.
    Done,
    /// It returned a failure.
    Failed(String),
    /// It panicked.
    Panicked,
    /// It did not return within its limit or the budget; it may still be
    /// running.
    TimedOut,
    /// The budget was spent before it started; it never ran.
    Skipped,
}

/// One step of a [`ShutdownReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepReport {
    /// The step's name, as it was added.
    pub name: &'static str,
    /// Its phase.
    pub phase: ShutdownPhase,
    /// How it ended.
    pub outcome: StepOutcome,
    /// How long the service waited for it.
    pub waited: Duration,
}

/// What [`GracefulShutdown::run`] did, step by step, in the order the
/// steps ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShutdownReport {
    /// Every step, in the order it ran or was skipped.
    pub steps: Vec<StepReport>,
}

impl ShutdownReport {
    /// Whether every step was done.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.steps
            .iter()
            .all(|step| step.outcome == StepOutcome::Done)
    }

    /// The outcome of the step called `name`, if there is one.
    #[must_use]
    pub fn outcome(&self, name: &str) -> Option<&StepOutcome> {
        self.steps
            .iter()
            .find(|step| step.name == name)
            .map(|step| &step.outcome)
    }
}

/// A step's work: given the longest it should wait, it says whether it
/// did what it had to.
type StepWork = Box<dyn FnOnce(Duration) -> Result<(), String> + Send + 'static>;

struct Step {
    phase: ShutdownPhase,
    name: &'static str,
    limit: Duration,
    work: StepWork,
}

/// The shutdown steps of a run and their budget.
pub struct GracefulShutdown {
    budget: Duration,
    steps: Vec<Step>,
}

impl fmt::Debug for GracefulShutdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GracefulShutdown")
            .field("budget", &self.budget)
            .field(
                "steps",
                &self
                    .steps
                    .iter()
                    .map(|step| (step.phase, step.name, step.limit))
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl GracefulShutdown {
    /// No steps yet, all to be done within `budget`.
    #[must_use]
    pub fn new(budget: Duration) -> Self {
        Self {
            budget,
            steps: Vec::new(),
        }
    }

    /// Add the step `name` to `phase`, waited for `limit` at most. `work`
    /// is passed the longest it should wait and returns whether it did
    /// what it had to.
    #[must_use]
    pub fn step(
        mut self,
        phase: ShutdownPhase,
        name: &'static str,
        limit: Duration,
        work: impl FnOnce(Duration) -> Result<(), String> + Send + 'static,
    ) -> Self {
        self.steps.push(Step {
            phase,
            name,
            limit,
            work: Box::new(work),
        });
        self
    }

    /// Run every step in phase order within the budget, and say how each
    /// ended.
    #[must_use]
    pub fn run(self) -> ShutdownReport {
        let deadline = Instant::now() + self.budget;
        let mut steps = self.steps;
        // Stable: steps of one phase keep the order they were added in.
        steps.sort_by_key(|step| step.phase);
        let mut report = ShutdownReport::default();
        for step in steps {
            let left = deadline.saturating_duration_since(Instant::now());
            let started = Instant::now();
            let outcome = if left.is_zero() {
                StepOutcome::Skipped
            } else {
                let wait = left.min(step.limit);
                run_step(step.name, step.work, wait, margin_of(wait))
            };
            let waited = started.elapsed();
            match &outcome {
                StepOutcome::Done => info!(step = step.name, ?waited, "shutdown step done"),
                StepOutcome::Failed(error) => {
                    warn!(step = step.name, %error, "shutdown step failed");
                }
                StepOutcome::Panicked => warn!(step = step.name, "shutdown step panicked"),
                StepOutcome::TimedOut => {
                    warn!(
                        step = step.name,
                        ?waited,
                        "shutdown step did not finish in time"
                    );
                }
                StepOutcome::Skipped => {
                    warn!(step = step.name, "shutdown step skipped: no time was left");
                }
            }
            report.steps.push(StepReport {
                name: step.name,
                phase: step.phase,
                outcome,
                waited,
            });
        }
        report
    }
}

/// Run `work` on a thread of its own, waiting `wait` at most; it is told
/// `margin` less.
fn run_step(name: &'static str, work: StepWork, wait: Duration, margin: Duration) -> StepOutcome {
    let (done, outcome) = mpsc::sync_channel(1);
    let allowance = wait.saturating_sub(margin);
    let spawned = std::thread::Builder::new()
        .name(format!("shutdown {name}"))
        .spawn(move || {
            let result = work(allowance);
            // The service may have stopped waiting; nobody to tell then.
            let _ = done.send(result);
        });
    if let Err(error) = spawned {
        return StepOutcome::Failed(format!("no thread for the step: {error}"));
    }
    match outcome.recv_timeout(wait) {
        Ok(Ok(())) => StepOutcome::Done,
        Ok(Err(error)) => StepOutcome::Failed(error),
        // The thread ended without sending: the work panicked.
        Err(mpsc::RecvTimeoutError::Disconnected) => StepOutcome::Panicked,
        Err(mpsc::RecvTimeoutError::Timeout) => StepOutcome::TimedOut,
    }
}

#[cfg(test)]
mod tests;
