//! Smart Recovery use case (ADR-0025): scan a folder after a crash, tell
//! the user in plain words what was found, repair the recordings they
//! pick and check every copy, and remove a recording only when asked,
//! after its copy passed a validation.
//!
//! The service never removes anything on its own: [`RecoveryService::repair`]
//! repairs and validates, and only [`RecoveryService::discard`], called
//! with a passing [`Validation`], removes a recording or its journal.
//! [`RecoveryService::dismiss`] leaves a marker next to a recording nothing
//! can be recovered from, so later reports no longer list it (ADR-0126).
//!
//! Every method blocks on file I/O: call them from a background thread,
//! never from the UI thread. The texts of the report name files by their
//! file name only, never by the folder they are in.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::cancellation::CancellationToken;
use crate::ports::recovery::{
    display_name, plain_bytes, plain_duration, Content, Discarded, JournalFinding, LostTail,
    ProgressReport, RecoveryError, RecoveryPort, RecoveryProgress, RecoveryScan, RepairExtent,
    RepairOutput, SessionScan, SessionStatus, UnrecoverableReason, Validation,
};

/// Scans, repairs, validates and, on request, discards.
pub struct RecoveryService {
    port: Arc<dyn RecoveryPort>,
}

impl fmt::Debug for RecoveryService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecoveryService").finish_non_exhaustive()
    }
}

impl RecoveryService {
    /// The use case over `port`.
    #[must_use]
    pub fn new(port: Arc<dyn RecoveryPort>) -> Self {
        Self { port }
    }

    /// Look at every recording in `directory`, leaving the files in
    /// `in_progress` alone, and describe what was found.
    pub fn scan(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
    ) -> Result<RecoveryReport, RecoveryError> {
        self.port
            .scan(directory, in_progress)
            .map(RecoveryReport::from_scan)
    }

    /// Repair each of `sessions`, one after the other, and validate each
    /// copy written. Nothing is ever removed. Once `cancel` fires, the
    /// sessions not started are reported as cancelled.
    pub fn repair(
        &self,
        sessions: &[&SessionScan],
        extent: RepairExtent,
        cancel: &CancellationToken,
    ) -> Vec<RepairResult> {
        self.repair_reporting(sessions, extent, cancel, &|_, _| {})
    }

    /// [`RecoveryService::repair`], telling `progress` how far the repair
    /// and then the validation of each session got, with the index of the
    /// session in `sessions` (ADR-0073). Reports come on the calling
    /// thread; cancelling `cancel` from inside one stops the step at its
    /// next chunk, and the sessions not started yet.
    pub fn repair_reporting(
        &self,
        sessions: &[&SessionScan],
        extent: RepairExtent,
        cancel: &CancellationToken,
        progress: &dyn Fn(usize, RecoveryProgress),
    ) -> Vec<RepairResult> {
        sessions
            .iter()
            .enumerate()
            .map(|(index, session)| {
                let report = |step: RecoveryProgress| progress(index, step);
                let repair = if cancel.is_cancelled() {
                    Err(RecoveryError::Cancelled)
                } else {
                    self.port.repair_reporting(session, extent, cancel, &report)
                };
                let validation = repair.as_ref().ok().map(|output| {
                    self.port
                        .validate_reporting(session, &output.output, cancel, &report)
                });
                RepairResult {
                    media: session.media.clone(),
                    repair,
                    validation,
                }
            })
            .collect()
    }

    /// Repair `session` into `folder` instead of next to it, and validate
    /// the copy written (ADR-0344).
    pub fn repair_into(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> RepairResult {
        let repair = self.port.repair_into(session, extent, folder, cancel);
        let validation = repair
            .as_ref()
            .ok()
            .map(|output| self.port.validate(session, &output.output, cancel));
        RepairResult {
            media: session.media.clone(),
            repair,
            validation,
        }
    }

    /// The files of `folder` named as repaired copies of `session`.
    #[must_use]
    pub fn copies_in(&self, session: &SessionScan, folder: &Path) -> Vec<PathBuf> {
        self.port.copies_in(session, folder)
    }

    /// Check `output`, a repaired copy of `session`, against the
    /// recording.
    pub fn validate(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
    ) -> Result<Validation, RecoveryError> {
        self.port.validate(session, output, cancel)
    }

    /// [`RecoveryService::validate`], telling `progress` how far it got.
    pub fn validate_reporting(
        &self,
        session: &SessionScan,
        output: &Path,
        cancel: &CancellationToken,
        progress: ProgressReport<'_>,
    ) -> Result<Validation, RecoveryError> {
        self.port
            .validate_reporting(session, output, cancel, progress)
    }

    /// Check that a `Whole` recording can be kept as it is. A passing
    /// validation lets [`RecoveryService::discard`] remove its journal
    /// only.
    pub fn keep_as_is(
        &self,
        session: &SessionScan,
        cancel: &CancellationToken,
    ) -> Result<Validation, RecoveryError> {
        self.port.validate(session, &session.media, cancel)
    }

    /// Remove the recording of `session` and its journal (only the journal
    /// for a validation in place), keeping the validated file. Refused
    /// unless `validation` passed and is about this recording; the port
    /// refuses as well unless it made that validation itself and nothing
    /// changed since.
    pub fn discard(
        &self,
        session: &SessionScan,
        validation: &Validation,
    ) -> Result<Discarded, RecoveryError> {
        if !validation.passed || validation.media != session.media {
            return Err(RecoveryError::NotValidated {
                name: session.media_name(),
            });
        }
        self.port.discard(session, validation)
    }

    /// Dismiss the `Unrecoverable` recording of `session`: a marker next
    /// to it makes later scans report it as dismissed while it and its
    /// journal stay as they are (ADR-0126). Nothing is removed. Returns
    /// the marker.
    pub fn dismiss(&self, session: &SessionScan) -> Result<PathBuf, RecoveryError> {
        if !matches!(session.status, SessionStatus::Unrecoverable(_)) {
            return Err(RecoveryError::NotDismissable {
                name: session.media_name(),
                status: session.status,
            });
        }
        self.port.dismiss(session)
    }
}

/// What a repair of one recording gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairResult {
    /// The recording.
    pub media: PathBuf,
    /// The copy written, or why there is none.
    pub repair: Result<RepairOutput, RecoveryError>,
    /// The check of the copy, when one was written.
    pub validation: Option<Result<Validation, RecoveryError>>,
}

impl RepairResult {
    /// A copy was written and passed its validation.
    #[must_use]
    pub fn succeeded(&self) -> bool {
        self.repair.is_ok() && self.passing_validation().is_some()
    }

    /// The validation of the copy, when it passed: what
    /// [`RecoveryService::discard`] needs.
    #[must_use]
    pub fn passing_validation(&self) -> Option<&Validation> {
        match &self.validation {
            Some(Ok(validation)) if validation.passed => Some(validation),
            _ => None,
        }
    }
}

impl fmt::Display for RepairResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let media = display_name(&self.media);
        let output = match &self.repair {
            Ok(output) => output,
            Err(error) => return write!(f, "\"{media}\" was not repaired: {error}."),
        };
        write!(
            f,
            "\"{media}\" was copied to \"{}\" ({}).",
            display_name(&output.output),
            amount(&output.content)
        )?;
        if !output.removed_leftovers.is_empty() {
            write!(
                f,
                " {} unfinished {} of an earlier repair {} removed first.",
                output.removed_leftovers.len(),
                plural(output.removed_leftovers.len(), "file", "files"),
                plural(output.removed_leftovers.len(), "was", "were"),
            )?;
        }
        match &self.validation {
            Some(Ok(validation)) => write!(f, " {validation}"),
            Some(Err(error)) => write!(f, " The copy could not be checked: {error}."),
            None => Ok(()),
        }
    }
}

/// Everything a scan found, in plain words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    /// The folder scanned.
    pub directory: PathBuf,
    /// Each recording, sorted by file name.
    pub sessions: Vec<SessionReport>,
    /// Unfinished repair files that belong to no recording; never removed.
    pub orphan_leftovers: Vec<PathBuf>,
}

impl RecoveryReport {
    /// Describe a scan.
    #[must_use]
    pub fn from_scan(scan: RecoveryScan) -> Self {
        Self {
            directory: scan.directory,
            sessions: scan
                .sessions
                .into_iter()
                .map(SessionReport::from_scan)
                .collect(),
            orphan_leftovers: scan.orphan_leftovers,
        }
    }

    /// Whether anything should be shown to the user.
    #[must_use]
    pub fn needs_attention(&self) -> bool {
        !self.orphan_leftovers.is_empty()
            || self.sessions.iter().any(|session| session.needs_attention)
    }

    /// The recordings that should be shown to the user.
    pub fn attention(&self) -> impl Iterator<Item = &SessionReport> {
        self.sessions
            .iter()
            .filter(|session| session.needs_attention)
    }

    /// The recordings a repair can copy to a new file.
    pub fn repairable(&self) -> impl Iterator<Item = &SessionScan> {
        self.sessions
            .iter()
            .map(|session| &session.scan)
            .filter(|scan| scan.status.is_repairable())
    }
}

impl fmt::Display for RecoveryReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let attention = self.attention().count();
        write!(
            f,
            "The folder \"{}\" holds {} {}",
            display_name(&self.directory),
            self.sessions.len(),
            plural(self.sessions.len(), "recording", "recordings"),
        )?;
        if attention == 0 {
            writeln!(f, "; none needs attention.")?;
        } else {
            writeln!(
                f,
                "; {attention} {} attention.",
                plural(attention, "needs", "need")
            )?;
        }
        for session in &self.sessions {
            if session.needs_attention {
                write!(f, "\n{session}")?;
            } else {
                writeln!(f, "- {}", session.found)?;
            }
        }
        if !self.orphan_leftovers.is_empty() {
            let names: Vec<String> = self
                .orphan_leftovers
                .iter()
                .map(|path| format!("\"{}\"", display_name(path)))
                .collect();
            writeln!(
                f,
                "\nUnfinished repair files of no recording were left alone: {}.",
                names.join(", ")
            )?;
        }
        Ok(())
    }
}

/// One recording, in plain words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionReport {
    /// What the scan found.
    pub scan: SessionScan,
    /// One sentence saying what the recording is.
    pub found: String,
    /// What a repair keeps, when anything.
    pub recovered: Option<String>,
    /// What the journal confirms as saved to disk.
    pub confirmed: Option<String>,
    /// What is known to be lost.
    pub lost: Option<String>,
    /// The repaired copies made earlier.
    pub outputs: Option<String>,
    /// Every problem, one sentence each.
    pub problems: Vec<String>,
    /// Whether the user should look at it: a recording that was not
    /// stopped cleanly (it has a journal and is not clean), or one that
    /// can be repaired. Never a recording in progress, nor one the user
    /// dismissed (ADR-0126), nor one stopped cleanly whose file is no
    /// longer there: the user moved, renamed or deleted it, and only its
    /// journal stayed.
    pub needs_attention: bool,
}

impl SessionReport {
    /// Describe one recording.
    #[must_use]
    pub fn from_scan(scan: SessionScan) -> Self {
        let status = scan.status;
        let repairable = status.is_repairable();
        let needs_attention = status != SessionStatus::InProgress
            && !scan.dismissal.is_dismissed()
            && !taken_away(&scan)
            && ((scan.journal.is_some() && status != SessionStatus::Clean)
                || status == SessionStatus::Recoverable);
        let names: Vec<String> = scan
            .outputs
            .iter()
            .map(|path| format!("\"{}\"", display_name(path)))
            .collect();
        Self {
            found: found(&scan),
            recovered: scan
                .recoverable
                .as_ref()
                .filter(|_| repairable)
                .map(|content| format!("Can be kept: {}.", amount(content))),
            confirmed: scan
                .confirmed
                .as_ref()
                .filter(|_| repairable)
                .map(|content| {
                    format!(
                        "Confirmed as saved to disk: {}.",
                        plain_duration(content.duration)
                    )
                }),
            lost: scan.lost.as_ref().map(lost),
            outputs: (!names.is_empty())
                .then(|| format!("Repaired copies made earlier: {}.", names.join(", "))),
            problems: scan.problems.iter().map(ToString::to_string).collect(),
            needs_attention,
            scan,
        }
    }
}

/// Whether `scan` is a recording stopped cleanly, as its journal says,
/// whose file is not there any more.
fn taken_away(scan: &SessionScan) -> bool {
    scan.status == SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing)
        && matches!(
            scan.journal_finding,
            JournalFinding::Valid {
                finalized: true,
                ..
            }
        )
}

impl fmt::Display for SessionReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.found)?;
        for line in [&self.recovered, &self.confirmed, &self.lost, &self.outputs]
            .into_iter()
            .flatten()
        {
            writeln!(f, "  {line}")?;
        }
        for problem in &self.problems {
            writeln!(f, "  - {problem}")?;
        }
        Ok(())
    }
}

fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 {
        one
    } else {
        many
    }
}

/// `1 min 05 s in 33 fragments, 12.3 MB`: the media time held, without
/// what damaged fragments left out.
fn amount(content: &Content) -> String {
    format!(
        "{} in {} {}, {}",
        plain_duration(content.held()),
        content.fragments,
        if content.fragments == 1 {
            "fragment"
        } else {
            "fragments"
        },
        plain_bytes(content.bytes)
    )
}

fn found(scan: &SessionScan) -> String {
    let name = scan.media_name();
    match scan.status {
        SessionStatus::Clean if scan.journal.is_some() => {
            format!("\"{name}\" was stopped cleanly and is complete.")
        }
        SessionStatus::Clean => format!("\"{name}\" is complete."),
        SessionStatus::Whole => format!(
            "\"{name}\" is complete, but it was not stopped cleanly; it can be kept as it is."
        ),
        SessionStatus::Recoverable => format!(
            "\"{name}\" was interrupted; its complete fragments can be copied to a new file."
        ),
        SessionStatus::Unrecoverable(reason) if scan.dismissal.is_dismissed() => format!(
            "\"{name}\" cannot be recovered: {reason}. It was dismissed and is no longer listed."
        ),
        SessionStatus::Unrecoverable(reason) => {
            format!("\"{name}\" cannot be recovered: {reason}.")
        }
        SessionStatus::NewerVersion { .. } => {
            format!("\"{name}\" was recorded by a newer version of Open Record and was left alone.")
        }
        SessionStatus::InProgress => format!("\"{name}\" is being recorded and was not checked."),
        SessionStatus::NotARecording => {
            format!("\"{name}\" is not an Open Record recording and was ignored.")
        }
    }
}

fn lost(lost: &LostTail) -> String {
    let what = match (lost.at_least, lost.bytes_after_prefix) {
        (Some(at_least), 0) => format!("Lost: at least {}.", plain_duration(at_least)),
        (Some(at_least), bytes) => format!(
            "Lost: at least {}, in the last {} of the file.",
            plain_duration(at_least),
            plain_bytes(bytes)
        ),
        (None, bytes) => format!(
            "Lost: the last {} of the file; how long they lasted is unknown.",
            plain_bytes(bytes)
        ),
    };
    format!("{what} Frames still being encoded at the crash never reached the file.")
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;
    use crate::cancellation::cancellation_pair;
    use crate::ports::recovery::{
        Dismissal, Fingerprints, LostBasis, RecoveryPhase, RecoveryProblem, StopReason,
        TrackContent, TrackKind, ValidationMismatch,
    };

    const DIR: &str = "/home/someone/Private Videos";

    fn content(fragments: u64) -> Content {
        Content {
            left_out: Duration::ZERO,
            bytes: 10_000 * fragments,
            fragments,
            samples: 30 * fragments,
            duration: Duration::from_secs(fragments),
            tracks: vec![TrackContent {
                track_id: 1,
                kind: TrackKind::Video,
                codec: "av01".into(),
                samples: 30 * fragments,
                duration: Duration::from_secs(fragments),
            }],
        }
    }

    fn session(name: &str, status: SessionStatus, journal: bool) -> SessionScan {
        let media = Path::new(DIR).join(name);
        SessionScan {
            journal: journal.then(|| Path::new(DIR).join(format!("{name}.orjournal"))),
            media,
            status,
            journal_finding: if journal {
                JournalFinding::Valid {
                    finalized: status == SessionStatus::Clean,
                    damaged_record: false,
                }
            } else {
                JournalFinding::Missing
            },
            fingerprints: Fingerprints::default(),
            recoverable: status.is_repairable().then(|| content(65)),
            confirmed: status.is_repairable().then(|| content(62)),
            stop: None,
            lost: None,
            outputs: Vec::new(),
            leftovers: Vec::new(),
            recently_modified: false,
            problems: Vec::new(),
            dismissal: Dismissal::None,
        }
    }

    /// A port that logs its calls and answers as told.
    #[derive(Default)]
    struct FakePort {
        calls: Mutex<Vec<String>>,
        scan: Option<RecoveryScan>,
        /// Names whose repair fails.
        failing: Vec<String>,
        /// Validations fail.
        mismatch: bool,
    }

    impl FakePort {
        fn log(&self, call: &str, path: &Path) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("{call} {}", display_name(path)));
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl RecoveryPort for FakePort {
        fn scan(
            &self,
            directory: &Path,
            _in_progress: &[PathBuf],
        ) -> Result<RecoveryScan, RecoveryError> {
            self.log("scan", directory);
            Ok(self.scan.clone().unwrap_or_default())
        }

        fn repair(
            &self,
            session: &SessionScan,
            extent: RepairExtent,
            _cancel: &CancellationToken,
        ) -> Result<RepairOutput, RecoveryError> {
            self.log("repair", &session.media);
            let name = session.media_name();
            if self.failing.contains(&name) {
                return Err(RecoveryError::InsufficientSpace {
                    needed: 300_000_000,
                    available: 1_000,
                });
            }
            Ok(RepairOutput {
                media: session.media.clone(),
                output: session.media.with_extension("recovered.mp4"),
                content: session.recoverable.clone().unwrap(),
                extent,
                removed_leftovers: Vec::new(),
            })
        }

        fn validate(
            &self,
            session: &SessionScan,
            output: &Path,
            _cancel: &CancellationToken,
        ) -> Result<Validation, RecoveryError> {
            self.log("validate", output);
            Ok(Validation {
                media: session.media.clone(),
                output: output.to_path_buf(),
                in_place: output == session.media,
                passed: !self.mismatch,
                expected: session.recoverable.clone(),
                found: session.recoverable.clone(),
                complete: true,
                mismatches: if self.mismatch {
                    vec![ValidationMismatch::Bytes { offset: 812 }]
                } else {
                    Vec::new()
                },
            })
        }

        fn repair_reporting(
            &self,
            session: &SessionScan,
            extent: RepairExtent,
            cancel: &CancellationToken,
            progress: ProgressReport<'_>,
        ) -> Result<RepairOutput, RecoveryError> {
            for done in [0, 50, 100] {
                progress(RecoveryProgress {
                    phase: RecoveryPhase::Repair,
                    done,
                    total: 100,
                });
            }
            if cancel.is_cancelled() {
                return Err(RecoveryError::Cancelled);
            }
            self.repair(session, extent, cancel)
        }

        fn discard(
            &self,
            session: &SessionScan,
            validation: &Validation,
        ) -> Result<Discarded, RecoveryError> {
            self.log("discard", &session.media);
            Ok(Discarded {
                removed: vec![session.media.clone()],
                kept: vec![validation.output.clone()],
            })
        }
    }

    fn service(port: FakePort) -> (RecoveryService, Arc<FakePort>) {
        let port = Arc::new(port);
        (RecoveryService::new(Arc::clone(&port) as _), port)
    }

    #[test]
    fn repair_validates_every_copy_and_never_discards() {
        let (service, port) = service(FakePort {
            failing: vec!["b.mp4".into()],
            ..FakePort::default()
        });
        let a = session("a.mp4", SessionStatus::Recoverable, true);
        let b = session("b.mp4", SessionStatus::Recoverable, true);
        let c = session("c.mp4", SessionStatus::Whole, true);
        let (_canceller, cancel) = cancellation_pair();
        let results = service.repair(&[&a, &b, &c], RepairExtent::AllComplete, &cancel);
        assert_eq!(
            port.calls(),
            [
                "repair a.mp4",
                "validate a.recovered.mp4",
                "repair b.mp4",
                "repair c.mp4",
                "validate c.recovered.mp4"
            ]
        );
        assert!(results[0].succeeded() && !results[1].succeeded() && results[2].succeeded());
        assert_eq!(results[1].validation, None);
        assert_eq!(
            results[0].to_string(),
            "\"a.mp4\" was copied to \"a.recovered.mp4\" (1 min 05 s in 65 fragments, 650 KB). \
             The repaired copy \"a.recovered.mp4\" (1 min 05 s) matches \"a.mp4\" byte for byte."
        );
        assert_eq!(
            results[1].to_string(),
            "\"b.mp4\" was not repaired: not enough free space: the copy needs 300 MB with its \
             safety margin, 1.0 KB are free."
        );
    }

    #[test]
    fn a_failed_validation_is_reported_and_nothing_is_discarded() {
        let (service, port) = service(FakePort {
            mismatch: true,
            ..FakePort::default()
        });
        let a = session("a.mp4", SessionStatus::Recoverable, true);
        let (_canceller, cancel) = cancellation_pair();
        let results = service.repair(&[&a], RepairExtent::AllComplete, &cancel);
        assert!(!results[0].succeeded());
        assert_eq!(results[0].passing_validation(), None);
        assert!(results[0].to_string().ends_with(
            "The repaired copy \"a.recovered.mp4\" failed its check. The copy differs from the \
             recording at byte 812."
        ));
        let Some(Ok(failed)) = &results[0].validation else {
            panic!("no validation");
        };
        assert_eq!(
            service.discard(&a, failed),
            Err(RecoveryError::NotValidated {
                name: "a.mp4".into()
            })
        );
        assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
    }

    #[test]
    fn discard_needs_a_passing_validation_of_the_same_recording() {
        let (service, port) = service(FakePort::default());
        let a = session("a.mp4", SessionStatus::Recoverable, true);
        let b = session("b.mp4", SessionStatus::Recoverable, true);
        let (_canceller, cancel) = cancellation_pair();
        let validation = service
            .validate(&a, &Path::new(DIR).join("a.recovered.mp4"), &cancel)
            .unwrap();
        // Another recording's validation.
        assert_eq!(
            service.discard(&b, &validation),
            Err(RecoveryError::NotValidated {
                name: "b.mp4".into()
            })
        );
        assert_eq!(port.calls(), ["validate a.recovered.mp4"]);
        let discarded = service.discard(&a, &validation).unwrap();
        assert_eq!(discarded.kept, vec![Path::new(DIR).join("a.recovered.mp4")]);
        assert_eq!(port.calls(), ["validate a.recovered.mp4", "discard a.mp4"]);

        // Kept as it is: validated in place.
        let whole = session("w.mp4", SessionStatus::Whole, true);
        let kept = service.keep_as_is(&whole, &cancel).unwrap();
        assert!(kept.in_place && kept.passed);
        assert_eq!(port.calls().last().unwrap(), "validate w.mp4");
    }

    #[test]
    fn progress_names_the_session_and_a_cancel_from_it_stops_the_rest() {
        let (service, port) = service(FakePort::default());
        let a = session("a.mp4", SessionStatus::Recoverable, true);
        let b = session("b.mp4", SessionStatus::Recoverable, true);
        let c = session("c.mp4", SessionStatus::Recoverable, true);
        let (_canceller, cancel) = cancellation_pair();
        let seen = Mutex::new(Vec::new());
        let results = service.repair_reporting(
            &[&a, &b],
            RepairExtent::AllComplete,
            &cancel,
            &|index, progress| seen.lock().unwrap().push((index, progress.done)),
        );
        assert!(results.iter().all(RepairResult::succeeded));
        // The fake reports its repairs only; its validations report
        // nothing, as an adapter without progress does.
        assert_eq!(
            *seen.lock().unwrap(),
            [(0, 0), (0, 50), (0, 100), (1, 0), (1, 50), (1, 100)]
        );

        // Cancelled from inside a report of the first session: it stops,
        // and the others are not started.
        let (canceller, cancel) = cancellation_pair();
        let canceller = Mutex::new(Some(canceller));
        let results = service.repair_reporting(
            &[&c, &a],
            RepairExtent::AllComplete,
            &cancel,
            &|_, progress| {
                if progress.done >= 50 {
                    if let Some(canceller) = canceller.lock().unwrap().take() {
                        canceller.cancel();
                    }
                }
            },
        );
        assert_eq!(results[0].repair, Err(RecoveryError::Cancelled));
        assert_eq!(results[1].repair, Err(RecoveryError::Cancelled));
        assert!(!port.calls().iter().any(|call| call.ends_with("c.mp4")));
        assert_eq!(
            RecoveryProgress {
                phase: RecoveryPhase::Repair,
                done: 1,
                total: 3
            }
            .per_mille(),
            333
        );
    }

    #[test]
    fn a_cancelled_repair_starts_nothing_more() {
        let (service, port) = service(FakePort::default());
        let a = session("a.mp4", SessionStatus::Recoverable, true);
        let (canceller, cancel) = cancellation_pair();
        canceller.cancel();
        let results = service.repair(&[&a], RepairExtent::ConfirmedOnly, &cancel);
        assert_eq!(results[0].repair, Err(RecoveryError::Cancelled));
        assert_eq!(port.calls(), Vec::<String>::new());
    }

    fn scan_of(sessions: Vec<SessionScan>) -> RecoveryScan {
        RecoveryScan {
            directory: PathBuf::from(DIR),
            sessions,
            orphan_leftovers: vec![Path::new(DIR).join("gone.recovered.mp4.orpartial")],
            unreadable_folders: Vec::new(),
        }
    }

    #[test]
    fn the_report_says_what_needs_attention_in_plain_words() {
        let mut cut = session("cut.mp4", SessionStatus::Recoverable, true);
        cut.lost = Some(LostTail {
            bytes_after_prefix: 412_000,
            at_least: Some(Duration::from_millis(1_800)),
            basis: LostBasis::CutFragmentHeader,
        });
        cut.stop = Some(StopReason::Cut);
        cut.problems = vec![
            RecoveryProblem::Truncated { bytes: 412_000 },
            RecoveryProblem::NotConfirmed {
                duration: Duration::from_secs(3),
            },
        ];
        cut.outputs = vec![Path::new(DIR).join("cut.recovered.mp4")];
        let sessions = vec![
            session("clean.mp4", SessionStatus::Clean, true),
            cut,
            session(
                "empty.mp4",
                SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
                true,
            ),
            session("live.mp4", SessionStatus::InProgress, true),
            session("lone.mp4", SessionStatus::Clean, false),
            session("other.mp4", SessionStatus::NotARecording, false),
            session("whole.mp4", SessionStatus::Whole, true),
        ];
        let (service, _) = service(FakePort {
            scan: Some(scan_of(sessions)),
            ..FakePort::default()
        });
        let report = service.scan(Path::new(DIR), &[]).unwrap();
        let attention: Vec<String> = report
            .attention()
            .map(|session| session.scan.media_name())
            .collect();
        assert_eq!(attention, ["cut.mp4", "empty.mp4", "whole.mp4"]);
        assert!(report.needs_attention());
        let repairable: Vec<String> = report.repairable().map(SessionScan::media_name).collect();
        assert_eq!(repairable, ["cut.mp4", "whole.mp4"]);
        assert_eq!(
            report.to_string(),
            "The folder \"Private Videos\" holds 7 recordings; 3 need attention.
- \"clean.mp4\" was stopped cleanly and is complete.

\"cut.mp4\" was interrupted; its complete fragments can be copied to a new file.
  Can be kept: 1 min 05 s in 65 fragments, 650 KB.
  Confirmed as saved to disk: 1 min 02 s.
  Lost: at least 1.8 s, in the last 412 KB of the file. Frames still being encoded at the \
             crash never reached the file.
  Repaired copies made earlier: \"cut.recovered.mp4\".
  - The file ends in the middle of a fragment: the last 412 KB were not complete.
  - The last 3.0 s were written but not confirmed as saved to disk; they may show damage \
             if the computer lost power.

\"empty.mp4\" cannot be recovered: the file is empty.
- \"live.mp4\" is being recorded and was not checked.
- \"lone.mp4\" is complete.
- \"other.mp4\" is not an Open Record recording and was ignored.

\"whole.mp4\" is complete, but it was not stopped cleanly; it can be kept as it is.
  Can be kept: 1 min 05 s in 65 fragments, 650 KB.
  Confirmed as saved to disk: 1 min 02 s.

Unfinished repair files of no recording were left alone: \"gone.recovered.mp4.orpartial\".
"
        );
    }

    #[test]
    fn report_texts_name_files_only() {
        let mut cut = session("cut.mp4", SessionStatus::Recoverable, true);
        cut.problems = vec![RecoveryProblem::MediaUnreadable {
            kind: io::ErrorKind::PermissionDenied,
        }];
        let (service, _) = service(FakePort {
            scan: Some(scan_of(vec![cut.clone()])),
            failing: vec!["cut.mp4".into()],
            ..FakePort::default()
        });
        let report = service.scan(Path::new(DIR), &[]).unwrap();
        let (_canceller, cancel) = cancellation_pair();
        let mut texts = vec![report.to_string()];
        texts.extend(
            service
                .repair(&[&cut], RepairExtent::AllComplete, &cancel)
                .iter()
                .map(ToString::to_string),
        );
        let good = session("good.mp4", SessionStatus::Recoverable, true);
        texts.extend(
            service
                .repair(&[&good], RepairExtent::AllComplete, &cancel)
                .iter()
                .map(ToString::to_string),
        );
        for text in texts {
            assert!(!text.contains("someone"), "{text}");
            assert!(!text.contains('/') && !text.contains('\\'), "{text}");
        }
    }
    #[test]
    fn a_finished_recording_the_user_moved_needs_no_attention() {
        let missing = SessionStatus::Unrecoverable(UnrecoverableReason::MediaMissing);
        let mut moved = session("moved.mp4", missing, true);
        moved.journal_finding = JournalFinding::Valid {
            finalized: true,
            damaged_record: false,
        };
        // Its journal never got its last record: the file of a recording
        // cut short is gone, which the user is told.
        let lost = session("lost.mp4", missing, true);
        let (service, _) = service(FakePort {
            scan: Some(scan_of(vec![moved, lost])),
            ..FakePort::default()
        });
        let report = service.scan(Path::new(DIR), &[]).unwrap();
        let attention: Vec<String> = report
            .attention()
            .map(|session| session.scan.media_name())
            .collect();
        assert_eq!(attention, ["lost.mp4"]);
    }

    #[test]
    fn a_dismissed_recording_is_reported_as_such_and_needs_no_attention() {
        let empty = SessionStatus::Unrecoverable(UnrecoverableReason::Empty);
        let mut dismissed = session("dismissed.mp4", empty, true);
        dismissed.dismissal = Dismissal::Dismissed;
        let mut outdated = session("outdated.mp4", empty, true);
        outdated.dismissal = Dismissal::Outdated;
        outdated.problems = vec![RecoveryProblem::DismissalOutdated];
        let mut unreadable = session("unreadable.mp4", empty, true);
        unreadable.dismissal = Dismissal::Unreadable;
        unreadable.problems = vec![RecoveryProblem::DismissalIgnored];
        let (service, _) = service(FakePort {
            scan: Some(RecoveryScan {
                orphan_leftovers: Vec::new(),
                ..scan_of(vec![dismissed, outdated, unreadable])
            }),
            ..FakePort::default()
        });
        let report = service.scan(Path::new(DIR), &[]).unwrap();
        let attention: Vec<String> = report
            .attention()
            .map(|session| session.scan.media_name())
            .collect();
        assert_eq!(attention, ["outdated.mp4", "unreadable.mp4"]);
        assert_eq!(
            report.to_string(),
            "The folder \"Private Videos\" holds 3 recordings; 2 need attention.
- \"dismissed.mp4\" cannot be recovered: the file is empty. It was dismissed and is no \
             longer listed.

\"outdated.mp4\" cannot be recovered: the file is empty.
  - It was dismissed earlier, but it changed since or can be recovered now, so it is listed \
             again.

\"unreadable.mp4\" cannot be recovered: the file is empty.
  - A note that it was dismissed earlier could not be read, so it is listed again.
"
        );
    }

    #[test]
    fn only_an_unrecoverable_recording_is_dismissed_and_the_port_decides_how() {
        let (service, _) = service(FakePort::default());
        for status in [
            SessionStatus::Recoverable,
            SessionStatus::Whole,
            SessionStatus::Clean,
            SessionStatus::InProgress,
            SessionStatus::NewerVersion { version: 9 },
        ] {
            let listed = session("a.mp4", status, true);
            assert_eq!(
                service.dismiss(&listed),
                Err(RecoveryError::NotDismissable {
                    name: "a.mp4".into(),
                    status
                })
            );
        }
        // The fake port has no markers: the trait's default refuses.
        let empty = session(
            "empty.mp4",
            SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
            true,
        );
        assert_eq!(
            service.dismiss(&empty),
            Err(RecoveryError::DismissUnsupported)
        );
        assert_eq!(
            RecoveryError::NotDismissable {
                name: "a.mp4".into(),
                status: SessionStatus::Whole
            }
            .to_string(),
            "\"a.mp4\" cannot be dismissed: it is complete but was not stopped cleanly"
        );
    }
}
