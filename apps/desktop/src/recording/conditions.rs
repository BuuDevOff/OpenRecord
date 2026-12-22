//! The routing conditions the audio engine follows (ADR-0200): whether a
//! recording runs and whether the program is live. A conditional node of
//! the routing opens or closes with them.
//!
//! They are read from the statuses of the Record and Go Live controls,
//! not from their buttons: a recording the space watch stops, or a stream
//! whose every destination failed, turns its condition off too. A thread
//! of its own reads both statuses every [`CONDITIONS_POLL`] and tells the
//! engine what changed. An engine that starts (or starts again) after the
//! thread is told both conditions, as every condition starts false.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use openrecord_application::ports::audio_engine::{AudioEnginePort, RoutingCondition};
use openrecord_application::ports::live::{GoLive, LiveStatus};
use openrecord_application::ports::recorder::{Recorder, RecorderStatus};
use tracing::warn;

/// How often the statuses are read: a conditional route opens at most
/// this late after a recording or a stream starts.
pub const CONDITIONS_POLL: Duration = Duration::from_millis(100);

/// The running engine, or `None` while it starts, when there is none or
/// once it stopped. Must not block.
pub type EngineOf = Box<dyn Fn() -> Option<Arc<dyn AudioEnginePort>> + Send>;

/// Whether `status` is a recording running: recording, paused or still
/// closing its file.
#[must_use]
pub fn recording_runs(status: &RecorderStatus) -> bool {
    matches!(
        status,
        RecorderStatus::Recording { .. } | RecorderStatus::Stopping { .. }
    )
}

/// Whether `status` is the program live: streaming, or still sending
/// what is queued.
#[must_use]
pub fn live_runs(status: &LiveStatus) -> bool {
    matches!(status, LiveStatus::Live { .. } | LiveStatus::Stopping)
}

/// What the engine was last told.
#[derive(Default)]
pub struct Conditions {
    /// The engine told, to notice one started since.
    engine: Option<Arc<dyn AudioEnginePort>>,
    /// The value each condition of [`RoutingCondition::ALL`] was given.
    sent: [bool; RoutingCondition::ALL.len()],
}

impl Conditions {
    /// Tell `engine` the conditions that changed since the last step, or
    /// both when it is not the engine told last.
    pub fn step(&mut self, engine: Option<Arc<dyn AudioEnginePort>>, recording: bool, live: bool) {
        let Some(engine) = engine else {
            self.engine = None;
            return;
        };
        let fresh = !self
            .engine
            .as_ref()
            .is_some_and(|told| std::ptr::addr_eq(Arc::as_ptr(told), Arc::as_ptr(&engine)));
        for (condition, now) in [
            (RoutingCondition::Recording, recording),
            (RoutingCondition::Live, live),
        ] {
            let sent = &mut self.sent[condition.index()];
            if fresh || *sent != now {
                engine.set_condition(condition, now);
                *sent = now;
            }
        }
        self.engine = Some(engine);
    }
}

/// The thread of [`follow_conditions`]; dropping it stops the thread and
/// waits for it.
pub struct ConditionWatch {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ConditionWatch {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                warn!("the routing conditions' thread panicked");
            }
        }
    }
}

/// Tell the engine `engine` gives whether `recorder` records and whether
/// `live` streams, read every `every` on a thread of its own, until the
/// returned watch is dropped. When the thread cannot start, a warning is
/// logged and the conditions stay off.
#[must_use]
pub fn follow_conditions(
    recorder: Arc<dyn Recorder>,
    live: Arc<dyn GoLive>,
    engine: EngineOf,
    every: Duration,
) -> ConditionWatch {
    let (stop, stopped) = mpsc::channel::<()>();
    let spawned = std::thread::Builder::new()
        .name("routing-conditions".into())
        .spawn(move || {
            let mut conditions = Conditions::default();
            loop {
                conditions.step(
                    engine(),
                    recording_runs(&recorder.status()),
                    live_runs(&live.status()),
                );
                match stopped.recv_timeout(every) {
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    match spawned {
        Ok(thread) => ConditionWatch {
            stop: Some(stop),
            thread: Some(thread),
        },
        Err(error) => {
            warn!(%error, "the routing conditions' thread could not start; they stay off");
            ConditionWatch {
                stop: None,
                thread: None,
            }
        }
    }
}

#[cfg(test)]
#[path = "conditions_tests.rs"]
mod tests;
