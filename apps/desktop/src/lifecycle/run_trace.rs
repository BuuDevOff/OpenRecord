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

    /// Start the watch and, only when the reports are `allowed` at this
    /// start, write the run file in `config_dir`, keep the lines of
    /// `recent` beside it from now on and have each breadcrumb written
    /// there. A disk that refuses leaves the run without them.
    pub fn begin(config_dir: Option<&Path>, recent: &RecentLog, allowed: bool) -> Self {
        let Some(dir) = config_dir else {
            return Self::none();
        };
        let runs = RunFolder::new(dir.join(RUNS_DIR));
        let left = !runs.left(None).is_empty();
        let file = allowed
            .then(|| runs.begin(env!("CARGO_PKG_VERSION"), now_ms(), std::process::id()))
            .and_then(|begun| {
                begun
                    .map_err(
                        |error| warn!(%error, "no run file: an end without closing leaves nothing"),
                    )
                    .ok()
            })
            .map(Arc::new);
        let pulse = Arc::new(Pulse::default());
        if let Some(file) = &file {
            if let Ok(tail) = file.tail() {
                recent.keep_on_disk(tail);
            }
            let written = Arc::clone(file);
            breadcrumbs::listen(move |doing| written.doing(doing));
            file.doing(breadcrumbs::last());
        }
        watch(Arc::clone(&pulse), file.clone());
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

    /// What the interface calls when the application quits in order.
    /// The run is closed there: the system that ends a session, and macOS
    /// at any quit, end the process without coming back to `main`.
    pub fn quitting(&self) -> Arc<dyn Fn() + Send + Sync> {
        let pulse = Arc::clone(&self.pulse);
        let file = self.file.clone();
        Arc::new(move || {
            pulse.rest(true);
            breadcrumbs::leave(Breadcrumb::of(Step::Exiting));
            if let Some(file) = &file {
                file.close();
            }
        })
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

/// Watch `pulse`; on the same thread, write a sign of life in `file`, if
/// the run has one, now
/// and then, and read the loaded modules again after a new step, which
/// may have loaded some.
fn watch(pulse: Arc<Pulse>, file: Option<Arc<RunFile>>) {
    let mut looks = 0_u32;
    let mut step = breadcrumbs::last();
    let started = hang_watch::start(pulse, move || {
        looks += 1;
        if let Some(file) = file.as_ref().filter(|_| looks.is_multiple_of(ALIVE_EVERY)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn files(dir: &Path) -> usize {
        std::fs::read_dir(dir.join(RUNS_DIR)).map_or(0, Iterator::count)
    }

    #[test]
    fn nothing_is_written_for_who_did_not_allow_the_reports() {
        let dir = std::env::temp_dir().join(format!("openrecord-run-trace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let recent = RecentLog::default();

        let off = RunTrace::begin(Some(&dir), &recent, false);
        assert_eq!(off.last_runs().unwrap().1, None);
        assert_eq!(files(&dir), 0);
        // The interface is watched all the same: a yes may come later.
        (off.beat())();

        // Allowed: the run file and the end of the log, until the
        // application quits in order.
        let on = RunTrace::begin(Some(&dir), &recent, true);
        assert!(on.last_runs().unwrap().1.is_some());
        assert_eq!(files(&dir), 2);
        (on.quitting())();
        assert_eq!(files(&dir), 0);
        on.close();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
