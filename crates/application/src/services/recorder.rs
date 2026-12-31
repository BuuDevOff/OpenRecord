//! The recorder use case behind the Record control (ADR-0027).
//!
//! [`RecorderService`] keeps one recording at a time through
//! `Ready → Starting → Recording → Stopping → Ready`, names each file with
//! the folder's pattern (by default after the local time it starts,
//! `Open Record 2026-12-13 14-05-09.mp4`, then ` (2)`, ` (3)` … when that
//! name is taken; `TASK.md` 8.1f) with the extension of the container the
//! folder chose (ADR-0123), and leaves the pipeline to the composition
//! root's [`RecordingLauncher`], asked for that container. The lock is never held while
//! the launcher opens or drains a pipeline, nor while the recording pauses
//! or resumes, which waits for a stream joining it, so the status stays
//! readable during all of them.
//!
//! A recording that ends on its own, on a full disk or a failed encoder
//! ([`LaunchedRecording::ended`]), is stopped as soon as the status sees
//! it, on a thread of its own, so that the status reads `Stopping` and
//! then `Ready` with the kept file and why it stopped, without the user
//! pressing Stop (TASK.md 7.7). [`RecorderService::with_ended_hook`] is
//! told then, so that a user away from the window learns of it. A stop
//! asked for, by the user, the disk space watch or the exit, tells it
//! nothing.
//!
//! What a start records comes from the folder too (TASK.md 8.1f,
//! ADR-0191): the canvases, one file each, launched one after the other
//! with [`RecordingLauncher::launch_selected`] and driven as one
//! recording, and the audio tracks each file holds. `{canvas}` is each
//! file's canvas name and `{scene}` the scene on air at the start
//! ([`RecorderService::with_scene`]); when several canvases are recorded
//! and the pattern does not name the canvas, each name ends with it. The
//! first canvas must start for the recording to start; a later one that
//! cannot is left out and the recording says why in its note.
//!
//! Logs carry counts and outcomes, never a file name, a folder, a canvas
//! or a scene name: they hold user content (the folder holds the account
//! name).

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use openrecord_domain::naming::{FileNameTemplate, NameFields};
use tracing::{error, info, warn};

use crate::ports::recorder::{
    LaunchError, LaunchedRecording, LocalTime, RecordedFile, Recorder, RecorderError,
    RecorderStatus, RecordingChoice, RecordingContainer, RecordingFolder, RecordingLauncher,
    SceneOnAir, SplitRequest,
};
use crate::services::program_output::PIPELINE_FAILED;
use crate::services::recording::SplitLimits;

mod canvases;

/// Called once a recording that ended on its own is stopped and its file
/// closed, with the sentence that says why it ended
/// ([`LaunchedRecording::ended`]).
pub type EndedHook = Arc<dyn Fn(&str) + Send + Sync>;

/// The highest number tried after a taken name (` (2)` up to this) with
/// the default pattern; other patterns may try more
/// ([`FileNameTemplate::max_attempts`]).
pub const NAME_ATTEMPTS: u32 = openrecord_domain::naming::TIMED_ATTEMPTS;

/// The extension of a recording in the default container.
const EXTENSION: &str = RecordingContainer::FragmentedMp4.extension();

/// What the status says after a recording that did not finish cleanly.
pub const INCOMPLETE: &str = "The recording ended with an error; the file was kept.";

/// What the status says after a recording stopped before its first picture:
/// there is no file.
pub const NOTHING_RECORDED: &str = "Nothing was recorded: stopped before the first picture.";

/// Name of the thread that stops a recording that ended on its own.
pub const END_THREAD: &str = "openrecord-recording-end";

/// Why nothing started when every name of this second is taken. Shown
/// after "Could not start recording: ", so kept short.
pub const NAMES_TAKEN: &str = "Every name is taken; try again.";

/// The default file name of a recording started at `time`. `attempt` 1
/// is the plain name; later attempts add ` (attempt)`.
#[must_use]
pub fn recording_file_name(time: LocalTime, attempt: u32) -> String {
    FileNameTemplate::default().file_name(&name_fields(time), attempt, EXTENSION)
}

/// What a recording started at `time` is named after, with no canvas and
/// no scene: the recorder fills both in for each file it launches.
#[must_use]
pub fn name_fields(time: LocalTime) -> NameFields<'static> {
    NameFields {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
        canvas: None,
        scene: None,
    }
}

enum State {
    Idle {
        last: Option<RecordedFile>,
        problem: Option<String>,
    },
    Starting {
        last: Option<RecordedFile>,
    },
    Recording {
        path: PathBuf,
        run: Box<dyn LaunchedRecording>,
    },
    /// The recording is pausing or resuming, out of the lock: what the
    /// status says of it until then.
    Pausing {
        path: PathBuf,
        recorded: Duration,
        note: Option<String>,
        paused: bool,
    },
    Stopping {
        path: PathBuf,
    },
}

/// The Record control's use case: one recording at a time, named after
/// the local time it starts.
pub struct RecorderService {
    launcher: Arc<dyn RecordingLauncher>,
    folder: Arc<dyn RecordingFolder>,
    /// The scene on air, for `{scene}`.
    scene: Option<Arc<dyn SceneOnAir>>,
    /// Why nothing can be recorded, when the first setup said so.
    probed: OnceLock<Result<(), String>>,
    /// Told of each recording that ended on its own.
    on_end: Option<EndedHook>,
    /// Shared with the thread that stops a recording that ended on its
    /// own.
    state: Arc<Mutex<State>>,
    /// Told when a recording has paused or resumed.
    pause_done: Condvar,
}

/// A recording taken out of the state to pause or resume it: put back
/// when dropped, so a panic while it pauses does not lose it.
struct Pausing<'a> {
    recorder: &'a RecorderService,
    path: PathBuf,
    /// `None` only once dropped.
    run: Option<Box<dyn LaunchedRecording>>,
}

impl Drop for Pausing<'_> {
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            *self.recorder.lock() = State::Recording {
                path: std::mem::take(&mut self.path),
                run,
            };
            self.recorder.pause_done.notify_all();
        }
    }
}

impl std::fmt::Debug for RecorderService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecorderService")
            .field("probed", &self.probed.get())
            .finish_non_exhaustive()
    }
}

impl RecorderService {
    /// A recorder that records with `launcher` into `folder`. Nothing is
    /// probed until the first status, start or stop.
    #[must_use]
    pub fn new(launcher: Arc<dyn RecordingLauncher>, folder: Arc<dyn RecordingFolder>) -> Self {
        Self {
            launcher,
            folder,
            scene: None,
            probed: OnceLock::new(),
            on_end: None,
            state: Arc::new(Mutex::new(State::Idle {
                last: None,
                problem: None,
            })),
            pause_done: Condvar::new(),
        }
    }

    /// Name the files after the scene `scene` says is on air at each
    /// start (`{scene}`), and record nothing while it says there is none
    /// (ADR-0411); without it, `{scene}` is empty.
    #[must_use]
    pub fn with_scene(mut self, scene: Arc<dyn SceneOnAir>) -> Self {
        self.scene = Some(scene);
        self
    }

    /// Call `hook` once for each recording that ended on its own, after
    /// its file is closed, on the thread that stopped it and with no lock
    /// held.
    #[must_use]
    pub fn with_ended_hook(mut self, hook: EndedHook) -> Self {
        self.on_end = Some(hook);
        self
    }

    /// What the launcher records now. The first call probes, and a refusal
    /// it gives holds from then on; after that the launcher is asked each
    /// time, since the scene, its canvas and the encoder may change.
    fn setup(&self) -> Result<String, String> {
        let mut first = None;
        let probed = self.probed.get_or_init(|| {
            let setup = self.launcher.setup();
            first = Some(setup.clone());
            setup.map(drop)
        });
        match (first, probed) {
            (Some(setup), _) => setup,
            (None, Err(reason)) => Err(reason.clone()),
            (None, Ok(())) => self.launcher.setup(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// The state once no recording is pausing or resuming.
    fn lock_settled(&self) -> MutexGuard<'_, State> {
        self.pause_done
            .wait_while(self.lock(), |state| matches!(state, State::Pausing { .. }))
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Stop the running recording in `state`, which ended on its own for
    /// `reason`, on a thread of its own: `state` reads `Stopping` until
    /// it is done. When no thread can start, it stays `Recording`, and
    /// the next status or Stop tries again.
    fn end_on_its_own(&self, state: &mut State, reason: String) {
        let placeholder = State::Stopping {
            path: PathBuf::new(),
        };
        let State::Recording { path, run } = std::mem::replace(state, placeholder) else {
            unreachable!("only a running recording ends on its own");
        };
        // A disk that refused is not the program's fault; the capture or the
        // encoder failing may be.
        if reason == PIPELINE_FAILED {
            error!(%reason, "the recording ended on its own; stopping it");
        } else {
            warn!(%reason, "the recording ended on its own; stopping it");
        }
        let ending = Arc::new(Mutex::new(Some((run, reason))));
        let theirs = Arc::clone(&ending);
        let shared = Arc::clone(&self.state);
        let on_end = self.on_end.clone();
        let spawned = thread::Builder::new()
            .name(END_THREAD.to_owned())
            .spawn(move || {
                let taken = theirs.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some((run, reason)) = taken {
                    let _ = settle(&shared, run.stop(), Some(reason.clone()));
                    if let Some(on_end) = on_end {
                        on_end(&reason);
                    }
                }
            });
        match spawned {
            Ok(_) => *state = State::Stopping { path },
            Err(error) => {
                warn!(%error, "no thread to stop the recording that ended");
                let taken = ending.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some((run, _)) = taken {
                    *state = State::Recording { path, run };
                }
            }
        }
    }

    /// Pause or resume the running recording. Done out of the lock, as it
    /// can wait for a stream joining the recording; a stop, or another
    /// pause, waits for it, so none takes the recording away halfway.
    fn set_paused(&self, paused: bool) -> Result<(), RecorderError> {
        let mut pausing = {
            let mut state = self.lock_settled();
            let during = match &*state {
                State::Recording { run, .. } if run.is_paused() == paused => return Ok(()),
                State::Recording { path, run } => State::Pausing {
                    path: path.clone(),
                    recorded: run.recorded(),
                    note: run.note(),
                    paused: !paused,
                },
                State::Idle { .. } => return Err(RecorderError::NotRecording),
                State::Starting { .. } | State::Pausing { .. } | State::Stopping { .. } => {
                    return Err(RecorderError::Busy)
                }
            };
            let State::Recording { path, run } = std::mem::replace(&mut *state, during) else {
                unreachable!("checked above while holding the lock");
            };
            Pausing {
                recorder: self,
                path,
                run: Some(run),
            }
        };
        let done = match pausing.run.as_mut() {
            Some(run) if paused => run.pause(),
            Some(run) => run.resume(),
            None => unreachable!("taken only when dropped"),
        };
        drop(pausing);
        match done {
            Ok(()) => {
                info!(paused, "recording paused or resumed");
                Ok(())
            }
            Err(reason) => {
                warn!(%reason, paused, "the recording could not pause or resume");
                Err(RecorderError::Failed(reason))
            }
        }
    }

    /// Launch the canvases the folder chose, each into the first free
    /// name for the current local time, in the container the folder
    /// chose, whose extension the names take.
    fn launch(&self) -> Result<(PathBuf, Box<dyn LaunchedRecording>), RecorderError> {
        let directory = self.folder.directory().map_err(RecorderError::Folder)?;
        let time = self.folder.local_time();
        let canvases = self
            .folder
            .recorded_canvases()
            .map_err(RecorderError::Failed)?;
        let tracks = self.folder.recorded_tracks();
        let mut template = self.folder.file_name_template();
        if canvases.len() > 1 {
            template = template.with_canvas();
        }
        let container = self.folder.recording_container();
        info!(
            container = container.short_name(),
            canvases = canvases.len(),
            every_track = tracks.is_all(),
            "recording container and choice"
        );
        let split = self.folder.split_limits();
        if let Some(limits) = split {
            if self.launcher.splits() {
                info!(?limits, "the recording is split into files");
            } else {
                warn!("this launcher does not split recordings: one file is written");
            }
        }
        let split = split.filter(|_| self.launcher.splits());
        let choices: Vec<RecordingChoice> = if canvases.is_empty() {
            vec![RecordingChoice {
                canvas: None,
                tracks,
            }]
        } else {
            canvases
                .into_iter()
                .map(|canvas| RecordingChoice {
                    canvas: Some(canvas),
                    tracks: tracks.clone(),
                })
                .collect()
        };
        let mut runs = Vec::with_capacity(choices.len());
        let mut left_out = None;
        for (at, choice) in choices.iter().enumerate() {
            let mut fields = name_fields(time);
            fields.canvas = choice.canvas.as_ref().map(|canvas| canvas.name.as_str());
            let scene = self.scene_of(choice);
            fields.scene = scene.as_deref();
            match self.launch_one(&directory, &template, &fields, container, split, choice) {
                Ok(run) => runs.push(run),
                Err(error) if at == 0 => return Err(error),
                Err(error) => {
                    warn!(%error, canvas = at, "a canvas chosen could not be recorded");
                    let name = choice.canvas.as_ref().map_or("", |canvas| &canvas.name);
                    left_out.get_or_insert(canvases::left_out(name, &error.to_string()));
                }
            }
        }
        if runs.len() == 1 && left_out.is_none() {
            return Ok(runs.remove(0));
        }
        let path = runs[0].0.clone();
        Ok((path, Box::new(canvases::Several { runs, left_out })))
    }

    /// The name of the scene on air on the canvas `choice` records.
    fn scene_of(&self, choice: &RecordingChoice) -> Option<String> {
        let scene = self.scene.as_ref()?;
        match &choice.canvas {
            Some(canvas) => scene.scene_on_air_on(canvas.mode),
            None => scene.scene_on_air(),
        }
    }

    /// Launch `choice` into the first free name `template` gives.
    fn launch_one(
        &self,
        directory: &std::path::Path,
        template: &FileNameTemplate,
        fields: &NameFields<'_>,
        container: RecordingContainer,
        split: Option<SplitLimits>,
        choice: &RecordingChoice,
    ) -> Result<(PathBuf, Box<dyn LaunchedRecording>), RecorderError> {
        for attempt in 1..=template.max_attempts() {
            let name = template.file_name(fields, attempt, container.extension());
            let path = directory.join(name);
            let launched = self.launcher.launch_selected(
                &path,
                container,
                split.map(SplitRequest::new),
                choice,
            );
            match launched {
                Ok(run) => return Ok((path, run)),
                Err(LaunchError::FileExists) => {}
                Err(LaunchError::Failed(reason)) => return Err(RecorderError::Failed(reason)),
            }
        }
        Err(RecorderError::Failed(NAMES_TAKEN.to_owned()))
    }
}

impl Recorder for RecorderService {
    fn status(&self) -> RecorderStatus {
        // Asked before the lock, so a first, slow probe never holds it.
        let setup = self.setup();
        let mut state = self.lock();
        if let State::Recording { run, .. } = &*state {
            if let Some(reason) = run.ended() {
                self.end_on_its_own(&mut state, reason);
            }
        }
        match &*state {
            State::Idle { last, problem } => match setup {
                Ok(setup) => RecorderStatus::Ready {
                    setup,
                    last: last.clone(),
                    problem: problem.clone(),
                },
                Err(reason) => RecorderStatus::Unavailable { reason },
            },
            State::Starting { .. } => RecorderStatus::Starting,
            State::Recording { path, run } => RecorderStatus::Recording {
                path: path.clone(),
                recorded: run.recorded(),
                note: run.note(),
                paused: run.is_paused(),
            },
            State::Pausing {
                path,
                recorded,
                note,
                paused,
            } => RecorderStatus::Recording {
                path: path.clone(),
                recorded: *recorded,
                note: note.clone(),
                paused: *paused,
            },
            State::Stopping { path } => RecorderStatus::Stopping { path: path.clone() },
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        crate::services::breadcrumbs::leave(crate::services::breadcrumbs::Breadcrumb::of(
            crate::services::breadcrumbs::Step::StartingRecording,
        ));
        if let Err(reason) = self.setup() {
            return Err(RecorderError::Unavailable(reason));
        }
        let no_scene = self
            .scene
            .as_ref()
            .is_some_and(|scene| scene.scene_on_air().is_none());
        {
            let mut state = self.lock();
            let State::Idle { last, .. } = &mut *state else {
                return Err(RecorderError::Busy);
            };
            if no_scene {
                return Err(RecorderError::NoScene);
            }
            let last = last.take();
            *state = State::Starting { last };
        }
        let launched = self.launch();
        let mut state = self.lock();
        let last = match &mut *state {
            State::Starting { last } => last.take(),
            _ => None,
        };
        match launched {
            Ok((path, run)) => {
                info!("recording started");
                *state = State::Recording {
                    path: path.clone(),
                    run,
                };
                Ok(path)
            }
            Err(error) => {
                warn!(%error, "the recording could not start");
                *state = State::Idle {
                    last,
                    problem: Some(format!("Could not start recording: {error}")),
                };
                Err(error)
            }
        }
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.set_paused(true)
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.set_paused(false)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        let run = {
            let mut state = self.lock_settled();
            match &*state {
                State::Recording { .. } => {}
                State::Idle { .. } => return Err(RecorderError::NotRecording),
                State::Starting { .. } | State::Pausing { .. } | State::Stopping { .. } => {
                    return Err(RecorderError::Busy)
                }
            }
            let placeholder = State::Stopping {
                path: PathBuf::new(),
            };
            let State::Recording { path, run } = std::mem::replace(&mut *state, placeholder) else {
                unreachable!("checked above while holding the lock");
            };
            *state = State::Stopping { path };
            run
        };
        // A recording that ended before the Stop says why.
        let ended = run.ended();
        settle(&self.state, run.stop(), ended)
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // Every transition leaves a valid state before anything that can
    // panic, so a poisoned lock still holds one.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Move `state` from `Stopping` to `Ready` after `stopped`: the file is
/// the last one unless nothing was written, and the problem is why it
/// ended on its own (`ended`), or that nothing was recorded or that it is
/// incomplete, or why it did not stop.
fn settle(
    state: &Mutex<State>,
    stopped: Result<RecordedFile, String>,
    ended: Option<String>,
) -> Result<RecordedFile, RecorderError> {
    let mut state = lock(state);
    match stopped {
        Ok(file) => {
            info!(
                recorded_ms = file.recorded.as_millis(),
                bytes = file.bytes,
                frames = file.frames,
                dropped = file.dropped,
                complete = file.complete,
                ended_on_its_own = ended.is_some(),
                "recording stopped"
            );
            let empty = file.bytes == 0 && file.frames == 0;
            let problem = match (empty, file.complete) {
                (true, _) => Some(NOTHING_RECORDED),
                (false, false) => Some(INCOMPLETE),
                (false, true) => None,
            };
            *state = State::Idle {
                problem: ended.or_else(|| problem.map(str::to_owned)),
                last: (!empty).then(|| file.clone()),
            };
            Ok(file)
        }
        Err(reason) => {
            error!(%reason, "the recording did not stop cleanly");
            *state = State::Idle {
                last: None,
                problem: Some(format!("Could not stop recording: {reason}")),
            };
            Err(RecorderError::Failed(reason))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;
    use crate::ports::recorder::{CANNOT_PAUSE, ONLY_FRAGMENTED_MP4};

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 3,
        day: 7,
        hour: 9,
        minute: 5,
        second: 1,
    };

    struct Folder(Result<PathBuf, String>);

    impl RecordingFolder for Folder {
        fn directory(&self) -> Result<PathBuf, String> {
            self.0.clone()
        }

        fn local_time(&self) -> LocalTime {
            TIME
        }
    }

    fn folder() -> Arc<Folder> {
        Arc::new(Folder(Ok(PathBuf::from("videos"))))
    }

    struct Run {
        path: PathBuf,
        stop: Result<bool, String>,
        note: Option<String>,
        /// Whether it is paused; `None` for one that cannot pause.
        paused: Option<bool>,
        /// Why it ended on its own, once the test says so.
        ended: Ended,
        /// When set, `stop` waits for a message before returning.
        stop_gate: Option<Gate>,
        /// When set, `pause` says it is waiting, then waits for a message.
        pause_gate: Option<(mpsc::Sender<()>, Gate)>,
    }

    /// Why the recordings of a launcher ended on their own.
    type Ended = Arc<Mutex<Option<String>>>;

    /// A gate a fake waits at until the test sends a message.
    type Gate = Arc<Mutex<mpsc::Receiver<()>>>;

    impl LaunchedRecording for Run {
        fn recorded(&self) -> Duration {
            Duration::from_secs(3)
        }

        fn note(&self) -> Option<String> {
            self.note.clone()
        }

        fn is_paused(&self) -> bool {
            self.paused == Some(true)
        }

        fn pause(&mut self) -> Result<(), String> {
            if let Some((waiting, gate)) = &self.pause_gate {
                waiting.send(()).unwrap();
                gate.lock().unwrap().recv().unwrap();
            }
            let paused = self.paused.as_mut().ok_or(CANNOT_PAUSE)?;
            *paused = true;
            Ok(())
        }

        fn resume(&mut self) -> Result<(), String> {
            let paused = self.paused.as_mut().ok_or(CANNOT_PAUSE)?;
            *paused = false;
            Ok(())
        }

        fn ended(&self) -> Option<String> {
            self.ended.lock().unwrap().clone()
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            if let Some(gate) = &self.stop_gate {
                gate.lock().unwrap().recv().unwrap();
            }
            let complete = self.stop?;
            Ok(RecordedFile {
                path: self.path,
                recorded: Duration::from_secs(3),
                bytes: 1000,
                frames: 180,
                dropped: 0,
                complete,
            })
        }
    }

    /// A launcher whose files exist when their name is in `taken`.
    struct Launcher {
        setup: Result<String, String>,
        setups: AtomicUsize,
        launches: AtomicUsize,
        taken: HashSet<PathBuf>,
        fail: Option<String>,
        stop: Result<bool, String>,
        /// The note of every recording.
        note: Option<String>,
        /// Whether its recordings can pause.
        pausable: bool,
        /// When set, `launch` waits for a message before returning.
        gate: Option<Mutex<mpsc::Receiver<()>>>,
        /// Why its recordings ended on their own, once the test says so.
        ended: Ended,
        /// When set, the `stop` of its recordings waits for a message.
        stop_gate: Option<Gate>,
        /// When set, the `pause` of its recordings says it is waiting,
        /// then waits for a message.
        pause_gate: Option<(mpsc::Sender<()>, Gate)>,
    }

    impl Launcher {
        fn ready() -> Self {
            Self {
                setup: Ok("Primary display".into()),
                setups: AtomicUsize::new(0),
                launches: AtomicUsize::new(0),
                taken: HashSet::new(),
                fail: None,
                stop: Ok(true),
                note: None,
                pausable: true,
                gate: None,
                ended: Ended::default(),
                stop_gate: None,
                pause_gate: None,
            }
        }
    }

    impl RecordingLauncher for Launcher {
        fn setup(&self) -> Result<String, String> {
            self.setups.fetch_add(1, Ordering::SeqCst);
            self.setup.clone()
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.launches.fetch_add(1, Ordering::SeqCst);
            if let Some(gate) = &self.gate {
                gate.lock().unwrap().recv().unwrap();
            }
            if self.taken.contains(path) {
                return Err(LaunchError::FileExists);
            }
            if let Some(reason) = &self.fail {
                return Err(LaunchError::Failed(reason.clone()));
            }
            Ok(Box::new(Run {
                path: path.to_owned(),
                stop: self.stop.clone(),
                note: self.note.clone(),
                paused: self.pausable.then_some(false),
                ended: Arc::clone(&self.ended),
                stop_gate: self.stop_gate.clone(),
                pause_gate: self.pause_gate.clone(),
            }))
        }
    }

    fn recorder(launcher: Launcher) -> RecorderService {
        RecorderService::new(Arc::new(launcher), folder())
    }

    fn named(name: &str) -> PathBuf {
        Path::new("videos").join(name)
    }

    #[test]
    fn file_names_follow_the_local_time_then_count() {
        assert_eq!(
            recording_file_name(TIME, 1),
            "Open Record 2026-03-07 09-05-01.mp4"
        );
        assert_eq!(
            recording_file_name(TIME, 2),
            "Open Record 2026-03-07 09-05-01 (2).mp4"
        );
    }

    #[test]
    fn the_default_pattern_keeps_the_names_recordings_always_had() {
        assert_eq!(
            recording_file_name(TIME, NAME_ATTEMPTS),
            "Open Record 2026-03-07 09-05-01 (99).mp4"
        );
        assert_eq!(NAME_ATTEMPTS, FileNameTemplate::default().max_attempts());
        // A folder that names no pattern gives the default.
        assert!(folder().file_name_template().is_default());
    }

    /// A folder whose recordings are named with a pattern.
    struct Patterned(FileNameTemplate);

    impl RecordingFolder for Patterned {
        fn directory(&self) -> Result<PathBuf, String> {
            Ok(PathBuf::from("videos"))
        }

        fn local_time(&self) -> LocalTime {
            TIME
        }

        fn file_name_template(&self) -> FileNameTemplate {
            self.0.clone()
        }
    }

    fn patterned(launcher: Launcher, pattern: &str) -> RecorderService {
        let template = FileNameTemplate::parse(pattern).unwrap();
        RecorderService::new(Arc::new(launcher), Arc::new(Patterned(template)))
    }

    #[test]
    fn the_folders_pattern_names_the_file() {
        let recorder = patterned(Launcher::ready(), "{date} {scene} capture {time}");
        assert_eq!(
            recorder.start().unwrap(),
            named("2026-03-07 capture 09-05-01.mp4")
        );
    }

    #[test]
    fn a_counter_takes_the_first_free_number_even_past_99() {
        let mut launcher = Launcher::ready();
        for take in 1..=150 {
            launcher.taken.insert(named(&format!("Take {take:03}.mp4")));
        }
        let recorder = patterned(launcher, "Take {counter}");
        assert_eq!(recorder.start().unwrap(), named("Take 151.mp4"));
    }

    #[test]
    fn a_fixed_pattern_never_overwrites_a_file() {
        let mut launcher = Launcher::ready();
        launcher.taken.insert(named("Gameplay.mp4"));
        let recorder = patterned(launcher, "Gameplay");
        assert_eq!(recorder.start().unwrap(), named("Gameplay (2).mp4"));
    }

    #[test]
    fn a_recording_starts_reports_its_time_and_stops_into_the_last_file() {
        let recorder = recorder(Launcher::ready());
        assert_eq!(
            recorder.status(),
            RecorderStatus::Ready {
                setup: "Primary display".into(),
                last: None,
                problem: None,
            }
        );
        let path = recorder.start().unwrap();
        assert_eq!(path, named("Open Record 2026-03-07 09-05-01.mp4"));
        assert_eq!(
            recorder.status(),
            RecorderStatus::Recording {
                path: path.clone(),
                recorded: Duration::from_secs(3),
                note: None,
                paused: false,
            }
        );
        let file = recorder.stop().unwrap();
        assert_eq!(file.path, path);
        let RecorderStatus::Ready { last, problem, .. } = recorder.status() else {
            panic!("not ready");
        };
        assert_eq!(last, Some(file));
        assert_eq!(problem, None);
    }

    #[test]
    fn a_recording_pauses_and_resumes_and_says_so_in_its_status() {
        let recorder = recorder(Launcher::ready());
        assert_eq!(recorder.pause(), Err(RecorderError::NotRecording));
        recorder.start().unwrap();
        let paused = |recorder: &RecorderService| match recorder.status() {
            RecorderStatus::Recording { paused, .. } => paused,
            other => panic!("not recording: {other:?}"),
        };
        assert!(!paused(&recorder));
        recorder.pause().unwrap();
        assert!(paused(&recorder));
        // Twice is still paused, not an error.
        recorder.pause().unwrap();
        recorder.resume().unwrap();
        assert!(!paused(&recorder));
        recorder.stop().unwrap();
        assert_eq!(recorder.resume(), Err(RecorderError::NotRecording));
    }

    /// A recorder whose recording runs and whose pause waits, what says
    /// that it does, and what lets it go.
    fn pausing_slowly() -> (Arc<RecorderService>, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (waiting, waits) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let recorder = Arc::new(recorder(Launcher {
            pause_gate: Some((waiting, Arc::new(Mutex::new(gate)))),
            ..Launcher::ready()
        }));
        recorder.start().unwrap();
        (recorder, waits, release)
    }

    #[test]
    fn the_status_does_not_wait_for_a_pause_and_a_stop_does() {
        let (recorder, waits, release) = pausing_slowly();
        let theirs = Arc::clone(&recorder);
        let pause = thread::spawn(move || theirs.pause());
        waits.recv().unwrap();

        let (say, said) = mpsc::channel();
        let theirs = Arc::clone(&recorder);
        let status = thread::spawn(move || say.send(theirs.status()).unwrap());
        let during = said.recv_timeout(Duration::from_secs(30));
        let theirs = Arc::clone(&recorder);
        let stop = thread::spawn(move || theirs.stop());
        release.send(()).unwrap();
        assert_eq!(pause.join().unwrap(), Ok(()));
        status.join().unwrap();
        assert!(stop.join().unwrap().unwrap().complete);
        assert!(
            matches!(during, Ok(RecorderStatus::Recording { paused: false, .. })),
            "the status waited for the pause: {during:?}"
        );
    }

    #[test]
    fn a_pause_that_panics_leaves_the_recording_running() {
        let (recorder, _waits, release) = pausing_slowly();
        drop(release);
        let theirs = Arc::clone(&recorder);
        assert!(thread::spawn(move || theirs.pause()).join().is_err());
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Recording { paused: false, .. }
        ));
        assert!(recorder.stop().unwrap().complete);
    }

    #[test]
    fn a_recording_that_cannot_pause_says_why() {
        let recorder = recorder(Launcher {
            pausable: false,
            ..Launcher::ready()
        });
        recorder.start().unwrap();
        assert_eq!(
            recorder.pause(),
            Err(RecorderError::Failed(CANNOT_PAUSE.into()))
        );
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Recording { paused: false, .. }
        ));
    }

    #[test]
    fn the_note_of_a_running_recording_is_in_its_status() {
        let recorder = recorder(Launcher {
            note: Some("Recording without sound: audio did not start.".into()),
            ..Launcher::ready()
        });
        recorder.start().unwrap();
        let RecorderStatus::Recording { note, .. } = recorder.status() else {
            panic!("not recording");
        };
        assert_eq!(
            note.as_deref(),
            Some("Recording without sound: audio did not start.")
        );
        recorder.stop().unwrap();
    }

    #[test]
    fn an_unavailable_setup_is_reported_and_probed_once() {
        let launcher = Arc::new(Launcher {
            setup: Err("No display capture here.".into()),
            ..Launcher::ready()
        });
        let recorder = RecorderService::new(launcher.clone(), folder());
        let unavailable = RecorderStatus::Unavailable {
            reason: "No display capture here.".into(),
        };
        assert_eq!(recorder.status(), unavailable);
        assert_eq!(
            recorder.start(),
            Err(RecorderError::Unavailable(
                "No display capture here.".into()
            ))
        );
        assert_eq!(recorder.status(), unavailable);
        assert_eq!(launcher.setups.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn one_recording_at_a_time() {
        let recorder = recorder(Launcher::ready());
        assert_eq!(recorder.stop(), Err(RecorderError::NotRecording));
        recorder.start().unwrap();
        assert_eq!(recorder.start(), Err(RecorderError::Busy));
        recorder.stop().unwrap();
        assert_eq!(recorder.stop(), Err(RecorderError::NotRecording));
    }

    #[test]
    fn a_taken_name_moves_to_the_next_number() {
        let mut launcher = Launcher::ready();
        launcher
            .taken
            .insert(named("Open Record 2026-03-07 09-05-01.mp4"));
        launcher
            .taken
            .insert(named("Open Record 2026-03-07 09-05-01 (2).mp4"));
        let recorder = recorder(launcher);
        assert_eq!(
            recorder.start().unwrap(),
            named("Open Record 2026-03-07 09-05-01 (3).mp4")
        );
    }

    #[test]
    fn when_every_name_is_taken_nothing_starts() {
        let mut launcher = Launcher::ready();
        for attempt in 1..=NAME_ATTEMPTS {
            launcher
                .taken
                .insert(named(&recording_file_name(TIME, attempt)));
        }
        let recorder = recorder(launcher);
        assert_eq!(
            recorder.start(),
            Err(RecorderError::Failed(NAMES_TAKEN.into()))
        );
        // The sentence names no folder: it is logged, and the folder holds
        // the account name.
        assert!(!NAMES_TAKEN.contains("videos"));
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Ready {
                problem: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn a_failed_start_is_shown_until_the_next_start_and_keeps_the_last_file() {
        let recorder = recorder(Launcher::ready());
        recorder.start().unwrap();
        let first = recorder.stop().unwrap();
        let failing = RecorderService::new(
            Arc::new(Launcher {
                fail: Some("The encoder could not open.".into()),
                ..Launcher::ready()
            }),
            folder(),
        );
        // The same transitions on a recorder whose launcher fails.
        *failing.lock() = State::Idle {
            last: Some(first.clone()),
            problem: None,
        };
        assert_eq!(
            failing.start(),
            Err(RecorderError::Failed("The encoder could not open.".into()))
        );
        assert_eq!(
            failing.status(),
            RecorderStatus::Ready {
                setup: "Primary display".into(),
                last: Some(first),
                problem: Some("Could not start recording: The encoder could not open.".into()),
            }
        );
    }

    #[test]
    fn no_directory_means_no_recording_and_no_launch() {
        let launcher = Arc::new(Launcher::ready());
        let recorder = RecorderService::new(
            launcher.clone(),
            Arc::new(Folder(Err("The folder is not available.".into()))),
        );
        // A folder problem is told apart from other failures, so the UI
        // can point to the folder setting.
        assert_eq!(
            recorder.start(),
            Err(RecorderError::Folder("The folder is not available.".into()))
        );
        assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Ready {
                problem: Some(problem),
                ..
            } if problem == "Could not start recording: The folder is not available."
        ));
    }

    #[test]
    fn an_incomplete_recording_is_kept_and_explained() {
        let recorder = recorder(Launcher {
            stop: Ok(false),
            ..Launcher::ready()
        });
        recorder.start().unwrap();
        let file = recorder.stop().unwrap();
        assert!(!file.complete);
        assert_eq!(
            recorder.status(),
            RecorderStatus::Ready {
                setup: "Primary display".into(),
                last: Some(file),
                problem: Some(INCOMPLETE.into()),
            }
        );
    }

    /// A launcher whose sentence follows what it records, and whose
    /// recordings stop before their first picture.
    struct Changing(Mutex<&'static str>);

    impl RecordingLauncher for Changing {
        fn setup(&self) -> Result<String, String> {
            Ok((*self.0.lock().unwrap()).to_owned())
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            Ok(Box::new(Empty(path.to_owned())))
        }
    }

    struct Empty(PathBuf);

    impl LaunchedRecording for Empty {
        fn recorded(&self) -> Duration {
            Duration::ZERO
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            Ok(RecordedFile {
                path: self.0,
                recorded: Duration::ZERO,
                bytes: 0,
                frames: 0,
                dropped: 0,
                complete: false,
            })
        }
    }

    #[test]
    fn the_setup_follows_the_scene_and_the_encoder() {
        let launcher = Arc::new(Changing(Mutex::new("Primary display")));
        let recorder = RecorderService::new(Arc::clone(&launcher) as _, folder());
        let setup = || match recorder.status() {
            RecorderStatus::Ready { setup, .. } => setup,
            other => panic!("not ready: {other:?}"),
        };
        assert_eq!(setup(), "Primary display");
        *launcher.0.lock().unwrap() = "The active scene";
        assert_eq!(setup(), "The active scene");
    }

    #[test]
    fn a_recording_stopped_before_its_first_picture_is_not_a_saved_file() {
        let recorder =
            RecorderService::new(Arc::new(Changing(Mutex::new("Primary display"))), folder());
        recorder.start().unwrap();
        assert!(!recorder.stop().unwrap().complete);
        assert_eq!(
            recorder.status(),
            RecorderStatus::Ready {
                setup: "Primary display".into(),
                last: None,
                problem: Some(NOTHING_RECORDED.into()),
            }
        );
    }

    #[test]
    fn a_failed_stop_is_reported() {
        let recorder = recorder(Launcher {
            stop: Err("The muxer thread panicked.".into()),
            ..Launcher::ready()
        });
        recorder.start().unwrap();
        assert_eq!(
            recorder.stop(),
            Err(RecorderError::Failed("The muxer thread panicked.".into()))
        );
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Ready {
                problem: Some(problem),
                ..
            } if problem.contains("muxer thread panicked")
        ));
    }

    #[test]
    fn the_status_reads_starting_while_the_launcher_opens() {
        let (open, gate) = mpsc::channel();
        let recorder = Arc::new(recorder(Launcher {
            gate: Some(Mutex::new(gate)),
            ..Launcher::ready()
        }));
        // Probe the setup first, as the UI does.
        assert!(matches!(recorder.status(), RecorderStatus::Ready { .. }));
        let starting = {
            let recorder = Arc::clone(&recorder);
            std::thread::spawn(move || recorder.start())
        };
        while recorder.status() != RecorderStatus::Starting {
            std::thread::yield_now();
        }
        assert_eq!(recorder.start(), Err(RecorderError::Busy));
        assert_eq!(recorder.stop(), Err(RecorderError::Busy));
        open.send(()).unwrap();
        starting.join().unwrap().unwrap();
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Recording { .. }
        ));
    }

    /// Why the fake recordings end: as a program recording's full disk.
    const WRITE_FAILED: &str =
        "The recording stopped because its file could not be written; what was recorded was kept.";

    /// Poll the status, as the UI does, until it is ready again.
    fn wait_ready(recorder: &RecorderService) -> RecorderStatus {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let status = recorder.status();
            if matches!(status, RecorderStatus::Ready { .. }) {
                return status;
            }
            assert!(std::time::Instant::now() < deadline, "still {status:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_recording_that_ends_on_its_own_stops_and_keeps_its_file() {
        let launcher = Arc::new(Launcher {
            stop: Ok(false),
            ..Launcher::ready()
        });
        let recorder = RecorderService::new(launcher.clone(), folder());
        let path = recorder.start().unwrap();
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Recording { .. }
        ));

        // The disk fills up: the next status stops the recording without
        // a Stop, and shows the kept file and why it stopped.
        *launcher.ended.lock().unwrap() = Some(WRITE_FAILED.into());
        let RecorderStatus::Ready { last, problem, .. } = wait_ready(&recorder) else {
            unreachable!("waited for ready");
        };
        let last = last.expect("the kept file");
        assert_eq!(last.path, path);
        assert!(!last.complete);
        assert_eq!(problem.as_deref(), Some(WRITE_FAILED));
        assert_eq!(recorder.stop(), Err(RecorderError::NotRecording));

        // The next recording starts as usual, and the problem goes.
        *launcher.ended.lock().unwrap() = None;
        recorder.start().unwrap();
        assert!(matches!(
            recorder.status(),
            RecorderStatus::Recording { .. }
        ));
        assert_eq!(launcher.launches.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn the_status_reads_stopping_while_an_ended_recording_closes() {
        let (close, gate) = mpsc::channel();
        let launcher = Arc::new(Launcher {
            stop: Ok(false),
            stop_gate: Some(Arc::new(Mutex::new(gate))),
            ..Launcher::ready()
        });
        let recorder = RecorderService::new(launcher.clone(), folder());
        let path = recorder.start().unwrap();
        *launcher.ended.lock().unwrap() = Some(WRITE_FAILED.into());

        // The stop runs on a thread of its own: the status never waits
        // for it, and nothing else starts or stops meanwhile.
        assert_eq!(
            recorder.status(),
            RecorderStatus::Stopping { path: path.clone() }
        );
        assert_eq!(
            recorder.status(),
            RecorderStatus::Stopping { path: path.clone() }
        );
        assert_eq!(recorder.stop(), Err(RecorderError::Busy));
        assert_eq!(recorder.start(), Err(RecorderError::Busy));
        close.send(()).unwrap();
        let RecorderStatus::Ready { last, problem, .. } = wait_ready(&recorder) else {
            unreachable!("waited for ready");
        };
        assert_eq!(last.map(|file| file.path), Some(path));
        assert_eq!(problem.as_deref(), Some(WRITE_FAILED));
    }

    #[test]
    fn a_stop_after_the_recording_ended_says_why_it_ended() {
        let launcher = Arc::new(Launcher {
            stop: Ok(false),
            ..Launcher::ready()
        });
        let recorder = RecorderService::new(launcher.clone(), folder());
        recorder.start().unwrap();
        // Stop is pressed before any status saw the end.
        *launcher.ended.lock().unwrap() = Some(WRITE_FAILED.into());
        let file = recorder.stop().unwrap();
        assert_eq!(
            recorder.status(),
            RecorderStatus::Ready {
                setup: "Primary display".into(),
                last: Some(file),
                problem: Some(WRITE_FAILED.into()),
            }
        );
    }

    #[test]
    fn only_a_recording_that_ended_on_its_own_tells_the_hook_and_once() {
        let launcher = Arc::new(Launcher::ready());
        let (told, heard) = mpsc::channel();
        let told = Mutex::new(told);
        let recorder = RecorderService::new(launcher.clone(), folder()).with_ended_hook(Arc::new(
            move |why: &str| {
                told.lock().unwrap().send(why.to_owned()).unwrap();
            },
        ));
        // Stopped by the user, then stopped by the user before any status
        // saw that it had ended: the user knows it stopped.
        recorder.start().unwrap();
        recorder.stop().unwrap();
        recorder.start().unwrap();
        *launcher.ended.lock().unwrap() = Some(WRITE_FAILED.into());
        recorder.stop().unwrap();

        *launcher.ended.lock().unwrap() = None;
        recorder.start().unwrap();
        *launcher.ended.lock().unwrap() = Some(WRITE_FAILED.into());
        wait_ready(&recorder);
        // The first thing the hook hears is the third recording's end.
        let why = heard.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(why, WRITE_FAILED);
        recorder.status();
        drop(recorder);
        // The hook went with the recorder: nothing more can be said.
        assert_eq!(heard.recv(), Err(mpsc::RecvError));
    }

    #[test]
    fn a_recording_that_ended_and_did_not_stop_says_so() {
        let launcher = Arc::new(Launcher {
            stop: Err("The muxer thread panicked.".into()),
            ..Launcher::ready()
        });
        let recorder = RecorderService::new(launcher.clone(), folder());
        recorder.start().unwrap();
        *launcher.ended.lock().unwrap() = Some(WRITE_FAILED.into());
        assert_eq!(
            wait_ready(&recorder),
            RecorderStatus::Ready {
                setup: "Primary display".into(),
                last: None,
                problem: Some("Could not stop recording: The muxer thread panicked.".into()),
            }
        );
    }

    /// A folder whose recordings are written in a chosen container.
    struct Contained(RecordingContainer);

    impl RecordingFolder for Contained {
        fn directory(&self) -> Result<PathBuf, String> {
            Ok(PathBuf::from("videos"))
        }

        fn local_time(&self) -> LocalTime {
            TIME
        }

        fn recording_container(&self) -> RecordingContainer {
            self.0
        }
    }

    /// A launcher that writes every recording container and keeps which
    /// one each launch asked for.
    struct AnyContainer {
        inner: Launcher,
        asked: Mutex<Vec<(PathBuf, RecordingContainer)>>,
    }

    impl RecordingLauncher for AnyContainer {
        fn setup(&self) -> Result<String, String> {
            self.inner.setup()
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.launch_in(path, RecordingContainer::FragmentedMp4)
        }

        fn launch_in(
            &self,
            path: &Path,
            container: RecordingContainer,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.asked
                .lock()
                .unwrap()
                .push((path.to_owned(), container));
            self.inner.launch(path)
        }
    }

    #[test]
    fn the_folders_container_names_the_extension_and_is_asked_of_the_launcher() {
        let names = [
            "Open Record 2026-03-07 09-05-01.mp4",
            "Open Record 2026-03-07 09-05-01.mp4",
            "Open Record 2026-03-07 09-05-01.mov",
            "Open Record 2026-03-07 09-05-01.mkv",
            "Open Record 2026-03-07 09-05-01.webm",
        ];
        for (container, name) in RecordingContainer::ALL.into_iter().zip(names) {
            let mut inner = Launcher::ready();
            // The name of the same second in another container is free.
            inner.taken.insert(named(&format!(
                "Open Record 2026-03-07 09-05-01.{}",
                if container.extension() == "mp4" {
                    "mkv"
                } else {
                    "mp4"
                }
            )));
            let launcher = Arc::new(AnyContainer {
                inner,
                asked: Mutex::new(Vec::new()),
            });
            let recorder = RecorderService::new(launcher.clone(), Arc::new(Contained(container)));
            let path = recorder.start().unwrap();
            assert_eq!(path, named(name));
            assert_eq!(*launcher.asked.lock().unwrap(), [(named(name), container)]);
            assert_eq!(recorder.stop().unwrap().path, named(name));
        }
        // A folder that names no container records fragmented MP4.
        assert_eq!(
            folder().recording_container(),
            RecordingContainer::FragmentedMp4
        );
    }

    #[test]
    fn a_launcher_that_writes_fragmented_mp4_only_refuses_the_others_by_name() {
        for container in [RecordingContainer::Matroska, RecordingContainer::WebM] {
            let launcher = Arc::new(Launcher::ready());
            let recorder = RecorderService::new(launcher.clone(), Arc::new(Contained(container)));
            assert_eq!(
                recorder.start(),
                Err(RecorderError::Failed(ONLY_FRAGMENTED_MP4.into()))
            );
            // Refused before anything was launched, on the first name.
            assert_eq!(launcher.launches.load(Ordering::SeqCst), 0);
            let RecorderStatus::Ready { problem, .. } = recorder.status() else {
                panic!("not ready");
            };
            let problem = problem.unwrap();
            println!("{container}: {problem}");
            assert_eq!(
                problem,
                format!("Could not start recording: {ONLY_FRAGMENTED_MP4}")
            );
        }
        let launcher = Arc::new(Launcher::ready());
        let recorder = RecorderService::new(
            launcher.clone(),
            Arc::new(Contained(RecordingContainer::FragmentedMp4)),
        );
        assert!(recorder.start().is_ok());
        assert_eq!(launcher.launches.load(Ordering::SeqCst), 1);
    }

    /// A folder whose recordings are split by `limits`.
    struct Splitting(Option<crate::services::recording::SplitLimits>);

    impl RecordingFolder for Splitting {
        fn directory(&self) -> Result<PathBuf, String> {
            Ok(PathBuf::from("videos"))
        }

        fn local_time(&self) -> LocalTime {
            TIME
        }

        fn split_limits(&self) -> Option<crate::services::recording::SplitLimits> {
            self.0
        }
    }

    /// A launcher that splits, or not, and keeps how each launch was
    /// asked: with limits, or without.
    struct MaySplit {
        inner: Launcher,
        splits: bool,
        asked: Mutex<Vec<(PathBuf, Option<crate::services::recording::SplitLimits>)>>,
    }

    impl RecordingLauncher for MaySplit {
        fn setup(&self) -> Result<String, String> {
            self.inner.setup()
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.asked.lock().unwrap().push((path.to_owned(), None));
            self.inner.launch(path)
        }

        fn splits(&self) -> bool {
            self.splits
        }

        fn launch_split(
            &self,
            path: &Path,
            _container: RecordingContainer,
            split: SplitRequest,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            assert!(split.before_part.is_none(), "nothing to tell of the parts");
            self.asked
                .lock()
                .unwrap()
                .push((path.to_owned(), Some(split.limits)));
            self.inner.launch(path)
        }
    }

    #[test]
    fn a_split_recording_is_launched_with_the_folders_limits() {
        let limits = crate::services::recording::SplitLimits {
            max_bytes: Some(4 << 30),
            max_duration: None,
        };
        let mut inner = Launcher::ready();
        inner
            .taken
            .insert(named("Open Record 2026-03-07 09-05-01.mp4"));
        let launcher = Arc::new(MaySplit {
            inner,
            splits: true,
            asked: Mutex::new(Vec::new()),
        });
        let recorder = RecorderService::new(launcher.clone(), Arc::new(Splitting(Some(limits))));
        let path = recorder.start().unwrap();
        // A taken first name moves on to the next, still split.
        assert_eq!(path, named("Open Record 2026-03-07 09-05-01 (2).mp4"));
        assert_eq!(
            *launcher.asked.lock().unwrap(),
            [
                (named("Open Record 2026-03-07 09-05-01.mp4"), Some(limits)),
                (
                    named("Open Record 2026-03-07 09-05-01 (2).mp4"),
                    Some(limits)
                ),
            ]
        );
        recorder.stop().unwrap();
    }

    #[test]
    fn a_launcher_that_cannot_split_records_one_file() {
        let limits = crate::services::recording::SplitLimits {
            max_bytes: None,
            max_duration: Some(Duration::from_mins(10)),
        };
        for (splits, folder_limits) in [(false, Some(limits)), (true, None)] {
            let launcher = Arc::new(MaySplit {
                inner: Launcher::ready(),
                splits,
                asked: Mutex::new(Vec::new()),
            });
            let recorder =
                RecorderService::new(launcher.clone(), Arc::new(Splitting(folder_limits)));
            recorder.start().unwrap();
            assert_eq!(
                *launcher.asked.lock().unwrap(),
                [(named("Open Record 2026-03-07 09-05-01.mp4"), None)]
            );
            recorder.stop().unwrap();
        }
        // A folder that says nothing does not split.
        assert_eq!(folder().split_limits(), None);
    }
}
