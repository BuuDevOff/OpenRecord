//! Crash and error reports (ADR-0367), sent once the user said yes
//! (ADR-0377).
//!
//! - [`WatchedConsent`] is the consent's store with what a change means
//!   for the reports: turning them on writes down the moment, in
//!   `reports-sent.txt`, and only crash logs written after it are sent.
//! - [`start`] runs one thread: first the runs that ended without
//!   closing are made into crash logs, on this computer (ADR-0470); then
//!   the crash logs of earlier runs are sent, then this start if it is a
//!   safe one, then the errors of this run as they are logged (ADR-0417),
//!   each once and [`MOST_ERRORS`] at most. It asks the consent before
//!   each report.
//!
//! Nothing here logs an error: it would be a report about a report.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::fault_reports::{
    FaultKind, FaultPart, FaultReport, FaultReports, NotReceived,
};
use openrecord_application::ports::telemetry_consent::{TelemetryConsent, TelemetryConsentStore};
use openrecord_application::services::breadcrumbs::Breadcrumb;
use openrecord_application::services::safe_mode::SafeModeReason;
use openrecord_telemetry::last_runs::{self, SystemRecord};
use openrecord_telemetry::recent_log::to_send;
use openrecord_telemetry::recent_log::LoggedFault;
use openrecord_telemetry::run_file::RunFolder;
use openrecord_telemetry::state_files::FileReportMark;
use openrecord_telemetry::{CrashKind, CrashLogFolder, KeptCrash, RecentLog, Redactor};
use tracing::{debug, info};

/// How many errors one run sends: enough to say what is wrong, few enough
/// for a fault that repeats with new words not to fill the server.
pub const MOST_ERRORS: usize = 20;

/// How long a start that follows a run that ended without closing waits
/// for the crash logs to be sent, before it opens what may end it too. A
/// design choice, not a measured figure.
pub const BACKLOG_WAIT: Duration = Duration::from_secs(3);

/// How long after a step began a crash is still counted in its part of
/// the app, in seconds. A design choice, not a measured figure.
const RECENT_STEP_S: u64 = 60;

/// The module a safe start is reported from.
const SAFE_MODE_TARGET: &str = "openrecord::safe_mode";

/// The telemetry consent, and since when.
pub struct WatchedConsent {
    kept: Arc<dyn TelemetryConsentStore>,
    mark: FileReportMark,
    on: AtomicBool,
}

impl WatchedConsent {
    /// The consent of `kept`, its moment written in `mark`.
    pub fn new(kept: Arc<dyn TelemetryConsentStore>, mark: FileReportMark) -> Self {
        let on = kept.consent().is_ok_and(TelemetryConsent::may_send);
        Self {
            kept,
            mark,
            on: AtomicBool::new(on),
        }
    }

    /// Whether a report may leave now.
    pub fn may_send(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }
}

impl TelemetryConsentStore for WatchedConsent {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        self.kept.consent()
    }

    fn answered(&self) -> bool {
        self.kept.answered()
    }

    fn save_consent(&self, consent: TelemetryConsent) -> Result<(), ApplicationError> {
        // Off at once, whatever the disk says.
        if !consent.may_send() {
            self.on.store(false, Ordering::SeqCst);
        } else if !self.may_send() {
            self.mark.save(now_ms())?;
        }
        self.kept.save_consent(consent)?;
        self.on.store(consent.may_send(), Ordering::SeqCst);
        Ok(())
    }
}

/// What the reports are made from.
pub struct Sources {
    /// The consent, and since when.
    pub consent: Arc<WatchedConsent>,
    /// The crash logs.
    pub crashes: CrashLogFolder,
    /// The log of this run.
    pub recent: RecentLog,
    /// The version of this program.
    pub version: &'static str,
    /// The folder of the run files and which run is this one (ADR-0470);
    /// `None`: no run is looked for.
    pub last_runs: Option<(RunFolder, Option<(u64, u32)>)>,
    /// Why this start is a safe one, when it is.
    pub safe: Option<SafeModeReason>,
}

/// What earlier runs left, being sent.
#[derive(Debug)]
pub struct Backlog(Receiver<()>);

impl Backlog {
    /// Wait until the crash logs of earlier runs were sent or given up,
    /// `most` at the longest.
    pub fn wait(&self, most: Duration) {
        // Sent, or the thread is gone: both end the wait.
        let _ = self.0.recv_timeout(most);
    }
}

/// Keep what the last runs left, then send the reports of `sources`
/// through `reports`, on a thread of its own that ends with the process.
/// Without `reports` nothing is sent: a development build.
pub fn start(sources: Sources, reports: Option<impl FaultReports + 'static>) -> Backlog {
    let faults = sources.recent.watch();
    let (done, backlog) = sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("fault reports".into())
        .spawn(move || {
            keep_last_runs(&sources);
            let Some(reports) = reports else { return };
            send_crashes(&sources, &reports);
            let _ = done.send(());
            send_safe_start(&sources, &reports);
            send_errors(&sources, &faults, &reports);
        });
    if let Err(error) = spawned {
        info!(%error, "no thread for the fault reports");
    }
    Backlog(backlog)
}

/// Make crash logs of the runs that ended without closing. They stay on
/// this computer, as every crash log does, until the reports are allowed.
/// What Windows recorded of such a run is read only while they are.
fn keep_last_runs(sources: &Sources) {
    let Some((runs, own)) = &sources.last_runs else {
        return;
    };
    let system = |run: &openrecord_telemetry::run_file::LeftRun| {
        sources
            .consent
            .may_send()
            .then(|| SystemRecord::of_run(run))
            .flatten()
    };
    let unclosed = last_runs::keep(runs, &sources.crashes, *own, now_ms(), &system);
    if unclosed > 0 {
        info!(unclosed, "runs before this one ended without closing");
    }
}

/// The report of the crash log `crash`. One the panic hook wrote names
/// its part by its backtrace; a native crash and a run that ended without
/// closing have file names only there, and name it by what the run was
/// doing.
fn crash_report(crash: KeptCrash, redactor: &Redactor) -> FaultReport {
    // A step says what began last: long after, the fault is not its.
    let recent = crash.step_began_s.is_none_or(|s| s <= RECENT_STEP_S);
    let by_step = crash
        .doing
        .filter(|_| recent)
        .map_or(FaultPart::Other, Breadcrumb::part);
    let doing = match (crash.doing, crash.step_began_s) {
        (Some(doing), Some(s)) => format!("\ndoing: {doing}, begun {s} s before"),
        (Some(doing), None) => format!("\ndoing: {doing}"),
        (None, _) => String::new(),
    };
    // Last: the first lines stay those that name the place.
    let trace = format!("{}\n{}{doing}", crash.location, crash.backtrace.trim_end());
    let (part, message, trace) = match crash.kind {
        CrashKind::Panic => {
            let part = match FaultPart::of(&crash.backtrace) {
                FaultPart::Other => by_step,
                named => named,
            };
            (part, crash.message, trace)
        }
        // Written without this run's redactor: a name of the system's
        // (a module's file) goes through it here.
        CrashKind::Native | CrashKind::Unclosed => (
            by_step,
            redactor.redact(&crash.message),
            redactor.redact(&trace),
        ),
    };
    FaultReport {
        kind: FaultKind::Crash,
        version: crash.version,
        part,
        message,
        trace,
        log: to_send(&crash.log, redactor),
    }
}

/// The crash logs written since the consent and not sent yet, oldest
/// first. One the server cannot be reached for waits for the next start.
fn send_crashes(sources: &Sources, reports: &dyn FaultReports) {
    if !sources.consent.may_send() {
        return;
    }
    let mark = &sources.consent.mark;
    let Some(sent) = mark.load() else {
        // Nothing says since when: from now.
        let _ = mark.save(now_ms());
        return;
    };
    for crash in sources.crashes.since(sent) {
        if !sources.consent.may_send() {
            return;
        }
        let unix_ms = crash.unix_ms;
        let sent = reports.send(&crash_report(crash, &Redactor::from_environment()));
        debug!(?sent, "a crash report");
        if sent == Err(NotReceived::Later) || mark.save(unix_ms).is_err() {
            return;
        }
    }
}

/// This start, when it is a safe one, and why (ADR-0470): once.
fn send_safe_start(sources: &Sources, reports: &dyn FaultReports) {
    let Some(reason) = sources.safe.filter(|_| sources.consent.may_send()) else {
        return;
    };
    let message = match reason {
        SafeModeReason::Asked => "started in safe mode: asked for".to_owned(),
        SafeModeReason::FailedStarts { unfinished_starts } => {
            format!("started in safe mode: {unfinished_starts} starts did not finish")
        }
    };
    let sent = reports.send(&FaultReport {
        kind: FaultKind::Error,
        version: sources.version.to_owned(),
        part: FaultPart::Other,
        message,
        trace: SAFE_MODE_TARGET.to_owned(),
        log: to_send(&sources.recent.text(), &Redactor::from_environment()),
    });
    debug!(?sent, "a safe start's report");
}

/// The errors of this run as they come, until nothing can log any more.
fn send_errors(sources: &Sources, faults: &Receiver<LoggedFault>, reports: &dyn FaultReports) {
    let mut told = HashSet::new();
    for fault in faults {
        if !sources.consent.may_send() || told.len() >= MOST_ERRORS || !told.insert(fault.clone()) {
            continue;
        }
        let sent = reports.send(&FaultReport {
            kind: FaultKind::Error,
            version: sources.version.to_owned(),
            part: FaultPart::of(&fault.target),
            message: fault.message,
            trace: fault.target,
            log: to_send(&sources.recent.text(), &Redactor::from_environment()),
        });
        debug!(?sent, "an error report");
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or_default()
}

/// The file of the mark in the config directory `dir`.
pub fn mark_in(dir: &std::path::Path) -> FileReportMark {
    let path: PathBuf = dir.join(openrecord_telemetry::state_files::REPORTS_SENT_FILE);
    FileReportMark::new(path)
}

#[cfg(test)]
#[path = "reports_tests.rs"]
mod tests;
