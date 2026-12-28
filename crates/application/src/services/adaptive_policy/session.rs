//! The adaptive policy in the running app (ADR-0220, ADR-0266).
//!
//! [`AdaptiveService`] owns the policy for the whole session: it reads the
//! saved preferences once, takes one reading of the load at each
//! [`AdaptiveService::read_once`], applies the steps through the stream's
//! rate control and an [`AdaptiveBoard`], and keeps the user's changes
//! from Settings. The board is where the interface picks the steps up:
//! the preview level to draw at and the steps to announce, both read
//! from the UI thread without waiting on the policy.
//!
//! While the policy is off and has nothing lowered, a reading does
//! nothing at all: no monitor is made or sampled, no output is asked
//! anything, nothing is announced. The resource monitor is made at the
//! first reading the policy needs, and dropped when the user turns the
//! policy off, so a session that never turns it on never samples the
//! system for it.
//!
//! [`AdaptiveService::start`] takes a reading every
//! [`READING_PERIOD`] on a thread of its own until the returned
//! [`AdaptiveLoop`] is dropped.

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use thiserror::Error;
use tracing::{error, warn};

use super::{
    AdaptiveAnnouncer, AdaptiveChange, AdaptivePolicy, AdaptiveRunner, AdaptiveThresholds,
    LoadReading, OutputsNow, PreviewLevel, PreviewLoadControl, StreamRateControl,
};
use crate::ports::preferences::{AdaptivePolicyPreferences, PreferencesStore};
use crate::ports::resources::{MediaMeters, MediaSnapshot, OutputMeters, ResourceMonitor};
use crate::ports::streaming::StreamStatusPort;

/// How often the running app reads the load: the policy's counts of
/// readings in a row are tuned for about one a second (ADR-0220).
pub const READING_PERIOD: Duration = Duration::from_secs(1);

/// The most steps the board keeps for the interface; older ones go.
const MAX_WAITING: usize = 32;

/// What runs now, as the policy needs it. Its calls never wait on a start
/// or a stop.
pub trait RunningOutputs: Send + Sync {
    /// Which outputs run now: whether a preview is drawn, a stream runs,
    /// a recording shares the stream's encoder.
    fn now(&self) -> OutputsNow;

    /// Frames the program lost since the running outputs started, when
    /// they are counted.
    fn frames_lost(&self) -> Option<u64> {
        None
    }
}

/// Makes the policy's own resource monitor, at the first reading that
/// needs one: its percentages cover the time since its previous sample,
/// so it is never shared with another sampler.
pub type MonitorFactory = Box<dyn Fn() -> Arc<dyn ResourceMonitor> + Send + Sync>;

/// Where the policy reads the load from.
pub struct AdaptiveSources {
    /// Makes the resource monitor (ADR-0015).
    pub monitor: MonitorFactory,
    /// The outputs' meters: the encoder's load and the frames the
    /// pipeline lost (ADR-0162).
    pub meters: Arc<dyn OutputMeters>,
    /// The media figures: the frames lost by stage (ADR-0240).
    pub media: Arc<dyn MediaMeters>,
    /// The stream destinations' statuses, read only while a stream runs.
    pub streams: Arc<dyn StreamStatusPort>,
    /// What runs now.
    pub outputs: Arc<dyn RunningOutputs>,
}

impl std::fmt::Debug for AdaptiveSources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdaptiveSources").finish_non_exhaustive()
    }
}

/// Where the interface picks the policy's steps up: the level the preview
/// is drawn at, and the steps not announced yet. Never waits on the
/// policy.
#[derive(Debug, Default)]
pub struct AdaptiveBoard {
    level: AtomicU8,
    waiting: Mutex<VecDeque<AdaptiveChange>>,
}

impl AdaptiveBoard {
    /// The level the preview is drawn at now.
    #[must_use]
    pub fn preview_level(&self) -> PreviewLevel {
        match self.level.load(Ordering::Acquire) {
            0 => PreviewLevel::Full,
            1 => PreviewLevel::Reduced,
            _ => PreviewLevel::Lowest,
        }
    }

    /// The steps taken since the last call, oldest first.
    pub fn take(&self) -> Vec<AdaptiveChange> {
        lock(&self.waiting).drain(..).collect()
    }
}

impl PreviewLoadControl for AdaptiveBoard {
    fn set_preview_level(&self, level: PreviewLevel) {
        let value = match level {
            PreviewLevel::Full => 0,
            PreviewLevel::Reduced => 1,
            PreviewLevel::Lowest => 2,
        };
        self.level.store(value, Ordering::Release);
    }
}

impl AdaptiveAnnouncer for AdaptiveBoard {
    fn announce(&self, change: &AdaptiveChange) {
        let mut waiting = lock(&self.waiting);
        // Bounded: an interface that never reads keeps the newest.
        if waiting.len() >= MAX_WAITING {
            waiting.pop_front();
        }
        waiting.push_back(*change);
    }
}

/// Why a change of the preferences was not kept.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AdaptiveSettingsError {
    /// The floor is out of bounds: nothing changed.
    #[error("The lowest stream bitrate must be from 25 to 100 %.")]
    Invalid,
    /// The change is in force for this session but was not saved.
    #[error("{0}")]
    NotSaved(String),
}

/// The policy's state between readings.
struct State {
    runner: AdaptiveRunner,
    /// Made at the first reading that needs it; dropped when the policy
    /// is turned off.
    monitor: Option<Arc<dyn ResourceMonitor>>,
}

/// The adaptive policy of the running app. See the module documentation.
pub struct AdaptiveService {
    store: Arc<dyn PreferencesStore>,
    sources: AdaptiveSources,
    board: Arc<AdaptiveBoard>,
    /// The preferences in force, apart from the state: a reading holds
    /// that one while the encoder switches its rate, and the interface
    /// draws the preferences meanwhile.
    in_force: Mutex<AdaptivePolicyPreferences>,
    state: Mutex<State>,
}

impl std::fmt::Debug for AdaptiveService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdaptiveService")
            .field("preferences", &self.preferences())
            .finish_non_exhaustive()
    }
}

impl AdaptiveService {
    /// The policy under the preferences `store` keeps, off when it keeps
    /// none or cannot read them, reading the load from `sources` and
    /// sending the stream at its share through `stream`. Makes nothing
    /// and samples nothing.
    #[must_use]
    pub fn new(
        store: Arc<dyn PreferencesStore>,
        sources: AdaptiveSources,
        stream: Arc<dyn StreamRateControl>,
    ) -> Self {
        let saved = store.adaptive_policy().unwrap_or_else(|error| {
            warn!(%error, "the adaptive policy's settings could not be read: it stays off");
            None
        });
        let board = Arc::new(AdaptiveBoard::default());
        let policy = AdaptivePolicy::new(saved.unwrap_or_default(), AdaptiveThresholds::DEFAULT);
        let in_force = Mutex::new(policy.preferences());
        let runner = AdaptiveRunner::new(
            policy,
            Arc::clone(&board) as Arc<dyn PreviewLoadControl>,
            stream,
            Arc::clone(&board) as Arc<dyn AdaptiveAnnouncer>,
        );
        Self {
            store,
            sources,
            board,
            in_force,
            state: Mutex::new(State {
                runner,
                monitor: None,
            }),
        }
    }

    /// The preferences in force. Never waits on a reading or on a change
    /// in progress, so the interface can draw them.
    #[must_use]
    pub fn preferences(&self) -> AdaptivePolicyPreferences {
        *lock(&self.in_force)
    }

    /// The board the interface reads.
    #[must_use]
    pub fn board(&self) -> &Arc<AdaptiveBoard> {
        &self.board
    }

    /// Put `preferences` in force and save them. Turned off, everything
    /// the policy lowered goes back at once and its monitor is dropped.
    /// May block while the encoder switches its rate: call it off the UI
    /// thread. Returns the steps that change made, each announced.
    ///
    /// # Errors
    ///
    /// [`AdaptiveSettingsError::Invalid`] for a floor out of bounds,
    /// which changes nothing; [`AdaptiveSettingsError::NotSaved`] when the
    /// store did not keep them, in force for this session all the same.
    pub fn set_preferences(
        &self,
        preferences: AdaptivePolicyPreferences,
    ) -> Result<Vec<AdaptiveChange>, AdaptiveSettingsError> {
        if !preferences.is_valid() {
            return Err(AdaptiveSettingsError::Invalid);
        }
        let changes = {
            let mut state = lock(&self.state);
            let now = self.sources.outputs.now();
            let changes = state.runner.set_preferences(preferences, now);
            *lock(&self.in_force) = state.runner.policy().preferences();
            if !preferences.enabled {
                state.monitor = None;
            }
            changes
        };
        self.store
            .save_adaptive_policy(preferences)
            .map_err(|error| AdaptiveSettingsError::NotSaved(error.to_string()))?;
        Ok(changes)
    }

    /// Take one reading of the load and apply what the policy decides.
    /// Does nothing at all while the policy is off with nothing lowered.
    /// May block while the encoder switches its rate: call it off the UI
    /// thread. Returns the steps taken, each announced.
    pub fn read_once(&self) -> Vec<AdaptiveChange> {
        let mut state = lock(&self.state);
        let policy = state.runner.policy();
        let idle = !policy.preferences().enabled
            && policy.preview_level() == PreviewLevel::Full
            && policy.stream_percent() == 100;
        if idle {
            return Vec::new();
        }
        let now = self.sources.outputs.now();
        let monitor = Arc::clone(
            state
                .monitor
                .get_or_insert_with(|| (self.sources.monitor)()),
        );
        let reading = self.reading(&*monitor, now);
        state.runner.observe(&reading, now)
    }

    /// The reading of the sources while `now` runs. The frames lost are
    /// the pipeline's as its meters count them, else the running
    /// outputs', else the media figures' (capture, canvas and encoder),
    /// once those measured anything.
    fn reading(&self, monitor: &dyn ResourceMonitor, now: OutputsNow) -> LoadReading {
        let streams = if now.streaming {
            self.sources.streams.statuses()
        } else {
            Vec::new()
        };
        let mut reading =
            LoadReading::from_samples(&monitor.sample(), &self.sources.meters.sample(), &streams);
        if reading.frames_lost.is_none() {
            reading.frames_lost = self
                .sources
                .outputs
                .frames_lost()
                .or_else(|| media_lost(&self.sources.media.sample()));
        }
        reading
    }

    /// Take a reading every `period` on a thread of its own, the first
    /// one `period` from now, until the returned loop is dropped.
    ///
    /// # Errors
    ///
    /// When the thread could not be started.
    pub fn start(self: &Arc<Self>, period: Duration) -> std::io::Result<AdaptiveLoop> {
        let (stop, stopped) = mpsc::channel::<()>();
        let service = Arc::clone(self);
        let thread = std::thread::Builder::new()
            .name("openrecord-adaptive-policy".into())
            .spawn(move || {
                // A stop, or the loop dropped, ends it.
                while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(period) {
                    service.read_once();
                }
            })?;
        Ok(AdaptiveLoop {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

/// The frames the media figures count as lost before the network, once
/// they measured anything; `None` before, so a build that measures nothing
/// is no evidence.
fn media_lost(media: &MediaSnapshot) -> Option<u64> {
    let drops = media.drops;
    let lost = drops
        .capture
        .saturating_add(drops.canvas)
        .saturating_add(drops.encoder);
    let measured = lost > 0 || media.frame_time.count > 0 || media.encode.count > 0;
    measured.then_some(lost)
}

/// The thread of [`AdaptiveService::start`]; dropping it stops the
/// thread and waits for the reading in progress, which can wait on a
/// start or a stop of the outputs.
#[derive(Debug)]
pub struct AdaptiveLoop {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl AdaptiveLoop {
    /// Tell the thread to take no more readings, without waiting for the
    /// one in progress: dropping the loop waits for it.
    pub fn ask_stop(&mut self) {
        // The thread ends when its sender is gone.
        self.stop = None;
    }
}

impl Drop for AdaptiveLoop {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                error!("the adaptive policy's thread panicked");
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
