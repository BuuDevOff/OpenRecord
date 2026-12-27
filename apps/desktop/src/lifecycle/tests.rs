//! The start and the end of a run with fakes: the files a start touches,
//! safe mode after starts that did not finish, a safe start that leaves
//! the saved state alone, the exit's order with a step that hangs, and a
//! panic on a worker thread that leaves a redacted crash log.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::live::{LiveError, LiveStatus};
use openrecord_application::ports::recorder::{RecordedFile, RecorderError, RecorderStatus};
use openrecord_application::ports::telemetry_consent::TelemetryConsent;
use openrecord_application::ports::virtual_camera::{CameraName, VirtualCameraStatus};
use openrecord_application::services::safe_mode::SafeModeReason;
use openrecord_application::services::shutdown::StepOutcome;
use openrecord_application::ApplicationError;
use openrecord_domain::ids::DestinationId;
use openrecord_media_core::VideoFrame;
use openrecord_ui::ScenePersistence;

use super::*;

/// A folder under the system's temporary directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-lifecycle-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Wait until `done`, for a minute at most: long enough for a loaded
/// machine.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn no_args() -> Vec<OsString> {
    vec![OsString::from("openrecord")]
}

#[test]
fn a_start_reads_and_writes_only_the_start_history_of_the_config_folder() {
    let scratch = Scratch::new("light");
    let run = Run::begin(Some(&scratch.0), no_args(), false);
    assert_eq!(run.mode(), StartupMode::NORMAL);
    let startup = run.startup_services();
    assert_eq!(startup.consent, TelemetryConsent::Off);
    assert!(!startup.crash_logs);
    // No device, no GPU, no network: one small file, nothing else.
    assert_eq!(names(&scratch.0), [START_HISTORY_FILE]);
    assert_eq!(
        std::fs::read_to_string(scratch.0.join(START_HISTORY_FILE)).unwrap(),
        "unfinished-starts 1\n"
    );
}

#[test]
fn without_a_config_folder_the_start_is_counted_in_memory() {
    let run = Run::begin(None, no_args(), false);
    assert_eq!(run.mode(), StartupMode::NORMAL);
    run.settled();
    assert_eq!(run.startup_services().consent, TelemetryConsent::Off);
}

#[test]
fn starts_that_did_not_finish_make_a_safe_start_and_a_settled_one_ends_it() {
    let scratch = Scratch::new("count");
    for _ in 0..2 {
        // Each one ends without settling, as a crash would.
        assert!(!Run::begin(Some(&scratch.0), no_args(), false)
            .mode()
            .is_safe());
    }
    let safe = Run::begin(Some(&scratch.0), no_args(), false);
    assert_eq!(
        safe.mode().safe_mode(),
        Some(SafeModeReason::FailedStarts {
            unfinished_starts: 2
        })
    );
    assert_eq!(safe.startup_services().mode, safe.mode());
    safe.settled();
    assert!(!Run::begin(Some(&scratch.0), no_args(), false)
        .mode()
        .is_safe());

    let asked = Run::begin(
        Some(&scratch.0),
        [OsString::from("openrecord"), OsString::from("--safe-mode")],
        true,
    );
    assert_eq!(asked.mode().safe_mode(), Some(SafeModeReason::Asked));
    assert!(asked.startup_services().crash_logs);
}

#[test]
fn starts_whose_window_could_not_open_make_a_safe_start_though_they_end_well() {
    let scratch = Scratch::new("no-window");
    for _ in 0..2 {
        let run = Run::begin(Some(&scratch.0), no_args(), false);
        assert!(!run.mode().is_safe());
        run.window_ran(false);
        // What the exit does, and the thread of `window_opens`.
        run.settled();
    }
    assert!(Run::begin(Some(&scratch.0), no_args(), false)
        .mode()
        .is_safe());
}

#[test]
fn a_run_that_stays_up_is_settled_on_a_thread_of_its_own() {
    let scratch = Scratch::new("settle");
    let run = Run::begin(Some(&scratch.0), no_args(), false);
    let history = scratch.0.join(START_HISTORY_FILE);
    assert_eq!(
        std::fs::read_to_string(&history).unwrap(),
        "unfinished-starts 1\n"
    );
    run.settle_after(Duration::from_millis(20));
    wait_for("the settle", || {
        std::fs::read_to_string(&history).is_ok_and(|text| text == "unfinished-starts 0\n")
    });
}

#[test]
fn the_kept_consent_reaches_the_interface() {
    let scratch = Scratch::new("consent");
    std::fs::write(scratch.0.join(TELEMETRY_CONSENT_FILE), "off\n").unwrap();
    // Each answer has its own file. What was not asked is off, and asked.
    let services = || Run::begin(Some(&scratch.0), no_args(), false).startup_services();
    let first = services();
    assert_eq!(first.consent, TelemetryConsent::Off);
    assert_eq!(first.statistics, TelemetryConsent::Off);
    assert_eq!(first.usage, TelemetryConsent::Off);
    assert!(first.ask_telemetry);
    let save = |store: &Arc<dyn TelemetryConsentStore>, answer| store.save_consent(answer);
    save(&first.statistics_store, TelemetryConsent::Off).unwrap();
    save(&first.consent_store, TelemetryConsent::On).unwrap();
    assert!(services().ask_telemetry, "one is not answered");
    save(&first.usage_store, TelemetryConsent::Off).unwrap();
    let next = services();
    assert_eq!(next.consent, TelemetryConsent::On);
    assert_eq!(next.statistics, TelemetryConsent::Off);
    assert!(!next.ask_telemetry);
}

#[test]
fn an_alpha_or_a_beta_needs_the_three_and_a_stable_version_does_not() {
    for version in ["0.1.0-alpha.3", "0.1.0-beta.1", "1.0.0-rc.1"] {
        assert!(needs_telemetry(version, false), "{version}");
        assert!(
            !needs_telemetry(version, true),
            "a debug build sends nothing"
        );
    }
    assert!(!needs_telemetry("1.0.0", false));
    assert!(!needs_telemetry("not a version", false));
}

/// This version, on a computer where nobody answered: whatever was seen or
/// closed there, and however often it starts, nothing is allowed.
#[test]
fn no_version_sends_anything_without_a_yes() {
    let scratch = Scratch::new("no-answer");
    for _ in 0..2 {
        let run = Run::begin(Some(&scratch.0), no_args(), false);
        assert!(!run.statistics().allows_any());
        let (reports, _) = run.reports.as_ref().unwrap();
        assert!(!reports.may_send());
        assert!(run.startup_services().ask_telemetry);
        run.welcome.as_ref().unwrap().set_seen().unwrap();
    }
}

#[test]
fn a_safe_start_opens_neither_the_saved_layout_nor_the_saved_scenes() {
    let scratch = Scratch::new("safe-state");
    // A saved collection, as a normal run leaves it.
    let saved = crate::with_scene_library(UiServices::in_memory(), &scratch.0);
    saved.scenes.service.add_scene(Some("Saved")).unwrap();
    saved.scenes.service.flush().unwrap();
    drop(saved);
    let collections = scratch
        .0
        .join(openrecord_storage::paths::SCENE_COLLECTIONS_DIR);
    let before: Vec<(String, Vec<u8>)> = names(&collections)
        .into_iter()
        .map(|name| {
            let bytes = std::fs::read(collections.join(&name)).unwrap();
            (name, bytes)
        })
        .collect();

    let opened = AtomicBool::new(false);
    let safe = StartupMode::decide(
        true,
        openrecord_application::ports::start_history::StartRecord::default(),
    );
    let services = saved_state_by(
        UiServices::in_memory(),
        safe,
        |services| {
            opened.store(true, Ordering::SeqCst);
            services
        },
        |services| {
            opened.store(true, Ordering::SeqCst);
            crate::with_scene_library(services, &scratch.0)
        },
    );
    assert!(!opened.load(Ordering::SeqCst));
    assert_eq!(services.scenes.persistence, ScenePersistence::Memory);
    assert_eq!(services.scenes.service.snapshot().scenes().len(), 0);
    // Edits stay in memory: nothing is written over the saved collection.
    services.scenes.service.add_scene(Some("Safe")).unwrap();
    let _ = services.scenes.service.flush();
    let after: Vec<(String, Vec<u8>)> = names(&collections)
        .into_iter()
        .map(|name| {
            let bytes = std::fs::read(collections.join(&name)).unwrap();
            (name, bytes)
        })
        .collect();
    assert_eq!(after, before);
    assert!(!opens_saved_routing(safe, true));
    assert!(routing_unavailable(safe).starts_with("Safe mode"));

    // A normal start opens the layout, then the scenes.
    let order = Mutex::new(Vec::new());
    let services = saved_state_by(
        UiServices::in_memory(),
        StartupMode::NORMAL,
        |services| {
            order.lock().unwrap().push("layout");
            services
        },
        |services| {
            order.lock().unwrap().push("scenes");
            crate::with_scene_library(services, &scratch.0)
        },
    );
    assert_eq!(*order.lock().unwrap(), ["layout", "scenes"]);
    assert_eq!(services.scenes.persistence, ScenePersistence::Saved);
    assert!(opens_saved_routing(StartupMode::NORMAL, true));
    assert!(!opens_saved_routing(StartupMode::NORMAL, false));
}

/// The app's own `workspace.json` says at the next start which panels were
/// in windows of their own and where (ADR-0315); a safe start opens none
/// and leaves the file as it was.
#[test]
fn the_panels_windows_survive_a_restart_and_a_safe_start_leaves_them_alone() {
    use openrecord_application::ports::panel_windows::{PanelKind, PanelWindows};
    use openrecord_application::ports::preferences::WindowPlacement;

    let scratch = Scratch::new("panel-windows");
    let start = |mode| {
        saved_state_by(
            UiServices::in_memory(),
            mode,
            |services| crate::with_workspace_in(services, &scratch.0),
            |services| services,
        )
    };
    let services = start(StartupMode::NORMAL);
    assert!(!services.startup.mode.is_safe(), "panels may leave");
    let mut windows = PanelWindows::default();
    assert!(windows.place(
        PanelKind::Chat,
        WindowPlacement {
            x: 2_000,
            y: 80,
            width: 360,
            height: 640,
            maximized: false,
            display: None,
        }
    ));
    services.workspace.save_panel_windows(&windows).unwrap();
    drop(services);
    let file = scratch
        .0
        .join(openrecord_storage::workspace::WORKSPACE_FILE);
    let saved = std::fs::read(&file).unwrap();

    let safe = StartupMode::decide(
        true,
        openrecord_application::ports::start_history::StartRecord::default(),
    );
    let services = start(safe);
    assert_eq!(
        services.workspace.panel_windows().unwrap(),
        PanelWindows::default()
    );
    services
        .workspace
        .save_panel_windows(&PanelWindows::default())
        .unwrap();
    drop(services);
    assert_eq!(std::fs::read(&file).unwrap(), saved);

    let services = start(StartupMode::NORMAL);
    assert_eq!(services.workspace.panel_windows().unwrap(), windows);
}

/// What the fakes of the exit did, in order.
type Log = Arc<Mutex<Vec<&'static str>>>;

/// A stream whose stop hangs until the test lets it go.
struct HungLive {
    log: Log,
    release: Mutex<mpsc::Receiver<()>>,
}

impl GoLive for HungLive {
    fn status(&self) -> LiveStatus {
        LiveStatus::Starting
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Busy)
    }

    fn stop(&self) -> Result<(), LiveError> {
        self.log.lock().unwrap().push("live");
        let _ = self.release.lock().unwrap().recv();
        Ok(())
    }

    fn retry(&self, _destination: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::NotLive)
    }
}

struct Remux(Log);

impl CancelledAtExit for Remux {
    fn cancel_at_exit(&self, _wait: Duration) -> bool {
        self.0.lock().unwrap().push("remux");
        true
    }
}

struct Camera(Log);

impl VirtualCameraPort for Camera {
    fn status(&self) -> VirtualCameraStatus {
        VirtualCameraStatus::Running
    }

    fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
        Ok(())
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        self.0.lock().unwrap().push("camera");
        Ok(())
    }

    fn push_frame(&self, _frame: &VideoFrame) -> Result<(), ApplicationError> {
        Ok(())
    }
}

struct Recording(Log);

impl Recorder for Recording {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Starting
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::Busy)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.0.lock().unwrap().push("recording");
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

struct Audio(Log);

/// A guard that says when it is dropped.
struct Dropped(Log, &'static str);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.lock().unwrap().push(self.1);
    }
}

impl ReleasedAtExit for Audio {
    fn release_at_exit(&self) {
        self.0.lock().unwrap().push("audio");
    }
}

#[test]
fn the_exit_runs_its_four_phases_in_order_past_a_stream_that_hangs() {
    let log: Log = Arc::default();
    let (release, hung) = mpsc::channel();
    let scenes = Arc::new(SceneService::in_memory());
    scenes.add_scene(Some("Kept")).unwrap();
    let parts = ExitParts {
        live: Arc::new(HungLive {
            log: Arc::clone(&log),
            release: Mutex::new(hung),
        }),
        remux: Arc::new(Remux(Arc::clone(&log))),
        camera: Arc::new(Camera(Arc::clone(&log))),
        recorder: Arc::new(Recording(Arc::clone(&log))),
        scenes: Some(scenes),
        audio: Arc::new(Audio(Arc::clone(&log))),
        held: vec![
            Held::new(
                ShutdownPhase::FinishFiles,
                "saves",
                Dropped(Arc::clone(&log), "saves"),
            ),
            Held::new(
                ShutdownPhase::ReleaseDevices,
                "adaptive policy",
                Dropped(Arc::clone(&log), "adaptive"),
            ),
            Held::new(
                ShutdownPhase::FlushJournals,
                "studio mode",
                Dropped(Arc::clone(&log), "studio"),
            ),
            Held::new(
                ShutdownPhase::StopOutputs,
                "plugins",
                Dropped(Arc::clone(&log), "plugins"),
            ),
        ],
    };
    // Each step gets five seconds, room for a loaded machine to start its
    // thread; the stream never answers, so the test lasts that long.
    let report = graceful_exit(parts, Duration::from_secs(120), Duration::from_secs(5)).run();
    let steps: Vec<(&str, ShutdownPhase)> = report
        .steps
        .iter()
        .map(|step| (step.name, step.phase))
        .collect();
    assert_eq!(
        steps,
        [
            ("live", ShutdownPhase::StopOutputs),
            ("remux", ShutdownPhase::StopOutputs),
            ("virtual camera", ShutdownPhase::StopOutputs),
            ("plugins", ShutdownPhase::StopOutputs),
            ("recording", ShutdownPhase::FinishFiles),
            ("saves", ShutdownPhase::FinishFiles),
            ("scenes", ShutdownPhase::FlushJournals),
            ("studio mode", ShutdownPhase::FlushJournals),
            ("audio engine", ShutdownPhase::ReleaseDevices),
            ("adaptive policy", ShutdownPhase::ReleaseDevices),
        ]
    );
    assert_eq!(report.outcome("live"), Some(&StepOutcome::TimedOut));
    for name in [
        "remux",
        "virtual camera",
        "plugins",
        "recording",
        "scenes",
        "studio mode",
        "audio engine",
    ] {
        assert_eq!(report.outcome(name), Some(&StepOutcome::Done), "{name}");
    }
    assert!(!report.is_clean());
    // The recording stops before the engine it reads is released.
    assert_eq!(
        *log.lock().unwrap(),
        [
            "live",
            "remux",
            "camera",
            "plugins",
            "recording",
            "saves",
            "studio",
            "audio",
            "adaptive"
        ]
    );
    drop(release);
}

#[test]
fn a_remux_that_does_not_end_in_time_is_reported() {
    struct Stuck;
    impl CancelledAtExit for Stuck {
        fn cancel_at_exit(&self, _wait: Duration) -> bool {
            false
        }
    }
    let log: Log = Arc::default();
    let parts = ExitParts {
        live: Arc::new(openrecord_application::in_memory::UnavailableLive::new(
            "No stream here.",
        )),
        remux: Arc::new(Stuck),
        camera: Arc::new(Camera(Arc::clone(&log))),
        recorder: Arc::new(Recording(Arc::clone(&log))),
        scenes: None,
        audio: Arc::new(Audio(Arc::clone(&log))),
        held: Vec::new(),
    };
    let report = graceful_exit(parts, Duration::from_secs(120), Duration::from_secs(30)).run();
    assert!(matches!(
        report.outcome("remux"),
        Some(StepOutcome::Failed(_))
    ));
    assert_eq!(report.outcome("scenes"), None);
    assert_eq!(report.outcome("audio engine"), Some(&StepOutcome::Done));
}

#[test]
fn a_panic_on_a_worker_leaves_a_redacted_crash_log_in_the_config_folder() {
    // The hook is global to the test process and stays: other tests'
    // panics may add logs here too, so this one finds its own by its
    // thread's name, and the folder's name is the same at every run.
    let dir = std::env::temp_dir().join("openrecord-lifecycle-crash-logs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let recent = RecentLog::default();
    assert!(install_crash_logs(Some(&dir), &recent));
    assert!(!install_crash_logs(None, &recent));

    let joined = std::thread::Builder::new()
        .name("worker crash-check".into())
        .spawn(|| {
            panic!(
                "could not open C:\\Users\\Someone\\Videos\\clip.mp4 with \
                 token=abc123def456ghi789"
            )
        })
        .unwrap()
        .join();
    assert!(joined.is_err());

    let folder = dir.join(CRASH_LOG_DIR);
    let ours: Vec<String> = names(&folder)
        .into_iter()
        .filter_map(|name| std::fs::read_to_string(folder.join(name)).ok())
        .filter(|text| text.contains("thread: worker crash-check\n"))
        .collect();
    assert_eq!(ours.len(), 1, "{ours:?}");
    let log = &ours[0];
    assert!(
        log.contains(concat!("version: ", env!("CARGO_PKG_VERSION"))),
        "{log}"
    );
    assert!(
        log.contains("message: could not open <path> with token=<redacted>\n"),
        "{log}"
    );
    for secret in ["Someone", "clip.mp4", "abc123def456ghi789"] {
        assert!(!log.contains(secret), "{secret} leaked:\n{log}");
    }
}
