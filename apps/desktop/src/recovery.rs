//! Recovery at startup (ADR-0025, `TASK.md` 8.6d).
//!
//! - [`start`] builds the recovery report's use case over the recovery
//!   adapter for the recordings folder and scans that folder on a thread
//!   of its own, so the window never waits on the disk, unless Settings >
//!   Recovery turned the look at startup off (ADR-0249): nothing is read
//!   then until the user asks for a scan. The report in the
//!   UI then drives repairs and removals through the same use case, and so
//!   through the same adapter, which only removes an original after a
//!   validation it made itself.
//! - [`OutputsInUse`] lists the files the Record control is writing, from
//!   before each file is created until it is closed ([`track`] wraps the
//!   launcher), and each replay while it is saved. Every scan passes them
//!   as in progress, so a later scan never reads, repairs or removes a
//!   file being written. None is being written at startup.
//!
//! Logs carry counts and states only, never a path or a file name: the
//! folder holds the account name.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    BeforePart, LaunchError, LaunchedRecording, RecordedFile, RecordingChoice, RecordingContainer,
    RecordingLauncher, SplitRequest,
};
use openrecord_application::ports::recordings_folder::FolderProblem;
use openrecord_application::ports::recovery::RecoveryPort;
use openrecord_application::ports::startup_recovery::{
    ActiveOutputs, OutputsInProgress, StartupRecovery,
};
use openrecord_application::services::startup_recovery::{scans_at_start, StartupRecoveryService};
use openrecord_recovery::{FileRecovery, SpaceProbe, SystemSpace};
use tracing::{info, warn};

/// The name of the startup scan's thread.
const SCAN_THREAD: &str = "recovery-scan";

/// The recovery report for the recordings in `folder` (`None` when no
/// folder was chosen and the system names no Videos folder) and in the
/// folders `more` of the recordings of sources (ADR-0465), leaving the
/// files `outputs` lists alone, with its first scan started in the
/// background when `preferences` ask for one at startup (ADR-0249).
pub fn start(
    folder: Option<&Path>,
    more: Vec<PathBuf>,
    outputs: Arc<OutputsInUse>,
    preferences: &Arc<dyn PreferencesStore>,
) -> Arc<dyn StartupRecovery> {
    let space = Arc::new(RepairSpace(Arc::clone(preferences)));
    let port = Arc::new(FileRecovery::default().with_space_probe(space));
    let folder = folder.map(Path::to_path_buf);
    start_over(port, (folder, more), outputs, preferences).0
}

/// The free space a repair works in: it leaves the stop level of the disk
/// space settings free, read as each repair starts, so that its copy never
/// brings a running recording to its low-space stop, as the other files
/// made beside a recording do (ADR-0084, ADR-0261).
struct RepairSpace(Arc<dyn PreferencesStore>);

impl std::fmt::Debug for RepairSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("RepairSpace").finish_non_exhaustive()
    }
}

impl SpaceProbe for RepairSpace {
    fn available(&self, directory: &Path) -> std::io::Result<u64> {
        SystemSpace.available(directory)
    }

    fn keep_free(&self) -> u64 {
        crate::media::headroom(self.0.as_ref())
    }
}

/// The recordings folder, and the others scanned with it.
type Folders = (Option<PathBuf>, Vec<PathBuf>);

/// [`start`] over `port`, with the thread of the first scan: `None` when
/// the user turned it off, or it could not be started.
fn start_over(
    port: Arc<dyn RecoveryPort>,
    folders: Folders,
    outputs: Arc<OutputsInUse>,
    preferences: &Arc<dyn PreferencesStore>,
) -> (Arc<dyn StartupRecovery>, Option<JoinHandle<()>>) {
    let recovery = wire(port, folders, outputs, preferences);
    if !scans_at_start(preferences.as_ref()) {
        info!("the startup recovery scan is turned off");
        return (recovery, None);
    }
    let scan = scan_in_background(Arc::clone(&recovery));
    if scan.is_none() {
        warn!("the startup recovery scan could not start");
    }
    (recovery, scan)
}

/// The recovery report's use case over `port`, told whether `folder` is
/// the one `preferences` keep: when that one is missing the user is told,
/// a default folder never made is not. Its copies go to the folder
/// `preferences` keep for them as each repair starts (ADR-0344). Nothing
/// is read yet.
fn wire(
    port: Arc<dyn RecoveryPort>,
    (folder, more): Folders,
    outputs: Arc<OutputsInUse>,
    preferences: &Arc<dyn PreferencesStore>,
) -> Arc<dyn StartupRecovery> {
    let chosen = folder.is_some() && preferences.recordings_folder().ok().flatten() == folder;
    let folder = folder.ok_or_else(|| FolderProblem::NoFolder.to_string());
    if folder.is_err() {
        info!("no recordings folder: nothing to recover");
    }
    Arc::new(
        StartupRecoveryService::new(port, folder, outputs)
            .with_chosen_folder(chosen)
            .with_more_folders(more)
            .with_copies_folder(crate::upkeep::copies_folder(Arc::clone(preferences))),
    )
}

/// Scan on a thread of its own. Returns the thread, or `None` when it
/// could not be started.
fn scan_in_background(recovery: Arc<dyn StartupRecovery>) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(SCAN_THREAD.into())
        .spawn(move || {
            let started = Instant::now();
            // The use case logs what it found, as counts.
            match recovery.scan() {
                Ok(()) => info!(
                    elapsed_ms = started.elapsed().as_millis(),
                    "startup recovery scan done"
                ),
                // Fixed sentences: no path, no file name.
                Err(error) => info!(%error, "no startup recovery scan"),
            }
        })
        .ok()
}

/// The files being recorded.
#[derive(Debug, Default)]
pub struct OutputsInUse {
    state: Mutex<OutputsInProgress>,
}

impl OutputsInUse {
    fn lock(&self) -> MutexGuard<'_, OutputsInProgress> {
        // Each change below is complete before anything that can panic.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// List `path` until the returned guard is dropped.
    pub fn begin(self: &Arc<Self>, path: &Path) -> InUse {
        let mut state = self.lock();
        state.generation += 1;
        state.files.push(path.to_owned());
        InUse {
            outputs: Arc::clone(self),
            path: path.to_owned(),
        }
    }
}

impl ActiveOutputs for OutputsInUse {
    fn in_progress(&self) -> OutputsInProgress {
        self.lock().clone()
    }
}

/// A file listed as being recorded while this lives.
#[derive(Debug)]
pub struct InUse {
    outputs: Arc<OutputsInUse>,
    path: PathBuf,
}

impl Drop for InUse {
    fn drop(&mut self) {
        let mut state = self.outputs.lock();
        if let Some(index) = state.files.iter().position(|file| *file == self.path) {
            state.files.remove(index);
        }
        state.generation += 1;
    }
}

/// `launcher`, with each file it records to listed in `outputs` from
/// before the file is created until it is closed: the later parts of a
/// split recording (ADR-0176) from before each is created until the
/// recording stops.
pub fn track(
    launcher: Arc<dyn RecordingLauncher>,
    outputs: &Arc<OutputsInUse>,
) -> Arc<dyn RecordingLauncher> {
    Arc::new(Tracked {
        inner: launcher,
        outputs: Arc::clone(outputs),
    })
}

struct Tracked {
    inner: Arc<dyn RecordingLauncher>,
    outputs: Arc<OutputsInUse>,
}

impl RecordingLauncher for Tracked {
    fn setup(&self) -> Result<String, String> {
        self.inner.setup()
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let in_use = self.outputs.begin(path);
        // On failure the guard goes with the error: the launcher removed
        // what it created.
        let run = self.inner.launch(path)?;
        Ok(Box::new(TrackedRun {
            run,
            in_use,
            parts: Arc::default(),
        }))
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let in_use = self.outputs.begin(path);
        let run = self.inner.launch_in(path, container)?;
        Ok(Box::new(TrackedRun {
            run,
            in_use,
            parts: Arc::default(),
        }))
    }

    fn splits(&self) -> bool {
        self.inner.splits()
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let in_use = self.outputs.begin(path);
        let parts: Arc<Mutex<Vec<InUse>>> = Arc::default();
        let split = self.listing(&split, &parts);
        let run = self.inner.launch_split(path, container, split)?;
        Ok(Box::new(TrackedRun { run, in_use, parts }))
    }

    /// The choice's file is listed as [`Self::launch_split`] lists its
    /// files, whatever the launcher inside records of it (ADR-0191).
    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let in_use = self.outputs.begin(path);
        let parts: Arc<Mutex<Vec<InUse>>> = Arc::default();
        let split = split.map(|split| self.listing(&split, &parts));
        let run = self.inner.launch_selected(path, container, split, choice)?;
        Ok(Box::new(TrackedRun { run, in_use, parts }))
    }
}

impl Tracked {
    /// `split` with each later part listed into `parts` while it is
    /// written.
    fn listing(&self, split: &SplitRequest, parts: &Arc<Mutex<Vec<InUse>>>) -> SplitRequest {
        let (listed, outputs, earlier) = (
            Arc::clone(parts),
            Arc::clone(&self.outputs),
            split.before_part.clone(),
        );
        // Each name is listed before the file is tried, after the hook a
        // wrapper outside this one chained.
        let before_part: BeforePart = Arc::new(move |part: &Path| {
            if let Some(earlier) = &earlier {
                earlier(part);
            }
            let guard = outputs.begin(part);
            listed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(guard);
        });
        SplitRequest {
            limits: split.limits,
            before_part: Some(before_part),
        }
    }
}

/// A recording whose file stays listed until it is stopped.
struct TrackedRun {
    run: Box<dyn LaunchedRecording>,
    in_use: InUse,
    /// The later parts of a split recording, listed until it stops.
    parts: Arc<Mutex<Vec<InUse>>>,
}

impl LaunchedRecording for TrackedRun {
    fn recorded(&self) -> Duration {
        self.run.recorded()
    }

    fn note(&self) -> Option<String> {
        self.run.note()
    }

    fn is_paused(&self) -> bool {
        self.run.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.run.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.run.resume()
    }

    fn ended(&self) -> Option<String> {
        self.run.ended()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let Self { run, in_use, parts } = *self;
        // Closed (or given up) once `stop` returns.
        let stopped = run.stop();
        drop(in_use);
        parts.lock().unwrap_or_else(PoisonError::into_inner).clear();
        stopped
    }
}

#[cfg(test)]
#[path = "recovery_startup_tests.rs"]
mod startup_tests;

#[cfg(test)]
#[path = "recovery_moved_tests.rs"]
mod moved_tests;

#[cfg(test)]
#[path = "recovery_crash_tests.rs"]
mod crash_tests;

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use openrecord_application::cancellation::CancellationToken;
    use openrecord_application::ports::recorder::{LocalTime, Recorder, RecordingFolder};
    use openrecord_application::ports::recovery::{
        Discarded, RecoveryError, RecoveryScan, RepairExtent, RepairOutput, SessionScan, Validation,
    };
    use openrecord_application::ports::startup_recovery::{RecoveryList, RecoveryStatus};
    use openrecord_application::services::recorder::RecorderService;

    use super::*;

    const FOLDER: &str = "C:/Users/someone/Videos/Open Record";

    /// Preferences nothing was saved in.
    fn preferences() -> Arc<dyn PreferencesStore> {
        Arc::new(openrecord_application::in_memory::InMemoryPreferencesStore::default())
    }

    /// What a scan was given, and on which thread it ran.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct ScanCall {
        directory: PathBuf,
        in_progress: Vec<PathBuf>,
        thread: Option<String>,
    }

    /// A recovery port that finds nothing and remembers its scans.
    #[derive(Default)]
    struct Port {
        scans: Mutex<Vec<ScanCall>>,
    }

    impl Port {
        fn scans(&self) -> Vec<ScanCall> {
            self.scans.lock().unwrap().clone()
        }
    }

    impl RecoveryPort for Port {
        fn scan(
            &self,
            directory: &Path,
            in_progress: &[PathBuf],
        ) -> Result<RecoveryScan, RecoveryError> {
            self.scans.lock().unwrap().push(ScanCall {
                directory: directory.to_owned(),
                in_progress: in_progress.to_vec(),
                thread: std::thread::current().name().map(str::to_owned),
            });
            Ok(RecoveryScan {
                directory: directory.to_owned(),
                ..RecoveryScan::default()
            })
        }

        fn repair(
            &self,
            _session: &SessionScan,
            _extent: RepairExtent,
            _cancel: &CancellationToken,
        ) -> Result<RepairOutput, RecoveryError> {
            unreachable!("nothing to repair")
        }

        fn validate(
            &self,
            _session: &SessionScan,
            _output: &Path,
            _cancel: &CancellationToken,
        ) -> Result<Validation, RecoveryError> {
            unreachable!("nothing to validate")
        }

        fn discard(
            &self,
            _session: &SessionScan,
            _validation: &Validation,
        ) -> Result<Discarded, RecoveryError> {
            unreachable!("nothing is removed")
        }
    }

    struct Run;

    /// What a [`Run`] says about itself.
    const NOTE: &str = "Recording without sound: audio did not start.";

    impl LaunchedRecording for Run {
        fn recorded(&self) -> Duration {
            Duration::from_secs(1)
        }

        fn note(&self) -> Option<String> {
            Some(NOTE.into())
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            Ok(RecordedFile {
                path: PathBuf::from("clip.mp4"),
                recorded: Duration::from_secs(1),
                bytes: 1,
                frames: 30,
                dropped: 0,
                complete: true,
            })
        }
    }

    /// A launcher that reports, at each launch, whether the file was
    /// already listed as being recorded.
    struct Launcher {
        outputs: Arc<OutputsInUse>,
        listed_at_launch: mpsc::Sender<bool>,
        fail: bool,
    }

    impl RecordingLauncher for Launcher {
        fn setup(&self) -> Result<String, String> {
            Ok("Primary display.".into())
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            let listed = self.outputs.in_progress().files.contains(&path.to_owned());
            self.listed_at_launch.send(listed).unwrap();
            if self.fail {
                return Err(LaunchError::Failed("The encoder could not open.".into()));
            }
            Ok(Box::new(Run))
        }
    }

    struct Folder;

    impl RecordingFolder for Folder {
        fn directory(&self) -> Result<PathBuf, String> {
            Ok(PathBuf::from(FOLDER))
        }

        fn local_time(&self) -> LocalTime {
            LocalTime {
                year: 2026,
                month: 12,
                day: 13,
                hour: 14,
                minute: 5,
                second: 9,
            }
        }
    }

    fn launcher(
        outputs: &Arc<OutputsInUse>,
        fail: bool,
    ) -> (Arc<dyn RecordingLauncher>, mpsc::Receiver<bool>) {
        let (listed_at_launch, listed) = mpsc::channel();
        let inner = Arc::new(Launcher {
            outputs: Arc::clone(outputs),
            listed_at_launch,
            fail,
        });
        (track(inner, outputs), listed)
    }

    #[test]
    fn a_file_is_listed_from_before_it_is_created_until_it_is_closed() {
        let outputs = Arc::new(OutputsInUse::default());
        let (launcher, listed) = launcher(&outputs, false);
        let path = Path::new(FOLDER).join("clip.mp4");
        let run = launcher.launch(&path).unwrap();
        assert_eq!(listed.recv(), Ok(true));
        assert_eq!(
            outputs.in_progress(),
            OutputsInProgress {
                generation: 1,
                files: vec![path.clone()],
            }
        );
        assert_eq!(run.recorded(), Duration::from_secs(1));
        // Why it has no sound goes through to the status line.
        assert_eq!(run.note().as_deref(), Some(NOTE));
        run.stop().unwrap();
        assert_eq!(
            outputs.in_progress(),
            OutputsInProgress {
                generation: 2,
                files: Vec::new(),
            }
        );
    }

    /// A launcher that writes every container and keeps which one each
    /// launch asked for.
    struct AnyContainer {
        outputs: Arc<OutputsInUse>,
        asked: Mutex<Vec<(RecordingContainer, bool)>>,
    }

    impl RecordingLauncher for AnyContainer {
        fn setup(&self) -> Result<String, String> {
            Ok("Primary display.".into())
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.launch_in(path, RecordingContainer::FragmentedMp4)
        }

        fn launch_in(
            &self,
            path: &Path,
            container: RecordingContainer,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            let listed = self.outputs.in_progress().files.contains(&path.to_owned());
            self.asked.lock().unwrap().push((container, listed));
            Ok(Box::new(Run))
        }
    }

    #[test]
    fn the_container_asked_for_goes_through_and_its_file_is_listed() {
        let outputs = Arc::new(OutputsInUse::default());
        let inner = Arc::new(AnyContainer {
            outputs: Arc::clone(&outputs),
            asked: Mutex::new(Vec::new()),
        });
        let launcher = track(Arc::clone(&inner) as _, &outputs);
        let path = Path::new(FOLDER).join("clip.mkv");
        let run = launcher
            .launch_in(&path, RecordingContainer::Matroska)
            .unwrap();
        assert_eq!(outputs.in_progress().files, vec![path]);
        run.stop().unwrap();
        assert_eq!(outputs.in_progress().files, Vec::<PathBuf>::new());
        assert_eq!(
            *inner.asked.lock().unwrap(),
            [(RecordingContainer::Matroska, true)]
        );
    }

    #[test]
    fn a_launch_that_fails_leaves_nothing_listed() {
        let outputs = Arc::new(OutputsInUse::default());
        let (launcher, listed) = launcher(&outputs, true);
        assert!(launcher
            .launch(&Path::new(FOLDER).join("clip.mp4"))
            .is_err());
        assert_eq!(listed.recv(), Ok(true));
        assert_eq!(outputs.in_progress().files, Vec::<PathBuf>::new());
        assert_eq!(launcher.setup(), Ok("Primary display.".into()));
    }

    #[test]
    fn the_startup_scan_runs_on_its_own_thread_with_nothing_in_progress() {
        let port = Arc::new(Port::default());
        let recovery = wire(
            Arc::clone(&port) as _,
            (Some(PathBuf::from(FOLDER)), Vec::new()),
            Arc::new(OutputsInUse::default()),
            &preferences(),
        );
        assert_eq!(recovery.status(), RecoveryStatus::NotScanned);
        scan_in_background(Arc::clone(&recovery))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(
            port.scans(),
            [ScanCall {
                directory: PathBuf::from(FOLDER),
                in_progress: Vec::new(),
                thread: Some(SCAN_THREAD.into()),
            }]
        );
        assert_eq!(
            recovery.status(),
            RecoveryStatus::Scanned(RecoveryList::default())
        );
    }

    /// ADR-0465: a crash may have left a recording of a source in a folder
    /// of its own.
    #[test]
    fn the_folders_of_the_sources_are_scanned_with_the_recordings_folder() {
        let port = Arc::new(Port::default());
        let elsewhere = PathBuf::from("D:/Cameras");
        let inside = PathBuf::from(FOLDER).join("Record");
        let more = vec![inside, elsewhere.clone(), elsewhere.join("One")];
        let recovery = wire(
            Arc::clone(&port) as _,
            (Some(PathBuf::from(FOLDER)), more),
            Arc::new(OutputsInUse::default()),
            &preferences(),
        );
        recovery.scan().unwrap();
        let scanned: Vec<PathBuf> = port
            .scans()
            .into_iter()
            .map(|call| call.directory)
            .collect();
        assert_eq!(scanned, [PathBuf::from(FOLDER), elsewhere], "each once");
    }

    #[test]
    fn a_later_scan_leaves_the_recording_being_written_alone() {
        let port = Arc::new(Port::default());
        let outputs = Arc::new(OutputsInUse::default());
        let (launcher, _listed) = launcher(&outputs, false);
        let recorder = RecorderService::new(launcher, Arc::new(Folder));
        let recovery = wire(
            Arc::clone(&port) as _,
            (Some(PathBuf::from(FOLDER)), Vec::new()),
            Arc::clone(&outputs),
            &preferences(),
        );
        let path = recorder.start().unwrap();
        recovery.scan().unwrap();
        recorder.stop().unwrap();
        recovery.scan().unwrap();
        let in_progress: Vec<Vec<PathBuf>> = port
            .scans()
            .into_iter()
            .map(|call| call.in_progress)
            .collect();
        assert_eq!(in_progress, [vec![path], Vec::new()]);
    }

    #[test]
    fn without_a_videos_folder_nothing_is_scanned() {
        let port = Arc::new(Port::default());
        let recovery = wire(
            Arc::clone(&port) as _,
            (None, Vec::new()),
            Arc::new(OutputsInUse::default()),
            &preferences(),
        );
        scan_in_background(Arc::clone(&recovery))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(
            recovery.status(),
            RecoveryStatus::Unavailable {
                reason: FolderProblem::NoFolder.to_string()
            }
        );
        assert_eq!(port.scans(), Vec::new());
    }

    /// A run that pauses and ended on its own.
    struct Ending {
        paused: bool,
    }

    /// Why an [`Ending`] ended.
    const ENDED: &str = "The recording stopped because its file could not be written.";

    impl LaunchedRecording for Ending {
        fn recorded(&self) -> Duration {
            Duration::from_secs(1)
        }

        fn is_paused(&self) -> bool {
            self.paused
        }

        fn pause(&mut self) -> Result<(), String> {
            self.paused = true;
            Ok(())
        }

        fn resume(&mut self) -> Result<(), String> {
            self.paused = false;
            Ok(())
        }

        fn ended(&self) -> Option<String> {
            Some(ENDED.into())
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            Box::new(Run).stop()
        }
    }

    #[test]
    fn a_tracked_run_passes_its_pause_and_its_end_through() {
        let outputs = Arc::new(OutputsInUse::default());
        let mut run: Box<dyn LaunchedRecording> = Box::new(TrackedRun {
            run: Box::new(Ending { paused: false }),
            in_use: outputs.begin(Path::new("clip.mp4")),
            parts: Arc::default(),
        });
        assert!(!run.is_paused());
        run.pause().unwrap();
        assert!(run.is_paused());
        run.resume().unwrap();
        assert!(!run.is_paused());
        assert_eq!(run.ended().as_deref(), Some(ENDED));
        run.stop().unwrap();
        assert_eq!(outputs.in_progress().files, Vec::<PathBuf>::new());
    }

    /// A launcher that splits: each launch makes two later parts, telling
    /// the hook first and noting whether each name was listed then.
    struct Splitting {
        outputs: Arc<OutputsInUse>,
        listed: Mutex<Vec<(PathBuf, bool)>>,
    }

    impl RecordingLauncher for Splitting {
        fn setup(&self) -> Result<String, String> {
            Ok("Primary display.".into())
        }

        fn launch(&self, _path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            Err(LaunchError::Failed("not split".into()))
        }

        fn splits(&self) -> bool {
            true
        }

        fn launch_split(
            &self,
            path: &Path,
            _container: RecordingContainer,
            split: SplitRequest,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            let before = split.before_part.expect("the tracker's hook");
            for number in [2, 3] {
                let part = path.with_file_name(format!("clip part 00{number}.mp4"));
                before(&part);
                let listed = self.outputs.in_progress().files.contains(&part);
                self.listed.lock().unwrap().push((part, listed));
            }
            Ok(Box::new(Run))
        }
    }

    #[test]
    fn the_parts_of_a_split_recording_stay_listed_until_it_stops() {
        use openrecord_application::services::recording::SplitLimits;
        let outputs = Arc::new(OutputsInUse::default());
        let inner = Arc::new(Splitting {
            outputs: Arc::clone(&outputs),
            listed: Mutex::new(Vec::new()),
        });
        let launcher = track(Arc::clone(&inner) as _, &outputs);
        assert!(launcher.splits());
        let told = Arc::new(Mutex::new(Vec::new()));
        let earlier: BeforePart = {
            let told = Arc::clone(&told);
            Arc::new(move |part: &Path| told.lock().unwrap().push(part.to_owned()))
        };
        let path = Path::new(FOLDER).join("clip.mp4");
        let split = SplitRequest {
            limits: SplitLimits {
                max_bytes: Some(1 << 20),
                max_duration: None,
            },
            before_part: Some(earlier),
        };
        let run = launcher
            .launch_split(&path, RecordingContainer::FragmentedMp4, split)
            .unwrap();
        let parts: Vec<PathBuf> = ["clip part 002.mp4", "clip part 003.mp4"]
            .iter()
            .map(|name| Path::new(FOLDER).join(name))
            .collect();
        // Each part was listed before its file was made, and the hook
        // given from outside was told too.
        assert_eq!(
            *inner.listed.lock().unwrap(),
            parts
                .iter()
                .map(|part| (part.clone(), true))
                .collect::<Vec<_>>()
        );
        assert_eq!(*told.lock().unwrap(), parts);
        let mut listed = outputs.in_progress().files;
        listed.sort();
        let mut expected = vec![path, parts[0].clone(), parts[1].clone()];
        expected.sort();
        assert_eq!(listed, expected);
        run.stop().unwrap();
        assert_eq!(outputs.in_progress().files, Vec::<PathBuf>::new());
    }
}
