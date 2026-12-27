//! Crash and error reports (ADR-0367), sent as the version's rule and the
//! user's answer say (ADR-0375).
//!
//! - [`WatchedConsent`] is the consent's store with what a change means
//!   for the reports: turning them on writes down the moment, in
//!   `reports-sent.txt`, and only crash logs written after it are sent.
//! - [`start`] runs one thread: first the crash logs of earlier runs, then
//!   the warnings and errors of this one as they are logged, each once and
//!   [`MOST_ERRORS`] at most. It asks the consent before each report.
//!
//! Nothing here logs a warning: it would be a report about a report.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::fault_reports::{
    FaultKind, FaultPart, FaultReport, FaultReports, NotReceived,
};
use openrecord_application::ports::telemetry_consent::{TelemetryConsent, TelemetryConsentStore};
use openrecord_telemetry::recent_log::to_send;
use openrecord_telemetry::recent_log::LoggedFault;
use openrecord_telemetry::state_files::FileReportMark;
use openrecord_telemetry::{CrashLogFolder, RecentLog, Redactor};
use tracing::{debug, info};

/// How many errors one run sends: enough to say what is wrong, few enough
/// for a fault that repeats with new words not to fill the server.
pub const MOST_ERRORS: usize = 20;

/// The telemetry consent, and since when.
pub struct WatchedConsent {
    kept: Arc<dyn TelemetryConsentStore>,
    mark: FileReportMark,
    on: AtomicBool,
}

impl WatchedConsent {
    /// The consent of `kept`, its moment written in `mark`. Until the user
    /// was `told` of the reports, none is sent, unless they turn them on.
    pub fn new(kept: Arc<dyn TelemetryConsentStore>, mark: FileReportMark, told: bool) -> Self {
        let on = told && kept.consent().is_ok_and(TelemetryConsent::may_send);
        Self {
            kept,
            mark,
            on: AtomicBool::new(on),
        }
    }

    fn may_send(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }
}

impl TelemetryConsentStore for WatchedConsent {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        self.kept.consent()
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
}

/// Send the reports of `sources` through `reports`, on a thread of its own
/// that ends with the process.
pub fn start(sources: Sources, reports: impl FaultReports + 'static) {
    let faults = sources.recent.watch();
    let spawned = std::thread::Builder::new()
        .name("fault reports".into())
        .spawn(move || {
            send_crashes(&sources, &reports);
            send_errors(&sources, &faults, &reports);
        });
    if let Err(error) = spawned {
        info!(%error, "no thread for the fault reports");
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
        let part = FaultPart::of(&crash.backtrace);
        let report = FaultReport {
            kind: FaultKind::Crash,
            version: crash.version,
            part,
            message: crash.message,
            trace: format!("{}\n{}", crash.location, crash.backtrace),
            log: to_send(&crash.log, &Redactor::from_environment()),
        };
        let sent = reports.send(&report);
        debug!(?sent, "a crash report");
        if sent == Err(NotReceived::Later) || mark.save(crash.unix_ms).is_err() {
            return;
        }
    }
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
