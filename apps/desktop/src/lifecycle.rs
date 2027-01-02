//! The run's start and its end (ADR-0219, ADR-0265): redacted crash logs,
//! safe mode, the telemetry consent and the graceful exit.
//!
//! - [`install_crash_logs`] is the first thing `main` does: every panic
//!   from then on, on any thread, leaves a redacted crash log in the
//!   `crash-logs` folder of the per-user config directory.
//! - [`Run::begin`] reads the start history and the `--safe-mode`
//!   argument, decides the [`StartupMode`] and counts this start as
//!   unfinished until [`Run::settle_after`] or the exit settles it. It
//!   reads the kept telemetry consent too. It only reads and writes two
//!   small files of the config directory: no device, no GPU, no network.
//! - [`with_saved_state`] opens the saved scenes and layout only on a
//!   normal start; a safe start keeps both in memory and never writes over
//!   the saved files.
//! - [`graceful_exit`] stops the outputs, finishes the files, flushes the
//!   journals and releases the devices, in that order, within one budget
//!   and a limit per step.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::fault_reports::FaultReports;
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::performance_reports::StatisticsChoices as _;
use openrecord_application::ports::recorder::Recorder;
use openrecord_application::ports::start_history::{InMemoryStartHistory, StartHistory};
use openrecord_application::ports::telemetry_consent::{
    InMemoryTelemetryConsent, TelemetryConsent, TelemetryConsentStore,
};
use openrecord_application::ports::virtual_camera::VirtualCameraPort;
use openrecord_application::ports::welcome::WelcomeStore;
use openrecord_application::services::safe_mode::{
    safe_mode_asked, StartGuard, StartupMode, SETTLE_AFTER,
};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::shutdown::{GracefulShutdown, ShutdownPhase, StepOutcome};
use openrecord_domain::version::Version;
use openrecord_storage::welcome::{FileWelcome, WELCOME_FILE};
use openrecord_telemetry::crash_log::CRASH_LOG_DIR;
use openrecord_telemetry::state_files::{START_HISTORY_FILE, TELEMETRY_CONSENT_FILE};
use openrecord_telemetry::{
    install_panic_hook, CrashLogFolder, FileStartHistory, FileTelemetryConsent, RecentLog,
    Redactor, Told,
};
use openrecord_ui::{StartupServices, UiServices};
use tracing::{error, info, warn};

use crate::performance::Statistics;
use crate::recording::RemuxJobs;
use crate::reports::{self, WatchedConsent};
use crate::sound::AppAudio;

mod run_trace;

pub use run_trace::RunTrace;

/// The whole exit, every step together. A design choice, not a measured
/// figure: long enough for a stream to drain and a recording to finish,
/// short enough that a hung step does not keep the process alive for
/// minutes.
pub const EXIT_BUDGET: Duration = Duration::from_secs(90);

/// What `main` does first of all: the per-user config directory, and the
/// crash logs written into it.
#[derive(Debug)]
pub struct FirstSteps {
    config_dir: Option<PathBuf>,
    crash_logs: bool,
    recent: RecentLog,
    /// When the program began.
    began: Instant,
}

/// Find the per-user config directory and [`install_crash_logs`] there.
/// It only resolves a path and lists the crash logs to keep ten.
pub fn crash_logs_first() -> FirstSteps {
    let began = Instant::now();
    let config_dir = openrecord_storage::config_dir();
    let recent = RecentLog::new(Redactor::from_environment());
    let crash_logs = install_crash_logs(config_dir.as_deref(), &recent);
    FirstSteps {
        config_dir,
        crash_logs,
        recent,
        began,
    }
}

impl FirstSteps {
    /// The per-user config directory, when there is one.
    #[must_use]
    pub fn config_dir(&self) -> Option<&Path> {
        self.config_dir.as_deref()
    }

    /// The last lines of the log, which every crash log holds.
    #[must_use]
    pub fn recent(&self) -> &RecentLog {
        &self.recent
    }

    /// The folder this run writes its crash logs to, `None` when it
    /// writes none.
    #[must_use]
    pub fn crash_log_folder(&self) -> Option<CrashLogFolder> {
        let dir = self.config_dir.as_deref().filter(|_| self.crash_logs)?;
        Some(CrashLogFolder::new(dir.join(CRASH_LOG_DIR)))
    }

    /// [`Run::begin`] in the config directory, with this process's
    /// arguments.
    pub fn begin_run(&self) -> Run {
        let run = Run::begin(
            self.config_dir.as_deref(),
            std::env::args_os(),
            self.crash_logs,
        );
        // The run file and the end of the log are for the reports: none
        // is written for who did not allow them (ADR-0470).
        let allowed = run.consent.consent().is_ok_and(TelemetryConsent::may_send);
        Run {
            began: self.began,
            trace: RunTrace::begin(self.config_dir.as_deref(), &self.recent, allowed),
            ..run
        }
    }
}

/// Write a redacted crash log of every panic into the `crash-logs` folder
/// of `config_dir`, with the lines `recent` keeps, and keep the newest ten;
/// the panic then goes on to the hook that was there before. Without a config directory nothing is
/// installed. Returns whether the hook was installed.
pub fn install_crash_logs(config_dir: Option<&Path>, recent: &RecentLog) -> bool {
    let Some(dir) = config_dir else {
        return false;
    };
    install_panic_hook(
        CrashLogFolder::new(dir.join(CRASH_LOG_DIR)),
        Redactor::from_environment(),
        env!("CARGO_PKG_VERSION"),
        recent.clone(),
    );
    // And of what no panic hook sees: an exception of the system, a fatal
    // signal (ADR-0470).
    openrecord_telemetry::native_crash::install(
        &dir.join(CRASH_LOG_DIR),
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
    );
    true
}

/// Whether `version` opens only while it may send its reports and
/// statistics (ADR-0380): an alpha or a beta does. A `debug` build sends
/// nothing, so it asks for nothing.
fn needs_telemetry(version: &str, debug: bool) -> bool {
    !debug
        && version
            .parse::<Version>()
            .is_ok_and(|version| version.is_prerelease())
}

/// [`needs_telemetry`] of the running copy. The one of the Microsoft Store
/// never needs it: there the statistics are the user's choice (ADR-0472).
fn this_copy_needs_telemetry() -> bool {
    !openrecord_platform::package::is_packaged()
        && needs_telemetry(env!("CARGO_PKG_VERSION"), cfg!(debug_assertions))
}

/// This run's start: its mode, its entry in the start history and the
/// telemetry consent kept for it.
pub struct Run {
    guard: Arc<StartGuard>,
    consent: Arc<dyn TelemetryConsentStore>,
    /// The same consent with what the reports need; none without a
    /// config directory.
    reports: Option<(Arc<WatchedConsent>, CrashLogFolder)>,
    /// The consents to the statistics, questions of their own.
    statistics: Statistics,
    /// Whether the welcome was shown; none without a config directory.
    welcome: Option<Arc<dyn WelcomeStore>>,
    crash_logs: bool,
    held: Mutex<Vec<Held>>,
    began: Instant,
    /// What this run leaves if it ends without closing (ADR-0470).
    trace: RunTrace,
}

impl std::fmt::Debug for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Run")
            .field("guard", &self.guard)
            .field("crash_logs", &self.crash_logs)
            .finish_non_exhaustive()
    }
}

impl Run {
    /// Read the start history and the telemetry consent of `config_dir`
    /// (in memory without one), decide the mode with `args`, the process
    /// arguments, and count this start. `crash_logs` says whether
    /// [`install_crash_logs`] installed its hook.
    pub fn begin(
        config_dir: Option<&Path>,
        args: impl IntoIterator<Item = OsString>,
        crash_logs: bool,
    ) -> Self {
        let history: Arc<dyn StartHistory> = match config_dir {
            Some(dir) => Arc::new(FileStartHistory::new(dir.join(START_HISTORY_FILE))),
            None => Arc::new(InMemoryStartHistory::default()),
        };
        let welcome = config_dir.map(|dir| FileWelcome::new(dir.join(WELCOME_FILE)));
        let reports = config_dir.map(|dir| {
            let kept = FileTelemetryConsent::new(dir.join(TELEMETRY_CONSENT_FILE));
            let consent = WatchedConsent::new(Arc::new(kept), reports::mark_in(dir));
            (
                Arc::new(consent),
                CrashLogFolder::new(dir.join(CRASH_LOG_DIR)),
            )
        });
        let consent: Arc<dyn TelemetryConsentStore> = match &reports {
            Some((consent, _)) => Arc::clone(consent) as _,
            None => Arc::new(InMemoryTelemetryConsent::default()),
        };
        // Read before this start is counted there.
        let first_start = config_dir.is_some_and(|dir| !dir.join(START_HISTORY_FILE).exists());
        let statistics = Statistics::in_dir(config_dir, first_start);
        let guard = Arc::new(StartGuard::begin(history, safe_mode_asked(args)));
        Self {
            guard,
            consent,
            reports,
            statistics,
            welcome: welcome.map(|kept| Arc::new(kept) as Arc<_>),
            crash_logs,
            held: Mutex::new(Vec::new()),
            began: Instant::now(),
            trace: RunTrace::none(),
        }
    }

    /// The time since the program began.
    #[must_use]
    pub fn since_start(&self) -> Duration {
        self.began.elapsed()
    }

    /// This start's mode.
    #[must_use]
    pub fn mode(&self) -> StartupMode {
        self.guard.mode()
    }

    /// Says whether this version may be used now (ADR-0380): nothing is
    /// captured for clips while it stays closed.
    pub fn open(&self) -> impl Fn() -> bool + Send + Sync + 'static {
        let needed = this_copy_needs_telemetry();
        let consents: [Arc<dyn TelemetryConsentStore>; 3] = [
            Arc::clone(&self.consent),
            Arc::new(self.statistics.consent_to(Told::Performance)),
            Arc::new(self.statistics.consent_to(Told::Usage)),
        ];
        move || {
            !needed
                || consents
                    .iter()
                    .all(|store| store.consent().unwrap_or_default().may_send())
        }
    }

    /// What the interface is told of this start: the mode, whether crash
    /// logs are written, and the telemetry consent as it is kept now.
    #[must_use]
    pub fn startup_services(&self) -> StartupServices {
        let kept = |store: &dyn TelemetryConsentStore| {
            store.consent().unwrap_or_else(|error| {
                warn!(%error, "a telemetry consent could not be read; it stays off");
                TelemetryConsent::Off
            })
        };
        let performance = self.statistics.consent_to(Told::Performance);
        let usage = self.statistics.consent_to(Told::Usage);
        let ask_telemetry =
            !(self.consent.answered() && performance.answered() && usage.answered());
        StartupServices {
            mode: self.mode(),
            crash_logs: self.crash_logs,
            consent: kept(&*self.consent),
            consent_store: Arc::clone(&self.consent),
            statistics: kept(&performance),
            statistics_store: Arc::new(performance),
            usage: kept(&usage),
            usage_store: Arc::new(usage),
            statistics_level: self.statistics.level(),
            statistics_choices: Arc::new(self.statistics.clone()),
            ask_telemetry,
            needs_telemetry: this_copy_needs_telemetry(),
            welcome: self.welcome.clone(),
            second_starts: None,
            background: None,
            system_quit: None,
            pulse: Some(self.trace.beat()),
            quitting: Some(self.trace.quitting()),
        }
    }

    /// The window is about to open: settle this start once it has been up
    /// for [`SETTLE_AFTER`], and tell the interface of this start.
    #[must_use]
    pub fn window_opens(&self) -> StartupServices {
        self.settle_after(SETTLE_AFTER);
        self.startup_services()
    }

    /// Make crash logs of the runs that ended without closing, then send
    /// the crashes of earlier runs, this start if it is a safe one, and
    /// the errors of this run, logged in `recent`, through `to`, while the
    /// user allows it (ADR-0367, ADR-0470). Without `to` nothing is sent.
    ///
    /// When a run before this one ended without closing, this waits for
    /// what earlier runs left to be sent, [`reports::BACKLOG_WAIT`] at
    /// most: the next step of the start may be the one that ends the
    /// program again.
    pub fn send_reports(&self, recent: &RecentLog, to: Option<impl FaultReports + 'static>) {
        let Some((consent, crashes)) = &self.reports else {
            return;
        };
        let sources = reports::Sources {
            consent: Arc::clone(consent),
            crashes: crashes.clone(),
            recent: recent.clone(),
            version: env!("CARGO_PKG_VERSION"),
            last_runs: self.trace.last_runs(),
            safe: self.mode().safe_mode(),
        };
        let backlog = reports::start(sources, to);
        if self.trace.found_one_left() {
            backlog.wait(reports::BACKLOG_WAIT);
        }
    }

    /// The statistics and their consents (ADR-0368, ADR-0369).
    #[must_use]
    pub fn statistics(&self) -> &Statistics {
        &self.statistics
    }

    /// Settle this start once the run has been up for `delay`, on a
    /// thread of its own: a crash after that is not counted as a failed
    /// start.
    pub fn settle_after(&self, delay: Duration) {
        let guard = Arc::clone(&self.guard);
        let spawned = std::thread::Builder::new()
            .name("start settle".into())
            .spawn(move || {
                std::thread::sleep(delay);
                settle(&guard);
            });
        if let Err(error) = spawned {
            warn!(%error, "no thread to settle the start; it settles at exit");
        }
    }

    /// The window is gone. When it never `opened`, the run ends as any
    /// other but its start stays counted as one that did not finish, so
    /// that the starts after it end in a safe one.
    pub fn window_ran(&self, opened: bool) {
        self.trace.window_closed();
        if !opened {
            self.guard.failed();
        }
    }

    /// Settle this start now: the run went well.
    pub fn settled(&self) {
        settle(&self.guard);
    }
}

fn settle(guard: &StartGuard) {
    if let Err(error) = guard.settled() {
        warn!(%error, "the start could not be marked as settled");
    }
}

/// `services` with the saved layout and scenes on a normal start. A safe
/// start opens neither: the default layout and an empty scene collection
/// in memory, which never write over the saved files; only the import and
/// export of scene files the user picks stay.
pub fn with_saved_state(services: UiServices, mode: StartupMode) -> UiServices {
    saved_state_by(
        services,
        mode,
        crate::with_persistent_workspace,
        crate::with_persistent_scenes,
    )
}

/// [`with_saved_state`], the layout opened by `layout` and the scenes by
/// `scenes`.
fn saved_state_by(
    mut services: UiServices,
    mode: StartupMode,
    layout: impl FnOnce(UiServices) -> UiServices,
    scenes: impl FnOnce(UiServices) -> UiServices,
) -> UiServices {
    if mode.is_safe() {
        info!("safe mode: the saved layout and scenes are not opened");
        services.scenes.files = Arc::new(crate::scene_files());
        return services;
    }
    scenes(layout(services))
}

/// Whether the saved audio routing, and so the devices it names, is
/// opened: on a normal start beside a saved destination list.
#[must_use]
pub fn opens_saved_routing(mode: StartupMode, saved_destinations: bool) -> bool {
    saved_destinations && mode.opens_saved_sources()
}

/// Why the mixer is unavailable when the routing was not opened.
#[must_use]
pub fn routing_unavailable(mode: StartupMode) -> &'static str {
    if mode.is_safe() {
        "Safe mode: the saved audio routing is not opened in this session."
    } else {
        "The audio routing could not be loaded or saved: see the log."
    }
}

/// Something that cancels its work at exit, waiting up to the time given.
pub trait CancelledAtExit: Send + Sync {
    /// Cancel, waiting up to `wait`; whether everything ended in time.
    fn cancel_at_exit(&self, wait: Duration) -> bool;
}

impl CancelledAtExit for RemuxJobs {
    fn cancel_at_exit(&self, wait: Duration) -> bool {
        self.cancel_on_exit(wait)
    }
}

/// A device that is let go at exit.
pub trait ReleasedAtExit: Send + Sync {
    /// Let it go.
    fn release_at_exit(&self);
}

impl ReleasedAtExit for AppAudio {
    fn release_at_exit(&self) {
        self.stop();
    }
}

/// Something held until the exit, then dropped as a step of its own:
/// what its `Drop` does (stop plugins, write a file) is then within the
/// exit's budget and in its report.
pub struct Held {
    phase: ShutdownPhase,
    name: &'static str,
    release: Box<dyn FnOnce() + Send>,
}

impl Held {
    /// `guard`, dropped in `phase` as the step `name`.
    pub fn new(phase: ShutdownPhase, name: &'static str, guard: impl Send + 'static) -> Self {
        Self {
            phase,
            name,
            release: Box::new(move || drop(guard)),
        }
    }
}

/// What the exit stops, finishes, flushes and releases.
pub struct ExitParts {
    /// The Go Live control.
    pub live: Arc<dyn GoLive>,
    /// The automatic remuxes.
    pub remux: Arc<dyn CancelledAtExit>,
    /// The virtual camera.
    pub camera: Arc<dyn VirtualCameraPort>,
    /// The Record control.
    pub recorder: Arc<dyn Recorder>,
    /// The scene collection to save, when it is the saved one.
    pub scenes: Option<Arc<SceneService>>,
    /// The audio engine.
    pub audio: Arc<dyn ReleasedAtExit>,
    /// What else is dropped at exit, each after the steps above of its
    /// phase, in the order it was given.
    pub held: Vec<Held>,
}

/// The exit of `parts` within `budget`, each step waited for `limit` at
/// most:
///
/// 1. stop the outputs: the stream ends, no automatic remux starts any
///    more and those running are cancelled, the virtual camera stops;
/// 2. finish the files: the recording stops and its file is finished;
/// 3. flush the journals: the scene collection is saved;
/// 4. release the devices: the audio engine stops, after the recording
///    that reads it.
///
/// The [`Held`] guards are dropped in their phases, after the steps
/// above. A step that hangs is left behind once its limit is up; the
/// next steps still run.
#[must_use]
pub fn graceful_exit(parts: ExitParts, budget: Duration, limit: Duration) -> GracefulShutdown {
    let ExitParts {
        live,
        remux,
        camera,
        recorder,
        scenes,
        audio,
        held,
    } = parts;
    let mut exit = GracefulShutdown::new(budget)
        .step(ShutdownPhase::StopOutputs, "live", limit, move |wait| {
            crate::recording::stop_live_on_exit(live.as_ref(), wait);
            Ok(())
        })
        // Before the recording stops, so its stop starts no remux.
        .step(ShutdownPhase::StopOutputs, "remux", limit, move |wait| {
            if remux.cancel_at_exit(wait) {
                Ok(())
            } else {
                Err("a remux did not end in time".to_owned())
            }
        })
        .step(ShutdownPhase::StopOutputs, "virtual camera", limit, move |_| {
            crate::recording::stop_camera_on_exit(camera.as_ref());
            Ok(())
        })
        .step(ShutdownPhase::FinishFiles, "recording", limit, move |wait| {
            crate::recording::stop_on_exit(recorder.as_ref(), wait);
            Ok(())
        });
    if let Some(scenes) = scenes {
        exit = exit.step(ShutdownPhase::FlushJournals, "scenes", limit, move |_| {
            crate::flush_scenes_on_exit(&scenes);
            Ok(())
        });
    }
    exit = exit.step(
        ShutdownPhase::ReleaseDevices,
        "audio engine",
        limit,
        move |_| {
            audio.release_at_exit();
            Ok(())
        },
    );
    // Sorted into their phases by the shutdown, after the steps above.
    for Held {
        phase,
        name,
        release,
    } in held
    {
        exit = exit.step(phase, name, limit, move |_| {
            release();
            Ok(())
        });
    }
    exit
}

impl Run {
    /// Hold `guard`, such as the running plugins, until the exit, and
    /// drop it there with the outputs.
    pub fn stop_at_exit(&self, name: &'static str, guard: impl Send + 'static) {
        self.hold(Held::new(ShutdownPhase::StopOutputs, name, guard));
    }

    /// Hold `guard`, such as a thread that can wait on an output stuck in
    /// its start or stop, until the exit, and drop it there last, so that
    /// it keeps nothing from being stopped, finished or saved.
    pub fn end_at_exit(&self, name: &'static str, guard: impl Send + 'static) {
        self.hold(Held::new(ShutdownPhase::ReleaseDevices, name, guard));
    }

    /// Hold `guard`, which waits for files being saved when dropped, until
    /// the exit, and drop it there after the recording is finished.
    pub fn finish_at_exit(&self, name: &'static str, guard: impl Send + 'static) {
        self.hold(Held::new(ShutdownPhase::FinishFiles, name, guard));
    }

    /// Hold `guard`, such as a state written once more when dropped, until
    /// the exit, and drop it there with the journals.
    pub fn flush_at_exit(&self, name: &'static str, guard: impl Send + 'static) {
        self.hold(Held::new(ShutdownPhase::FlushJournals, name, guard));
    }

    fn hold(&self, held: Held) {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(held);
    }

    /// The run ends: settle it, then run [`graceful_exit`] of the parts
    /// within [`EXIT_BUDGET`], each step waited for [`crate::EXIT_WAIT`]
    /// at most.
    pub fn exit(
        &self,
        live: Arc<dyn GoLive>,
        remux: Arc<dyn CancelledAtExit>,
        camera: Arc<dyn VirtualCameraPort>,
        recorder: Arc<dyn Recorder>,
        scenes: Option<Arc<SceneService>>,
        audio: Arc<dyn ReleasedAtExit>,
    ) {
        self.settled();
        let parts = ExitParts {
            live,
            remux,
            camera,
            recorder,
            scenes,
            audio,
            held: std::mem::take(&mut *self.held.lock().unwrap_or_else(PoisonError::into_inner)),
        };
        let report = graceful_exit(parts, EXIT_BUDGET, crate::EXIT_WAIT).run();
        if !report.is_clean() {
            // A step out of time waited for the network or a disk.
            let failed = report
                .steps
                .iter()
                .any(|step| matches!(step.outcome, StepOutcome::Failed(_) | StepOutcome::Panicked));
            if failed {
                error!(?report, "the exit did not finish every step");
            } else {
                warn!(?report, "the exit did not finish every step");
            }
        }
        self.trace.close();
    }
}

#[cfg(test)]
mod tests;
