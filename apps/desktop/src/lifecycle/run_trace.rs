//! What this run leaves for the next start to find if it ends without
//! closing (ADR-0470): its run file, the end of its log on the disk, and
//! the watch on the interface's thread.

use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::services::breadcrumbs::{self, Breadcrumb, Step};
use openrecord_telemetry::hang_watch::{self, Pulse};
use openrecord_telemetry::run_file::{RunFile, RunFolder, RUNS_DIR};
use openrecord_telemetry::{native_crash, RecentLog};
use tracing::warn;

/// How many looks of the watch, one a second, between two signs of life
/// in the run file.
const ALIVE_EVERY: u32 = 30;

/// The run file of this run and the pulse of its interface.
#[derive(Debug)]
pub struct RunTrace {
    runs: Option<RunFolder>,
    file: Option<Arc<RunFile>>,
    /// Whether a run before this one left its file behind.
    left: bool,
    pulse: Arc<Pulse>,
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

impl RunTrace {
    /// Nothing on the disk: a run without a config directory, or a test.
    pub fn none() -> Self {
        Self {
            runs: None,
            file: None,
            left: false,
            pulse: Arc::new(Pulse::default()),
        }
    }

    /// Write the run file in `config_dir`, keep the lines of `recent`
    /// beside it from now on, have each breadcrumb written there, and
    /// start the watch. A disk that refuses leaves the run without them.
    pub fn begin(config_dir: Option<&Path>, recent: &RecentLog) -> Self {
        let Some(dir) = config_dir else {
            return Self::none();
        };
        let runs = RunFolder::new(dir.join(RUNS_DIR));
        let left = !runs.left(None).is_empty();
        let file = runs
            .begin(env!("CARGO_PKG_VERSION"), now_ms(), std::process::id())
            .map(Arc::new)
            .map_err(|error| warn!(%error, "no run file: an end without closing leaves nothing"))
            .ok();
        let pulse = Arc::new(Pulse::default());
        if let Some(file) = &file {
            if let Ok(tail) = file.tail() {
                recent.keep_on_disk(tail);
            }
            let written = Arc::clone(file);
            breadcrumbs::listen(move |doing| written.doing(doing));
            file.doing(breadcrumbs::last());
            watch(Arc::clone(&pulse), Arc::clone(file));
        }
        Self {
            runs: Some(runs),
            file,
            left,
            pulse,
        }
    }

    /// The folder of the run files, and which run is this one.
    pub fn last_runs(&self) -> Option<(RunFolder, Option<(u64, u32)>)> {
        let own = self.file.as_ref().map(|file| file.own());
        self.runs.clone().map(|runs| (runs, own))
    }

    /// Whether a run before this one ended without closing.
    pub fn found_one_left(&self) -> bool {
        self.left
    }

    /// What the interface calls from its thread to say it answers.
    pub fn beat(&self) -> Arc<dyn Fn() + Send + Sync> {
        let pulse = Arc::clone(&self.pulse);
        Arc::new(move || pulse.beat())
    }

    /// The window closed: the interface answers no more, and the run
    /// ends.
    pub fn window_closed(&self) {
        self.pulse.rest(true);
        breadcrumbs::leave(Breadcrumb::of(Step::Exiting));
    }

    /// The run closes: nothing is left for the next start.
    pub fn close(&self) {
        if let Some(file) = &self.file {
            file.close();
        }
    }
}

/// Watch `pulse`; on the same thread, write a sign of life in `file` now
/// and then, and read the loaded modules again after a new step, which
/// may have loaded some.
fn watch(pulse: Arc<Pulse>, file: Arc<RunFile>) {
    let mut looks = 0_u32;
    let mut step = breadcrumbs::last();
    let started = hang_watch::start(pulse, move || {
        looks += 1;
        if looks.is_multiple_of(ALIVE_EVERY) {
            file.alive(now_ms());
        }
        let now = breadcrumbs::last();
        if now != step {
            step = now;
            native_crash::refresh_modules();
        }
    });
    if !started {
        warn!("no thread to watch the interface");
    }
}
