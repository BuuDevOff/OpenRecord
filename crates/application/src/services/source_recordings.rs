//! The recordings of sources (ADR-0465): several at once, each of its own
//! target, beside the main recording.
//!
//! [`SourceRecordings`] keeps what the user set up and runs each on a
//! [`Recorder`] of its own, made by the composition root at each start from
//! the settings of that moment. Nothing is shared between two of them here:
//! one that fails, fills its disk or loses its encoder says so in its own
//! state, and the others, the main recording and the stream go on.
//!
//! - A start and a stop block: each asked for several is run on a thread of
//!   its own, so that a slow one holds none back.
//! - Those set up to follow the main recording start after it and stop with
//!   it ([`SourceRecordings::followed`]). Its start never waits for them nor
//!   fails with them. They go on while it is paused.
//! - While one runs, a thread reads their states a few times a second, so
//!   that one that ended on its own closes its file though nothing shows it.
//!   Nothing runs otherwise.
//! - At the exit, [`SourceRecordings::end`] stops them all and waits.
//!
//! Logs carry identifiers and counts, never a name nor a folder.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_domain::source_recording::{SourceRecordingId, MAX_SOURCE_RECORDINGS};
use thiserror::Error;
use tracing::{info, warn};

use crate::ports::recorder::{RecordedFile, Recorder, RecorderError, RecorderStatus};
use crate::ports::source_recordings::{
    SavedSourceRecordings, SourceRecording, SourceRecordingStore,
};

mod encoders;
mod folder;
mod follow;
mod notify;
mod rates;
#[cfg(test)]
mod tests;

pub use encoders::{SharedEncoder, SharedEncoders};
pub use folder::{SceneOrNone, SourceFolder};
pub use notify::SourceChanges;
pub use rates::CaptureRates;

/// How often the states are read while one runs.
const WATCH_EVERY: Duration = Duration::from_millis(250);

/// How often a stop at the exit asks again while one starts or stops.
const ASK_AGAIN: Duration = Duration::from_millis(20);

/// Makes what records one source, from its settings of now. It opens
/// nothing: the start does.
pub type MakeRecorder = Arc<dyn Fn(&SourceRecording) -> Arc<dyn Recorder> + Send + Sync>;

/// Why something asked of the recordings of sources was not done.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourceRecordingError {
    /// It was removed.
    #[error("This recording was removed.")]
    Unknown,
    /// It runs: its settings are those it started with.
    #[error("Stop this recording first.")]
    Running,
    /// There are [`MAX_SOURCE_RECORDINGS`] already.
    #[error("There are already {MAX_SOURCE_RECORDINGS} recordings of sources.")]
    TooMany,
    /// Its settings do not go together.
    #[error("These settings do not go together.")]
    Invalid,
    /// The change could not be saved, and was not made.
    #[error("The recordings of sources could not be saved: {0}")]
    NotSaved(String),
    /// Open Record is closing.
    #[error("Open Record is closing.")]
    Closing,
    /// Why it did not start or stop.
    #[error(transparent)]
    Recorder(#[from] RecorderError),
}

/// What one recording of a source does now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceRecordingState {
    /// Nothing.
    Idle {
        /// What it recorded last since Open Record started.
        last: Option<RecordedFile>,
        /// Why it did not start, or ended on its own, in one sentence.
        problem: Option<String>,
    },
    /// It opens its source, its encoder and its file.
    Starting,
    /// It records.
    Recording {
        /// Its file.
        path: PathBuf,
        /// For how long.
        recorded: Duration,
        /// What the user should know of it, in one sentence.
        note: Option<String>,
    },
    /// It finishes its file.
    Stopping,
}

impl SourceRecordingState {
    /// Whether it holds a file.
    #[must_use]
    pub const fn runs(&self) -> bool {
        !matches!(self, Self::Idle { .. })
    }
}

impl From<RecorderStatus> for SourceRecordingState {
    fn from(status: RecorderStatus) -> Self {
        match status {
            RecorderStatus::Unavailable { reason } => Self::Idle {
                last: None,
                problem: Some(reason),
            },
            RecorderStatus::Ready { last, problem, .. } => Self::Idle { last, problem },
            RecorderStatus::Starting => Self::Starting,
            RecorderStatus::Recording {
                path,
                recorded,
                note,
                ..
            } => Self::Recording {
                path,
                recorded,
                note,
            },
            RecorderStatus::Stopping { .. } => Self::Stopping,
        }
    }
}

/// One recording of a source with what it does.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedRecording {
    /// How it is set up.
    pub recording: SourceRecording,
    /// What it does.
    pub state: SourceRecordingState,
}

/// A recording started since Open Record did.
#[derive(Clone)]
struct Run {
    recorder: Arc<dyn Recorder>,
    /// Its start did not return yet.
    starting: bool,
    /// The main recording started it, and stops it.
    by_main: bool,
}

impl Run {
    fn state(&self) -> SourceRecordingState {
        let state = self.recorder.status().into();
        match state {
            SourceRecordingState::Idle { .. } if self.starting => SourceRecordingState::Starting,
            state => state,
        }
    }
}

struct State {
    saved: SavedSourceRecordings,
    runs: HashMap<SourceRecordingId, Run>,
    /// The highest identifier one ran under, never given again.
    ran: Option<u64>,
    /// Those that finished a file when the main recording they follow
    /// started: the watch starts them once it is finished.
    awaited: Vec<SourceRecordingId>,
    /// The watch's thread runs.
    watching: bool,
    /// No start is taken any more.
    closing: bool,
}

/// The recordings of sources; see the module documentation.
pub struct SourceRecordings {
    store: Arc<dyn SourceRecordingStore>,
    make: MakeRecorder,
    state: Mutex<State>,
    /// Told when one starts, for the watch.
    changed: Condvar,
    /// The rates their sources must be captured at.
    rates: CaptureRates,
    /// The main recording.
    main: OnceLock<Arc<dyn Recorder>>,
    /// Who shows them.
    watchers: notify::Watchers,
    /// Told each time one started.
    on_start: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for SourceRecordings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceRecordings")
            .field("kept", &self.lock().saved.recordings.len())
            .finish_non_exhaustive()
    }
}

impl SourceRecordings {
    /// Those `store` keeps, each run on what `make` makes, their rates told
    /// to `rates`. One that cannot be read is as if none was saved.
    #[must_use]
    pub fn new(
        store: Arc<dyn SourceRecordingStore>,
        make: MakeRecorder,
        rates: CaptureRates,
    ) -> Arc<Self> {
        let saved = store.load().unwrap_or_else(|error| {
            warn!(%error, "the recordings of sources could not be read");
            SavedSourceRecordings::default()
        });
        let recordings = Self {
            store,
            make,
            state: Mutex::new(State {
                saved,
                runs: HashMap::new(),
                ran: None,
                awaited: Vec::new(),
                watching: false,
                closing: false,
            }),
            changed: Condvar::new(),
            rates,
            main: OnceLock::new(),
            watchers: notify::Watchers::default(),
            on_start: OnceLock::new(),
        };
        recordings.tell_rates(&recordings.lock(), &[]);
        Arc::new(recordings)
    }

    /// Call `hook` each time one started, on the thread that started it. Set
    /// once.
    pub fn when_started(&self, hook: impl Fn() + Send + Sync + 'static) {
        if self.on_start.set(Box::new(hook)).is_err() {
            warn!("the recordings of sources already tell their starts");
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every one with what it does, in the user's order. Reads no disk.
    #[must_use]
    pub fn list(&self) -> Vec<ListedRecording> {
        let listed: Vec<(SourceRecording, Option<Run>)> = {
            let state = self.lock();
            let run = |recording: &SourceRecording| state.runs.get(&recording.id).cloned();
            let kept = state.saved.recordings.iter();
            kept.map(|kept| (kept.clone(), run(kept))).collect()
        };
        // Read without the lock: a state may start the thread that stops one.
        let state = |run: Option<Run>| {
            run.map_or(
                SourceRecordingState::Idle {
                    last: None,
                    problem: None,
                },
                |run| run.state(),
            )
        };
        listed
            .into_iter()
            .map(|(recording, run)| ListedRecording {
                recording,
                state: state(run),
            })
            .collect()
    }

    /// How they are set up, in the user's order.
    #[must_use]
    pub fn recordings(&self) -> Vec<SourceRecording> {
        self.lock().saved.recordings.clone()
    }

    /// The folders of their own they are, or were, written in: those the
    /// recovery scan reads besides the recordings folder.
    #[must_use]
    pub fn folders(&self) -> Vec<PathBuf> {
        self.lock().saved.folders()
    }

    /// Whether one runs.
    #[must_use]
    pub fn any_runs(&self) -> bool {
        let runs: Vec<Run> = self.lock().runs.values().cloned().collect();
        runs.iter().any(|run| run.state().runs())
    }

    fn run_of(&self, id: SourceRecordingId) -> Option<Run> {
        self.lock().runs.get(&id).cloned()
    }

    fn is_running(&self, id: SourceRecordingId) -> bool {
        self.run_of(id).is_some_and(|run| run.state().runs())
    }

    /// Save what `change` makes of what is kept, then keep it. `idle` must
    /// not run: that is read under the lock a start takes, so that none
    /// comes between the look and the change.
    fn change<T>(
        &self,
        idle: Option<SourceRecordingId>,
        change: impl FnOnce(&mut SavedSourceRecordings) -> Result<T, SourceRecordingError>,
    ) -> Result<T, SourceRecordingError> {
        let mut state = self.lock();
        let runs = |id| state.runs.get(&id).is_some_and(|run| run.state().runs());
        if idle.is_some_and(runs) {
            return Err(SourceRecordingError::Running);
        }
        let mut saved = state.saved.clone();
        let done = change(&mut saved)?;
        if !saved.is_valid() {
            return Err(SourceRecordingError::Invalid);
        }
        self.store
            .save(&saved)
            .map_err(|error| SourceRecordingError::NotSaved(error.to_string()))?;
        state.saved = saved;
        self.tell_rates(&state, &running(&state));
        drop(state);
        self.watchers.tell();
        Ok(done)
    }

    /// Add one, made by `make` with the identifier it gets.
    ///
    /// # Errors
    ///
    /// Why it was not added.
    pub fn add(
        &self,
        make: impl FnOnce(SourceRecordingId) -> SourceRecording,
    ) -> Result<SourceRecordingId, SourceRecordingError> {
        // Not one that ran under it before: its last state is not the new
        // one's.
        let ran = self.lock().ran;
        self.change(None, |saved| {
            if saved.recordings.len() >= MAX_SOURCE_RECORDINGS {
                return Err(SourceRecordingError::TooMany);
            }
            let used = saved.recordings.iter().map(|kept| kept.id.get()).max();
            let id = SourceRecordingId::from_raw(used.max(ran).unwrap_or(0) + 1);
            let recording = make(id);
            if recording.id != id {
                return Err(SourceRecordingError::Invalid);
            }
            saved.recordings.push(recording);
            Ok(id)
        })
    }

    /// Replace the settings of the one `recording` is of, which must not
    /// run.
    ///
    /// # Errors
    ///
    /// Why they stay as they were.
    pub fn update(&self, recording: SourceRecording) -> Result<(), SourceRecordingError> {
        self.change(Some(recording.id), |saved| {
            let at = position(saved, recording.id)?;
            let before = saved.recordings[at].folder.clone();
            if let Some(folder) = before.filter(|folder| recording.folder.as_ref() != Some(folder))
            {
                saved.remember(folder);
            }
            saved.recordings[at] = recording;
            Ok(())
        })
    }

    /// Remove one, which must not run. Its files stay.
    ///
    /// # Errors
    ///
    /// Why it stays.
    pub fn remove(&self, id: SourceRecordingId) -> Result<(), SourceRecordingError> {
        self.change(Some(id), |saved| {
            let removed = saved.recordings.remove(position(saved, id)?);
            if let Some(folder) = removed.folder {
                saved.remember(folder);
            }
            Ok(())
        })?;
        // Without its row nothing starts it again: what it last did goes.
        let mut state = self.lock();
        if !state.runs.get(&id).is_some_and(|run| run.state().runs()) {
            state.runs.remove(&id);
        }
        Ok(())
    }

    /// Start one with its settings of now. Blocks while its source and its
    /// encoder open. What runs goes on whatever comes of it.
    ///
    /// # Errors
    ///
    /// Why it did not start; [`Self::list`] says it too.
    pub fn start(self: &Arc<Self>, id: SourceRecordingId) -> Result<PathBuf, SourceRecordingError> {
        self.start_for(id, false)
    }

    fn start_for(
        self: &Arc<Self>,
        id: SourceRecordingId,
        by_main: bool,
    ) -> Result<PathBuf, SourceRecordingError> {
        let recorder = {
            let mut state = self.lock();
            if state.closing {
                return Err(SourceRecordingError::Closing);
            }
            let at = position(&state.saved, id)?;
            if state.runs.get(&id).is_some_and(|run| run.state().runs()) {
                return Err(RecorderError::Busy.into());
            }
            let recorder = (self.make)(&state.saved.recordings[at]);
            let run = Run {
                recorder: Arc::clone(&recorder),
                starting: true,
                by_main,
            };
            state.runs.insert(id, run);
            state.ran = state.ran.max(Some(id.get()));
            // Before its source opens, so that it opens at its rate.
            self.tell_rates(&state, &running(&state));
            recorder
        };
        self.watchers.tell();
        let started = recorder.start();
        {
            let mut state = self.lock();
            if let Some(run) = state.runs.get_mut(&id) {
                run.starting = false;
            }
            self.tell_rates(&state, &running(&state));
        }
        self.watchers.tell();
        match started {
            Ok(path) => {
                info!(recording = id.get(), "a recording of a source started");
                self.watch();
                if let Some(hook) = self.on_start.get() {
                    hook();
                }
                Ok(path)
            }
            Err(error) => {
                warn!(
                    recording = id.get(),
                    "a recording of a source did not start"
                );
                Err(error.into())
            }
        }
    }

    /// Stop one and finish its file. Blocks meanwhile.
    ///
    /// # Errors
    ///
    /// Why it did not stop.
    pub fn stop(&self, id: SourceRecordingId) -> Result<RecordedFile, SourceRecordingError> {
        let run = self.run_of(id).ok_or(RecorderError::NotRecording)?;
        let stopped = run.recorder.stop();
        self.watchers.tell();
        Ok(stopped?)
    }

    /// Start one that does not run, or stop it, as its shortcut does.
    ///
    /// # Errors
    ///
    /// Why nothing changed.
    pub fn toggle(self: &Arc<Self>, id: SourceRecordingId) -> Result<(), SourceRecordingError> {
        if self.is_running(id) {
            self.stop(id).map(drop)
        } else {
            self.start(id).map(drop)
        }
    }

    /// Start every one that does not run, each on a thread of its own.
    /// Returns at once: [`Self::list`] says what comes of each.
    pub fn start_all(self: &Arc<Self>) {
        for recording in self.recordings() {
            if !self.is_running(recording.id) {
                self.start_apart(recording.id, false);
            }
        }
    }

    /// Stop every one that runs, each on a thread of its own. Returns at
    /// once.
    pub fn stop_all(&self) {
        let runs: Vec<Run> = self.lock().runs.values().cloned().collect();
        for run in runs {
            stop_apart(&run.recorder);
        }
    }

    fn start_apart(self: &Arc<Self>, id: SourceRecordingId, by_main: bool) {
        let recordings = Arc::clone(self);
        let started = thread::Builder::new()
            .name("openrecord-source-start".to_owned())
            .spawn(move || {
                // Said in its state.
                let _ = recordings.start_for(id, by_main);
            });
        if let Err(error) = started {
            warn!(%error, "no thread to start a recording of a source");
        }
    }

    /// Take no start any more, stop those that run and wait until their files
    /// are finished, for `limit` at most. Whether they all are.
    pub fn end(&self, limit: Duration) -> bool {
        self.lock().closing = true;
        let deadline = Instant::now() + limit;
        let mut asked = Vec::new();
        loop {
            let runs: Vec<(SourceRecordingId, Run)> = {
                let state = self.lock();
                state
                    .runs
                    .iter()
                    .map(|(id, run)| (*id, run.clone()))
                    .collect()
            };
            let mut left = 0;
            for (id, run) in runs {
                match run.state() {
                    SourceRecordingState::Idle { .. } => {}
                    SourceRecordingState::Recording { .. } if !asked.contains(&id) => {
                        asked.push(id);
                        left += 1;
                        stop_apart(&run.recorder);
                    }
                    _ => left += 1,
                }
            }
            if left == 0 {
                return true;
            }
            if Instant::now() >= deadline {
                warn!(left, "recordings of sources did not finish in time");
                return false;
            }
            thread::sleep(ASK_AGAIN);
        }
    }

    /// Say the rates captures must have: those of what follows the main
    /// recording, whose sources it may open first, and of `running`.
    fn tell_rates(&self, state: &State, running: &[SourceRecordingId]) {
        let wanted = state
            .saved
            .recordings
            .iter()
            .filter(|kept| kept.with_main || running.contains(&kept.id))
            .map(|kept| kept.video.frame_rate);
        self.rates.set(wanted.collect());
    }

    /// Read the states on a thread of its own until none runs and none is
    /// awaited.
    fn watch(self: &Arc<Self>) {
        let mut state = self.lock();
        if state.watching {
            self.changed.notify_all();
            return;
        }
        let recordings = Arc::clone(self);
        let thread = thread::Builder::new()
            .name("openrecord-source-watch".to_owned())
            .spawn(move || recordings.watch_until_none_runs());
        match thread {
            Ok(_) => state.watching = true,
            Err(error) => warn!(%error, "the recordings of sources are not watched"),
        }
    }

    /// Those awaited whose file is finished, to start now, while the main
    /// recording still records. One whose main recording ended, that
    /// follows it no more, or that was started meanwhile is awaited no
    /// longer.
    ///
    /// `main_ended` was read when those of `known` were awaited. One
    /// awaited since is there because the main recording started after
    /// that reading, which says nothing of it: it stays awaited, and is
    /// looked at with the next reading. Given up on the old one, it never
    /// started again.
    fn awaited_now(
        state: &mut State,
        main_ended: bool,
        known: &[SourceRecordingId],
    ) -> Vec<SourceRecordingId> {
        let mut now = Vec::new();
        for id in std::mem::take(&mut state.awaited) {
            if !known.contains(&id) {
                state.awaited.push(id);
                continue;
            }
            let kept = state.saved.recordings.iter().find(|kept| kept.id == id);
            if main_ended || state.closing || !kept.is_some_and(|kept| kept.with_main) {
                continue;
            }
            match state.runs.get(&id).map(Run::state) {
                Some(SourceRecordingState::Stopping) => state.awaited.push(id),
                Some(state) if state.runs() => {}
                _ => now.push(id),
            }
        }
        now
    }

    fn watch_until_none_runs(self: &Arc<Self>) {
        let mut asked = Vec::new();
        let mut told = Vec::new();
        loop {
            let (runs, awaited): (Vec<(SourceRecordingId, Run)>, Vec<SourceRecordingId>) = {
                let state = self.lock();
                let runs = state.runs.iter();
                (
                    runs.map(|(id, run)| (*id, run.clone())).collect(),
                    state.awaited.clone(),
                )
            };
            // Read without the lock, which the main recording's own state
            // may need; after the awaited were listed, so that it holds
            // for each of them.
            let main_ended = self.main_ended();
            asked.retain(|asked| {
                runs.iter()
                    .any(|(_, run)| Arc::ptr_eq(&run.recorder, asked))
            });
            for (_, run) in &runs {
                // Read even when nothing is done with it: a recording that
                // ended on its own is stopped by this.
                let records = matches!(run.state(), SourceRecordingState::Recording { .. });
                let known = asked.iter().any(|asked| Arc::ptr_eq(asked, &run.recorder));
                if records && run.by_main && main_ended && !known {
                    asked.push(Arc::clone(&run.recorder));
                    stop_apart(&run.recorder);
                }
            }
            let mut state = self.lock();
            let starts = Self::awaited_now(&mut state, main_ended, &awaited);
            for id in &starts {
                self.start_apart(*id, true);
            }
            let mut left = running(&state);
            left.sort_unstable();
            self.tell_rates(&state, &left);
            if told != left || left.is_empty() {
                told.clone_from(&left);
                self.watchers.tell();
            }
            if left.is_empty() && state.awaited.is_empty() && starts.is_empty() {
                state.watching = false;
                return;
            }
            // One awaited while this round ran is looked at now, not
            // after a wait nobody ends.
            if state.awaited.iter().any(|id| !awaited.contains(id)) {
                continue;
            }
            let _ = self
                .changed
                .wait_timeout(state, WATCH_EVERY)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Those that run in `state`.
fn running(state: &State) -> Vec<SourceRecordingId> {
    let runs = state.runs.iter();
    runs.filter(|(_, run)| run.state().runs())
        .map(|(id, _)| *id)
        .collect()
}

fn position(
    saved: &SavedSourceRecordings,
    id: SourceRecordingId,
) -> Result<usize, SourceRecordingError> {
    saved
        .recordings
        .iter()
        .position(|kept| kept.id == id)
        .ok_or(SourceRecordingError::Unknown)
}

/// Stop `recorder` on a thread of its own; here when there is none.
fn stop_apart(recorder: &Arc<dyn Recorder>) {
    let theirs = Arc::clone(recorder);
    let stopped = thread::Builder::new()
        .name("openrecord-source-stop".to_owned())
        .spawn(move || {
            // Said in its state.
            let _ = theirs.stop();
        });
    if let Err(error) = stopped {
        warn!(%error, "no thread to stop a recording of a source");
        let _ = recorder.stop();
    }
}
