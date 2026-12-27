//! Tests of the recovery report's use case, over a recovery port and a
//! list of outputs in progress that are both fakes.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::cancellation::CancellationToken;
use crate::ports::recovery::{
    Content, Discarded, Dismissal, FileFingerprint, Fingerprints, JournalFinding, LostBasis,
    LostTail, RecoveryProblem, RecoveryScan, StopReason, TrackContent, TrackKind,
    UnrecoverableReason, ValidationMismatch,
};
use crate::ports::startup_recovery::{CopiesFolderProblem, OutputsInProgress};

const DIR: &str = "/home/someone/Videos/Open Record";
/// Bytes of a cut recording after its last complete fragment.
const CUT_TAIL: u64 = 85_000;

fn path(name: &str) -> PathBuf {
    Path::new(DIR).join(name)
}

/// `fragments` fragments of 2 s.
fn content(fragments: u64) -> Content {
    Content {
        left_out: Duration::ZERO,
        bytes: 1_000 + 100_000 * fragments,
        fragments,
        samples: 60 * fragments,
        duration: Duration::from_secs(2 * fragments),
        tracks: vec![TrackContent {
            track_id: 1,
            kind: TrackKind::Video,
            codec: "avc1".into(),
            samples: 60 * fragments,
            duration: Duration::from_secs(2 * fragments),
        }],
    }
}

/// A recording with a journal, as the scanner reports it.
fn session(name: &str, status: SessionStatus) -> SessionScan {
    let repairable = status.is_repairable();
    let cut = status == SessionStatus::Recoverable;
    let recoverable = repairable.then(|| content(3));
    let len =
        recoverable.as_ref().map_or(0, |content| content.bytes) + if cut { CUT_TAIL } else { 0 };
    SessionScan {
        media: path(name),
        journal: Some(path(&format!("{name}.orjournal"))),
        status,
        journal_finding: JournalFinding::Valid {
            finalized: status == SessionStatus::Clean,
            damaged_record: false,
        },
        fingerprints: Fingerprints {
            media: Some(FileFingerprint {
                len,
                modified: None,
            }),
            journal: None,
        },
        confirmed: recoverable.clone(),
        recoverable,
        stop: cut.then_some(StopReason::Cut),
        lost: cut.then_some(LostTail {
            bytes_after_prefix: CUT_TAIL,
            at_least: Some(Duration::from_millis(300)),
            basis: LostBasis::CutFragmentHeader,
        }),
        outputs: Vec::new(),
        leftovers: Vec::new(),
        recently_modified: false,
        problems: Vec::new(),
        dismissal: Dismissal::None,
    }
}

fn scan_of(sessions: Vec<SessionScan>) -> RecoveryScan {
    RecoveryScan {
        directory: PathBuf::from(DIR),
        sessions,
        orphan_leftovers: Vec::new(),
        unreadable_folders: Vec::new(),
    }
}

/// A clean recording, an interrupted one, a whole one not stopped cleanly
/// and an empty one, with an unfinished repair file of no recording.
fn folder() -> RecoveryScan {
    RecoveryScan {
        orphan_leftovers: vec![path("gone.recovered.mp4.orpartial")],
        ..scan_of(vec![
            session("clean.mp4", SessionStatus::Clean),
            session("cut.mp4", SessionStatus::Recoverable),
            session(
                "empty.mp4",
                SessionStatus::Unrecoverable(UnrecoverableReason::Empty),
            ),
            session("whole.mp4", SessionStatus::Whole),
        ])
    }
}

/// The outputs in progress, changed by the tests.
#[derive(Default)]
struct Outputs(Mutex<OutputsInProgress>);

impl Outputs {
    fn start(&self, file: PathBuf) {
        let mut outputs = self.0.lock().unwrap();
        outputs.generation += 1;
        outputs.files.push(file);
    }

    fn bump(&self) {
        self.0.lock().unwrap().generation += 1;
    }
}

impl ActiveOutputs for Outputs {
    fn in_progress(&self) -> OutputsInProgress {
        self.0.lock().unwrap().clone()
    }
}

/// How the fake checks a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Check {
    /// Passes and holds every complete fragment.
    #[default]
    Pass,
    /// Passes and holds two fragments only.
    PassPartOnly,
    /// Differs from the recording.
    Fail,
}

/// A recovery port that logs its calls and answers as told.
#[derive(Default)]
struct Port {
    calls: Mutex<Vec<String>>,
    /// Answers to the scans in turn; the last one repeats.
    scans: Mutex<VecDeque<Result<RecoveryScan, RecoveryError>>>,
    /// Run inside each scan.
    during_scan: Option<Arc<Outputs>>,
    /// Starts `live.mp4` during the first scan only.
    start_once: bool,
    repair_error: Option<RecoveryError>,
    check: Check,
    discard_errors: Mutex<VecDeque<RecoveryError>>,
    /// When set, a repair waits for a message.
    gate: Option<Mutex<mpsc::Receiver<()>>>,
    /// Copies of the confirmed part only, which their check finds partial.
    confirmed_copies: Mutex<Vec<PathBuf>>,
    /// Answers to the dismissals in turn; none left means success.
    dismiss_errors: Mutex<VecDeque<RecoveryError>>,
    /// Why the folder chosen for copies takes none.
    folder_error: Option<RecoveryError>,
    /// The copies in the folder chosen for them.
    in_folder: Vec<PathBuf>,
}

impl Port {
    fn answering(scan: RecoveryScan) -> Self {
        Self {
            scans: Mutex::new(VecDeque::from([Ok(scan)])),
            ..Self::default()
        }
    }

    fn log(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

fn names(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| display_name(path))
        .collect::<Vec<_>>()
        .join(",")
}

impl RecoveryPort for Port {
    fn scan(
        &self,
        directory: &Path,
        in_progress: &[PathBuf],
    ) -> Result<RecoveryScan, RecoveryError> {
        assert_eq!(directory, Path::new(DIR));
        self.log(format!("scan [{}]", names(in_progress)));
        if let Some(outputs) = &self.during_scan {
            if self.start_once {
                if self.calls().len() == 1 {
                    outputs.start(path("live.mp4"));
                }
            } else {
                outputs.bump();
            }
        }
        let mut scans = self.scans.lock().unwrap();
        if scans.len() > 1 {
            scans.pop_front().unwrap()
        } else {
            scans
                .front()
                .cloned()
                .unwrap_or_else(|| Ok(scan_of(Vec::new())))
        }
    }

    fn repair(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        _cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        let confirmed_only = extent == RepairExtent::ConfirmedOnly;
        let call = if confirmed_only {
            "repair-confirmed"
        } else {
            "repair"
        };
        self.log(format!("{call} {}", session.media_name()));
        if let Some(gate) = &self.gate {
            gate.lock().unwrap().recv().unwrap();
        }
        if let Some(error) = &self.repair_error {
            return Err(error.clone());
        }
        let stem = session.media_name().trim_end_matches(".mp4").to_owned();
        let output = path(&format!("{stem}.recovered.mp4"));
        if confirmed_only {
            self.confirmed_copies.lock().unwrap().push(output.clone());
        }
        Ok(RepairOutput {
            media: session.media.clone(),
            output,
            content: if confirmed_only {
                session.confirmed.clone().unwrap()
            } else if self.check == Check::PassPartOnly {
                content(2)
            } else {
                session.recoverable.clone().unwrap()
            },
            extent,
            removed_leftovers: Vec::new(),
        })
    }

    fn repair_into(
        &self,
        session: &SessionScan,
        extent: RepairExtent,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> Result<RepairOutput, RecoveryError> {
        if let Some(error) = &self.folder_error {
            self.log(format!("refused {}", display_name(folder)));
            return Err(error.clone());
        }
        self.log(format!("into {}", display_name(folder)));
        let output = self.repair(session, extent, cancel)?;
        Ok(RepairOutput {
            output: folder.join(output.output.file_name().unwrap()),
            ..output
        })
    }

    fn copies_in(&self, _session: &SessionScan, folder: &Path) -> Vec<PathBuf> {
        self.log(format!("look in {}", display_name(folder)));
        self.in_folder.clone()
    }

    fn validate(
        &self,
        session: &SessionScan,
        output: &Path,
        _cancel: &CancellationToken,
    ) -> Result<Validation, RecoveryError> {
        self.log(format!("validate {}", display_name(output)));
        let confirmed_only = self
            .confirmed_copies
            .lock()
            .unwrap()
            .iter()
            .any(|copy| copy == output);
        let found = if confirmed_only {
            session.confirmed.clone()
        } else if self.check == Check::PassPartOnly {
            Some(content(2))
        } else {
            session.recoverable.clone()
        };
        Ok(Validation {
            media: session.media.clone(),
            output: output.to_path_buf(),
            in_place: output == session.media,
            passed: self.check != Check::Fail,
            expected: found.clone(),
            found,
            complete: self.check != Check::PassPartOnly && !confirmed_only,
            mismatches: if self.check == Check::Fail {
                vec![ValidationMismatch::Bytes { offset: 812 }]
            } else {
                Vec::new()
            },
        })
    }

    fn discard(
        &self,
        session: &SessionScan,
        validation: &Validation,
    ) -> Result<Discarded, RecoveryError> {
        self.log(format!("discard {}", session.media_name()));
        if let Some(error) = self.discard_errors.lock().unwrap().pop_front() {
            return Err(error);
        }
        // In place, only the journal goes.
        let mut removed = vec![session.journal.clone().unwrap()];
        if !validation.in_place {
            removed.push(session.media.clone());
        }
        Ok(Discarded {
            removed,
            kept: vec![validation.output.clone()],
        })
    }

    fn dismiss(&self, session: &SessionScan) -> Result<PathBuf, RecoveryError> {
        self.log(format!("dismiss {}", session.media_name()));
        if let Some(error) = self.dismiss_errors.lock().unwrap().pop_front() {
            return Err(error);
        }
        Ok(path(&format!("{}.ordismissed", session.media_name())))
    }
}

fn service_over(port: Port, outputs: Arc<Outputs>) -> (StartupRecoveryService, Arc<Port>) {
    let port = Arc::new(port);
    let service =
        StartupRecoveryService::new(Arc::clone(&port) as _, Ok(PathBuf::from(DIR)), outputs);
    (service, port)
}

fn service(port: Port) -> (StartupRecoveryService, Arc<Port>) {
    service_over(port, Arc::new(Outputs::default()))
}

fn listed(service: &StartupRecoveryService) -> RecoveryList {
    match service.status() {
        RecoveryStatus::Scanned(list) => list,
        other => panic!("not scanned: {other:?}"),
    }
}

fn item(service: &StartupRecoveryService, name: &str) -> RecoveryItem {
    listed(service)
        .recordings
        .into_iter()
        .find(|item| item.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

fn confirmed(item: &RecoveryItem) -> ConfirmedRemoval {
    let RecoveryStep::Repaired(copy) = &item.step else {
        panic!("not repaired: {:?}", item.step);
    };
    ConfirmedRemoval {
        key: item.key,
        copy: copy.name.clone(),
        partial: copy.is_partial(),
    }
}

#[test]
fn nothing_is_read_before_the_first_scan_and_no_folder_says_why() {
    let (service, port) = service(Port::answering(folder()));
    assert_eq!(service.status(), RecoveryStatus::NotScanned);
    assert_eq!(port.calls(), Vec::<String>::new());

    let none = StartupRecoveryService::new(
        Arc::new(Port::default()),
        Err("There is no Videos folder.".into()),
        Arc::new(Outputs::default()),
    );
    let unavailable = RecoveryStatus::Unavailable {
        reason: "There is no Videos folder.".into(),
    };
    assert_eq!(none.status(), unavailable);
    assert_eq!(
        none.scan(),
        Err(RecoveryActionError::Unavailable(
            "There is no Videos folder.".into()
        ))
    );
    assert_eq!(none.status(), unavailable);
}

#[test]
fn a_scan_lists_the_recordings_that_need_attention() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    // Nothing is recorded at startup: nothing is passed as in progress.
    assert_eq!(port.calls(), ["scan []"]);
    let list = listed(&service);
    assert_eq!(list.leftovers, 1);
    assert!(!list.busy());
    let summary: Vec<(String, bool, RecordingKey)> = list
        .recordings
        .iter()
        .map(|item| (item.name.clone(), item.repairable, item.key))
        .collect();
    let key = |index| RecordingKey { scan: 1, index };
    assert_eq!(
        summary,
        [
            ("cut.mp4".to_owned(), true, key(0)),
            ("empty.mp4".to_owned(), false, key(1)),
            ("whole.mp4".to_owned(), true, key(2)),
        ]
    );
    let cut = &list.recordings[0];
    assert_eq!(cut.status, SessionStatus::Recoverable);
    assert_eq!(cut.step, RecoveryStep::Found);
    assert_eq!(
        cut.details,
        [
            "Can be kept: 6.0 s in 3 fragments, 301 KB.",
            "Confirmed as saved to disk: 6.0 s.",
            "Lost: at least 0.3 s, in the last 85 KB of the file. Frames still being encoded at \
             the crash never reached the file.",
        ]
    );
    for item in &list.recordings {
        for text in &item.details {
            assert!(!text.contains("someone") && !text.contains('/'), "{text}");
        }
    }
}

/// The drive of the folder the user chose is not connected: the recordings
/// a crash left there wait, and the user is told until it is back.
#[test]
fn a_chosen_folder_that_is_not_there_says_to_connect_its_drive() {
    let missing = || {
        Err(RecoveryError::DirectoryUnreadable {
            name: "Open Record".into(),
            kind: io::ErrorKind::NotFound,
        })
    };
    let (service, _) = service(Port {
        scans: Mutex::new(VecDeque::from([missing(), Ok(RecoveryScan::default())])),
        ..Port::default()
    });
    let service = service.with_chosen_folder(true);
    service.scan().unwrap();
    assert_eq!(
        service.status(),
        RecoveryStatus::ScanFailed {
            reason: CHOSEN_FOLDER_GONE.into()
        }
    );
    // Connected again.
    service.scan().unwrap();
    assert_eq!(listed(&service), RecoveryList::default());
}

#[test]
fn a_folder_not_made_yet_holds_nothing_and_an_unreadable_one_says_why() {
    let missing = Err(RecoveryError::DirectoryUnreadable {
        name: "Open Record".into(),
        kind: io::ErrorKind::NotFound,
    });
    let (first, _) = service(Port {
        scans: Mutex::new(VecDeque::from([missing])),
        ..Port::default()
    });
    first.scan().unwrap();
    assert_eq!(listed(&first), RecoveryList::default());

    let denied = Err(RecoveryError::DirectoryUnreadable {
        name: "Open Record".into(),
        kind: io::ErrorKind::PermissionDenied,
    });
    let (service, _) = service(Port {
        scans: Mutex::new(VecDeque::from([denied])),
        ..Port::default()
    });
    service.scan().unwrap();
    assert_eq!(
        service.status(),
        RecoveryStatus::ScanFailed {
            reason: "the folder \"Open Record\" could not be read (permission denied)".into()
        }
    );
}

#[test]
fn the_files_being_recorded_are_passed_as_in_progress() {
    let outputs = Arc::new(Outputs::default());
    outputs.start(path("live.mp4"));
    let (service, port) = service_over(Port::answering(folder()), outputs);
    service.scan().unwrap();
    assert_eq!(port.calls(), ["scan [live.mp4]"]);
}

#[test]
fn a_recording_that_starts_during_a_scan_makes_it_scan_again() {
    let outputs = Arc::new(Outputs::default());
    // The first scan saw `live.mp4` being created as an interrupted file.
    let mut seen = folder();
    seen.sessions
        .push(session("live.mp4", SessionStatus::Recoverable));
    let (service, port) = service_over(
        Port {
            scans: Mutex::new(VecDeque::from([Ok(seen), Ok(folder())])),
            during_scan: Some(Arc::clone(&outputs)),
            start_once: true,
            ..Port::default()
        },
        outputs,
    );
    service.scan().unwrap();
    assert_eq!(port.calls(), ["scan []", "scan [live.mp4]"]);
    let names: Vec<String> = listed(&service)
        .recordings
        .into_iter()
        .map(|item| item.name)
        .collect();
    assert_eq!(names, ["cut.mp4", "empty.mp4", "whole.mp4"]);
}

#[test]
fn recordings_being_written_are_left_out_when_the_list_keeps_changing() {
    let outputs = Arc::new(Outputs::default());
    outputs.start(path("LIVE.mp4"));
    let mut seen = folder();
    seen.sessions
        .push(session("live.mp4", SessionStatus::Recoverable));
    let (service, port) = service_over(
        Port {
            scans: Mutex::new(VecDeque::from([Ok(seen)])),
            during_scan: Some(Arc::clone(&outputs)),
            ..Port::default()
        },
        outputs,
    );
    service.scan().unwrap();
    assert_eq!(port.calls().len(), 3);
    assert!(listed(&service)
        .recordings
        .iter()
        .all(|item| item.name != "live.mp4"));
}

#[test]
fn a_whole_recording_is_repaired_to_a_full_copy() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    let whole = item(&service, "whole.mp4");
    service.repair(whole.key).unwrap();
    assert_eq!(
        item(&service, "whole.mp4").step,
        RecoveryStep::Repaired(RepairedCopy {
            name: "whole.recovered.mp4".into(),
            kept: Duration::from_secs(6),
            missing: None,
            place: CopyPlace::BesideRecording,
        })
    );
    assert_eq!(
        port.calls(),
        [
            "scan []",
            "repair whole.mp4",
            "validate whole.recovered.mp4"
        ]
    );
}

#[test]
fn an_interrupted_recording_is_repaired_to_a_partial_copy() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    service.repair(item(&service, "cut.mp4").key).unwrap();
    let RecoveryStep::Repaired(copy) = item(&service, "cut.mp4").step else {
        panic!("not repaired");
    };
    assert_eq!(copy.name, "cut.recovered.mp4");
    assert_eq!(copy.kept, Duration::from_secs(6));
    assert_eq!(
        copy.missing,
        Some(MissingEnd {
            at_least: Some(Duration::from_millis(300)),
            bytes: CUT_TAIL,
        })
    );
    assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
}

#[test]
fn fragments_left_out_in_the_middle_are_not_counted_as_kept() {
    // Fragment 2 of 3 was damaged: the copy holds fragments 1 and 3, and
    // its timeline jumps 2 s where fragment 2 was (ADR-0073).
    let mut gap = session("gap.mp4", SessionStatus::Recoverable);
    let full = content(3);
    gap.recoverable = Some(Content {
        bytes: full.bytes - 100_000,
        fragments: 2,
        samples: 120,
        left_out: Duration::from_secs(2),
        ..full.clone()
    });
    gap.confirmed = None;
    gap.stop = Some(StopReason::EndOfFile);
    gap.lost = None;
    gap.fingerprints.media = Some(FileFingerprint {
        len: full.bytes,
        modified: None,
    });
    let (service, _) = service(Port::answering(scan_of(vec![gap])));
    service.scan().unwrap();
    service.repair(item(&service, "gap.mp4").key).unwrap();
    let RecoveryStep::Repaired(copy) = item(&service, "gap.mp4").step else {
        panic!("not repaired");
    };
    assert_eq!(copy.kept, Duration::from_secs(4));
    assert_eq!(
        copy.missing,
        Some(MissingEnd {
            at_least: Some(Duration::from_secs(2)),
            bytes: 100_000,
        })
    );
}

#[test]
fn a_copy_of_part_of_the_complete_fragments_is_partial_too() {
    let (service, _) = service(Port {
        check: Check::PassPartOnly,
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    service.repair(item(&service, "whole.mp4").key).unwrap();
    let RecoveryStep::Repaired(copy) = item(&service, "whole.mp4").step else {
        panic!("not repaired");
    };
    assert_eq!(copy.kept, Duration::from_secs(4));
    assert_eq!(
        copy.missing,
        Some(MissingEnd {
            at_least: Some(Duration::from_secs(2)),
            bytes: content(3).bytes - content(2).bytes,
        })
    );
}

#[test]
fn a_failed_repair_keeps_the_original_and_can_be_tried_again() {
    let (service, port) = service(Port {
        repair_error: Some(RecoveryError::InsufficientSpace {
            needed: 300_000_000,
            available: 1_000,
        }),
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    let cut = item(&service, "cut.mp4");
    service.repair(cut.key).unwrap();
    assert_eq!(
        item(&service, "cut.mp4").step,
        RecoveryStep::RepairFailed {
            reason: "not enough free space: the copy needs 300 MB with its safety margin, \
                     1.0 KB are free"
                .into()
        }
    );
    assert_eq!(
        service.remove_original(&ConfirmedRemoval {
            key: cut.key,
            copy: "cut.recovered.mp4".into(),
            partial: true,
        }),
        Err(RecoveryActionError::NotRepaired)
    );
    service.repair(cut.key).unwrap();
    assert_eq!(
        port.calls(),
        ["scan []", "repair cut.mp4", "repair cut.mp4"]
    );
}

#[test]
fn a_copy_that_fails_its_check_allows_no_removal() {
    let (service, port) = service(Port {
        check: Check::Fail,
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    let cut = item(&service, "cut.mp4");
    service.repair(cut.key).unwrap();
    assert_eq!(
        item(&service, "cut.mp4").step,
        RecoveryStep::RepairFailed {
            reason: "the copy \"cut.recovered.mp4\" does not match the recording".into()
        }
    );
    assert_eq!(
        service.remove_original(&ConfirmedRemoval {
            key: cut.key,
            copy: "cut.recovered.mp4".into(),
            partial: true,
        }),
        Err(RecoveryActionError::NotRepaired)
    );
    assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
}

#[test]
fn the_original_is_removed_only_as_confirmed_after_a_checked_repair() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    let cut = item(&service, "cut.mp4");
    let before = ConfirmedRemoval {
        key: cut.key,
        copy: "cut.recovered.mp4".into(),
        partial: true,
    };
    assert_eq!(
        service.remove_original(&before),
        Err(RecoveryActionError::NotRepaired)
    );
    service.repair(cut.key).unwrap();
    let answer = confirmed(&item(&service, "cut.mp4"));
    assert!(answer.partial);
    // A question that did not say the copy is partial, or named another
    // copy, removes nothing.
    for outdated in [
        ConfirmedRemoval {
            partial: false,
            ..answer.clone()
        },
        ConfirmedRemoval {
            copy: "cut.recovered-2.mp4".into(),
            ..answer.clone()
        },
    ] {
        assert_eq!(
            service.remove_original(&outdated),
            Err(RecoveryActionError::ConfirmationOutdated)
        );
    }
    assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
    service.remove_original(&answer).unwrap();
    assert_eq!(
        item(&service, "cut.mp4").step,
        RecoveryStep::Removed {
            copy: "cut.recovered.mp4".into()
        }
    );
    assert_eq!(port.calls().last().unwrap(), "discard cut.mp4");
    // Once only, and no second copy.
    assert_eq!(
        service.remove_original(&answer),
        Err(RecoveryActionError::NotRepaired)
    );
    assert_eq!(
        service.repair(cut.key),
        Err(RecoveryActionError::AlreadyRepaired)
    );
    let discards = port
        .calls()
        .iter()
        .filter(|call| call.starts_with("discard"))
        .count();
    assert_eq!(discards, 1);
}

#[test]
fn a_refused_removal_keeps_the_copy_and_can_be_tried_again() {
    let (service, _) = service(Port {
        discard_errors: Mutex::new(VecDeque::from([RecoveryError::RecentlyModified {
            name: "cut.mp4".into(),
        }])),
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    service.repair(item(&service, "cut.mp4").key).unwrap();
    let answer = confirmed(&item(&service, "cut.mp4"));
    service.remove_original(&answer).unwrap();
    let RecoveryStep::RemoveFailed { copy, reason } = item(&service, "cut.mp4").step else {
        panic!("not refused");
    };
    assert_eq!(copy.name, "cut.recovered.mp4");
    assert_eq!(
        reason,
        "\"cut.mp4\" changed a few seconds ago and may still be recording; nothing was removed"
    );
    service.remove_original(&answer).unwrap();
    assert_eq!(
        item(&service, "cut.mp4").step,
        RecoveryStep::Removed {
            copy: "cut.recovered.mp4".into()
        }
    );
}

#[test]
fn keys_of_an_earlier_scan_reach_nothing() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    let old = item(&service, "cut.mp4").key;
    service.scan().unwrap();
    let new = item(&service, "cut.mp4").key;
    assert_eq!((old.scan, new.scan), (1, 2));
    assert_eq!(
        service.repair(old),
        Err(RecoveryActionError::UnknownRecording)
    );
    assert_eq!(
        service.remove_original(&ConfirmedRemoval {
            key: old,
            copy: "cut.recovered.mp4".into(),
            partial: true,
        }),
        Err(RecoveryActionError::UnknownRecording)
    );
    assert_eq!(port.calls(), ["scan []", "scan []"]);
}

#[test]
fn one_step_runs_at_a_time_and_the_status_shows_it() {
    let (open, gate) = mpsc::channel();
    let (service, _) = service(Port {
        gate: Some(Mutex::new(gate)),
        ..Port::answering(folder())
    });
    let service = Arc::new(service);
    service.scan().unwrap();
    let cut = item(&service, "cut.mp4").key;
    let whole = item(&service, "whole.mp4").key;
    let repairing = {
        let service = Arc::clone(&service);
        std::thread::spawn(move || service.repair(cut))
    };
    while item(&service, "cut.mp4").step != RecoveryStep::Repairing {
        std::thread::yield_now();
    }
    assert!(listed(&service).busy());
    assert_eq!(service.scan(), Err(RecoveryActionError::Busy));
    assert_eq!(service.repair(whole), Err(RecoveryActionError::Busy));
    open.send(()).unwrap();
    repairing.join().unwrap().unwrap();
    assert!(matches!(
        item(&service, "cut.mp4").step,
        RecoveryStep::Repaired(_)
    ));
    assert!(!listed(&service).busy());
}

#[test]
fn a_recording_being_written_is_neither_repaired_nor_removed() {
    let outputs = Arc::new(Outputs::default());
    let (service, port) = service_over(Port::answering(folder()), Arc::clone(&outputs));
    service.scan().unwrap();
    service.repair(item(&service, "whole.mp4").key).unwrap();
    // The same names start being recorded (a later recording reusing them).
    outputs.start(path("cut.mp4"));
    outputs.start(path("whole.mp4"));
    assert_eq!(
        service.repair(item(&service, "cut.mp4").key),
        Err(RecoveryActionError::InProgress)
    );
    assert_eq!(
        service.remove_original(&confirmed(&item(&service, "whole.mp4"))),
        Err(RecoveryActionError::InProgress)
    );
    assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
    assert_eq!(item(&service, "cut.mp4").step, RecoveryStep::Found);
}

#[test]
fn a_recording_that_cannot_be_repaired_is_listed_without_a_repair() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    let empty = item(&service, "empty.mp4");
    assert!(!empty.repairable);
    assert_eq!(
        service.repair(empty.key),
        Err(RecoveryActionError::NotRepairable)
    );
    assert_eq!(port.calls(), ["scan []"]);
}

#[test]
fn a_whole_recording_is_kept_as_it_is_after_a_check_in_place() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    let whole = item(&service, "whole.mp4").key;
    service.keep_as_is(whole).unwrap();
    assert_eq!(item(&service, "whole.mp4").step, RecoveryStep::Kept);
    assert_eq!(
        port.calls(),
        ["scan []", "validate whole.mp4", "discard whole.mp4"]
    );
    assert!(!listed(&service).busy());
    // Once only, and no copy afterwards.
    assert_eq!(
        service.keep_as_is(whole),
        Err(RecoveryActionError::AlreadyKept)
    );
    assert_eq!(service.repair(whole), Err(RecoveryActionError::AlreadyKept));
    assert_eq!(port.calls().len(), 3);
}

#[test]
fn only_a_whole_recording_without_a_copy_is_kept_as_it_is() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    for name in ["cut.mp4", "empty.mp4"] {
        assert_eq!(
            service.keep_as_is(item(&service, name).key),
            Err(RecoveryActionError::NotWhole),
            "{name}"
        );
    }
    let whole = item(&service, "whole.mp4").key;
    service.repair(whole).unwrap();
    assert_eq!(
        service.keep_as_is(whole),
        Err(RecoveryActionError::AlreadyRepaired)
    );
    assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
}

#[test]
fn a_whole_recording_that_fails_its_check_keeps_its_journal() {
    let (service, port) = service(Port {
        check: Check::Fail,
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    let whole = item(&service, "whole.mp4").key;
    service.keep_as_is(whole).unwrap();
    assert_eq!(
        item(&service, "whole.mp4").step,
        RecoveryStep::KeepFailed {
            reason: "it does not read as complete any more".into()
        }
    );
    assert!(!port.calls().iter().any(|call| call.starts_with("discard")));
    // It can be tried again, or repaired to a copy instead.
    service.keep_as_is(whole).unwrap();
    assert_eq!(
        port.calls()
            .iter()
            .filter(|call| *call == "validate whole.mp4")
            .count(),
        2
    );
    service.repair(whole).unwrap();
    assert!(!matches!(
        item(&service, "whole.mp4").step,
        RecoveryStep::KeepFailed { .. }
    ));
}

#[test]
fn a_journal_that_cannot_be_removed_leaves_the_recording_listed() {
    let (service, _) = service(Port {
        discard_errors: Mutex::new(VecDeque::from([RecoveryError::RecentlyModified {
            name: "whole.mp4".into(),
        }])),
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    let whole = item(&service, "whole.mp4").key;
    service.keep_as_is(whole).unwrap();
    let RecoveryStep::KeepFailed { reason } = item(&service, "whole.mp4").step else {
        panic!("not refused");
    };
    assert!(reason.contains("may still be recording"), "{reason}");
    service.keep_as_is(whole).unwrap();
    assert_eq!(item(&service, "whole.mp4").step, RecoveryStep::Kept);
}

#[test]
fn a_whole_recording_being_written_is_not_kept() {
    let outputs = Arc::new(Outputs::default());
    let (service, port) = service_over(Port::answering(folder()), Arc::clone(&outputs));
    service.scan().unwrap();
    outputs.start(path("whole.mp4"));
    assert_eq!(
        service.keep_as_is(item(&service, "whole.mp4").key),
        Err(RecoveryActionError::InProgress)
    );
    assert_eq!(port.calls(), ["scan []"]);
    assert_eq!(item(&service, "whole.mp4").step, RecoveryStep::Found);
}

/// The folder after a restart: `cut.mp4` with two copies earlier
/// sessions made.
fn folder_with_copies() -> RecoveryScan {
    let mut cut = session("cut.mp4", SessionStatus::Recoverable);
    cut.outputs = vec![path("cut.recovered.mp4"), path("cut.recovered-2.mp4")];
    scan_of(vec![cut])
}

#[test]
fn an_earlier_copy_that_passes_its_check_is_used_instead_of_a_new_one() {
    let (service, port) = service(Port::answering(folder_with_copies()));
    service.scan().unwrap();
    let cut = item(&service, "cut.mp4").key;
    service.repair(cut).unwrap();
    // The first copy is checked, and no new copy is written.
    assert_eq!(port.calls(), ["scan []", "validate cut.recovered.mp4"]);
    let answer = confirmed(&item(&service, "cut.mp4"));
    assert_eq!(answer.copy, "cut.recovered.mp4");
    assert!(answer.partial, "an interrupted recording's copy is partial");
    // Its check is what a removal needs.
    service.remove_original(&answer).unwrap();
    assert_eq!(
        item(&service, "cut.mp4").step,
        RecoveryStep::Removed {
            copy: "cut.recovered.mp4".into()
        }
    );
}

#[test]
fn earlier_copies_holding_less_or_failing_their_check_lead_to_a_new_one() {
    for check in [Check::PassPartOnly, Check::Fail] {
        let (service, port) = service(Port {
            check,
            ..Port::answering(folder_with_copies())
        });
        service.scan().unwrap();
        service.repair(item(&service, "cut.mp4").key).unwrap();
        assert_eq!(
            port.calls(),
            [
                "scan []",
                "validate cut.recovered.mp4",
                "validate cut.recovered-2.mp4",
                "repair cut.mp4",
                "validate cut.recovered.mp4",
            ],
            "{check:?}"
        );
    }
}

/// An interrupted recording after a power cut: 3 complete fragments, the
/// journal confirms the first only.
fn power_cut() -> SessionScan {
    let mut power = session("power.mp4", SessionStatus::Recoverable);
    power.confirmed = Some(content(1));
    power.problems = vec![RecoveryProblem::NotConfirmed {
        duration: Duration::from_secs(4),
    }];
    power
}

fn folder_with_power_cut() -> RecoveryScan {
    let mut scan = folder();
    scan.sessions.push(power_cut());
    scan
}

#[test]
fn choices_offer_dismissal_and_a_shorter_confirmed_part_only_where_they_apply() {
    let (service, _) = service(Port::answering(folder_with_power_cut()));
    assert_eq!(service.choices(), Vec::new(), "nothing before a scan");
    service.scan().unwrap();
    let key = |index| RecordingKey { scan: 1, index };
    assert_eq!(
        service.choices(),
        [
            // Its journal confirms every complete fragment: nothing shorter.
            RecordingChoices {
                key: key(0),
                dismiss: false,
                confirmed_part: None,
            },
            RecordingChoices {
                key: key(1),
                dismiss: true,
                confirmed_part: None,
            },
            RecordingChoices {
                key: key(2),
                dismiss: false,
                confirmed_part: None,
            },
            RecordingChoices {
                key: key(3),
                dismiss: false,
                confirmed_part: Some(ConfirmedPart {
                    duration: Duration::from_secs(2),
                    fragments: 1,
                    unconfirmed_fragments: 2,
                }),
            },
        ]
    );
    let names: Vec<String> = listed(&service)
        .recordings
        .into_iter()
        .map(|item| item.name)
        .collect();
    assert_eq!(names, ["cut.mp4", "empty.mp4", "whole.mp4", "power.mp4"]);
}

#[test]
fn a_repair_of_the_confirmed_part_writes_a_partial_copy_that_lets_the_original_go() {
    let mut power = power_cut();
    // An earlier copy of every complete fragment is not what was asked.
    power.outputs = vec![path("power.recovered-2.mp4")];
    let mut scan = folder();
    scan.sessions.push(power);
    let (service, port) = service(Port::answering(scan));
    service.scan().unwrap();
    let key = item(&service, "power.mp4").key;
    service.repair_confirmed(key).unwrap();
    assert_eq!(
        port.calls(),
        [
            "scan []",
            "repair-confirmed power.mp4",
            "validate power.recovered.mp4"
        ]
    );
    let RecoveryStep::Repaired(copy) = item(&service, "power.mp4").step else {
        panic!("not repaired");
    };
    assert_eq!(copy.name, "power.recovered.mp4");
    assert_eq!(copy.kept, Duration::from_secs(2));
    // The 2 unconfirmed fragments (4 s) and the cut end (0.3 s), and every
    // byte after the confirmed fragment.
    assert_eq!(
        copy.missing,
        Some(MissingEnd {
            at_least: Some(Duration::from_millis(4_300)),
            bytes: 2 * 100_000 + CUT_TAIL,
        })
    );
    let answer = confirmed(&item(&service, "power.mp4"));
    assert!(answer.partial);
    service.remove_original(&answer).unwrap();
    assert_eq!(
        item(&service, "power.mp4").step,
        RecoveryStep::Removed {
            copy: "power.recovered.mp4".into()
        }
    );
    assert_eq!(port.calls().last().unwrap(), "discard power.mp4");
}

#[test]
fn a_repair_of_the_confirmed_part_needs_a_shorter_confirmed_part() {
    let (service, port) = service(Port::answering(folder_with_power_cut()));
    service.scan().unwrap();
    assert_eq!(
        service.repair_confirmed(item(&service, "cut.mp4").key),
        Err(RecoveryActionError::NoConfirmedPart)
    );
    assert_eq!(
        service.repair_confirmed(item(&service, "empty.mp4").key),
        Err(RecoveryActionError::NotRepairable)
    );
    assert_eq!(
        service.repair_confirmed(RecordingKey { scan: 9, index: 0 }),
        Err(RecoveryActionError::UnknownRecording)
    );
    // After a repair of everything, not again.
    let power = item(&service, "power.mp4").key;
    service.repair(power).unwrap();
    assert_eq!(
        service.repair_confirmed(power),
        Err(RecoveryActionError::AlreadyRepaired)
    );
    assert!(!port
        .calls()
        .iter()
        .any(|call| call.starts_with("repair-confirmed")));
}

fn dismissal(item: &RecoveryItem) -> ConfirmedDismissal {
    ConfirmedDismissal {
        key: item.key,
        name: item.name.clone(),
    }
}

#[test]
fn an_unrecoverable_recording_is_dismissed_as_confirmed_and_nothing_is_removed() {
    let (service, port) = service(Port::answering(folder()));
    service.scan().unwrap();
    let empty = item(&service, "empty.mp4");
    // A question that named another file reaches nothing.
    let other = ConfirmedDismissal {
        name: "cut.mp4".into(),
        ..dismissal(&empty)
    };
    assert_eq!(
        service.dismiss(&other),
        Err(RecoveryActionError::ConfirmationOutdated)
    );
    service.dismiss(&dismissal(&empty)).unwrap();
    assert_eq!(item(&service, "empty.mp4").step, RecoveryStep::Dismissed);
    assert_eq!(port.calls(), ["scan []", "dismiss empty.mp4"]);
    assert!(!listed(&service).busy());
    // Once only; never a recording something can be recovered from.
    assert_eq!(
        service.dismiss(&dismissal(&empty)),
        Err(RecoveryActionError::NotDismissable)
    );
    for name in ["cut.mp4", "whole.mp4"] {
        assert_eq!(
            service.dismiss(&dismissal(&item(&service, name))),
            Err(RecoveryActionError::NotDismissable),
            "{name}"
        );
    }
    assert_eq!(port.calls(), ["scan []", "dismiss empty.mp4"]);
    // A new scan gives new keys: the earlier answer reaches nothing.
    service.scan().unwrap();
    assert_eq!(
        service.dismiss(&dismissal(&empty)),
        Err(RecoveryActionError::UnknownRecording)
    );
}

#[test]
fn a_failed_dismissal_leaves_the_recording_listed_and_can_be_tried_again() {
    let (service, port) = service(Port {
        dismiss_errors: Mutex::new(VecDeque::from([RecoveryError::Io {
            name: "empty.mp4.ordismissed".into(),
            kind: io::ErrorKind::PermissionDenied,
        }])),
        ..Port::answering(folder())
    });
    service.scan().unwrap();
    let empty = item(&service, "empty.mp4");
    service.dismiss(&dismissal(&empty)).unwrap();
    assert_eq!(
        item(&service, "empty.mp4").step,
        RecoveryStep::DismissFailed {
            reason: "\"empty.mp4.ordismissed\" could not be read, written or removed \
                     (permission denied)"
                .into()
        }
    );
    service.dismiss(&dismissal(&empty)).unwrap();
    assert_eq!(item(&service, "empty.mp4").step, RecoveryStep::Dismissed);
    assert_eq!(
        port.calls(),
        ["scan []", "dismiss empty.mp4", "dismiss empty.mp4"]
    );
}

#[test]
fn a_recording_being_written_or_a_step_running_is_not_dismissed() {
    let outputs = Arc::new(Outputs::default());
    let (open, gate) = mpsc::channel();
    let (service, port) = service_over(
        Port {
            gate: Some(Mutex::new(gate)),
            ..Port::answering(folder())
        },
        Arc::clone(&outputs),
    );
    let service = Arc::new(service);
    service.scan().unwrap();
    let empty = item(&service, "empty.mp4");
    let cut = item(&service, "cut.mp4").key;
    let repairing = {
        let service = Arc::clone(&service);
        std::thread::spawn(move || service.repair(cut))
    };
    while item(&service, "cut.mp4").step != RecoveryStep::Repairing {
        std::thread::yield_now();
    }
    assert_eq!(
        service.dismiss(&dismissal(&empty)),
        Err(RecoveryActionError::Busy)
    );
    open.send(()).unwrap();
    repairing.join().unwrap().unwrap();
    outputs.start(path("empty.mp4"));
    assert_eq!(
        service.dismiss(&dismissal(&empty)),
        Err(RecoveryActionError::InProgress)
    );
    assert!(!port.calls().iter().any(|call| call.starts_with("dismiss")));
    assert_eq!(item(&service, "empty.mp4").step, RecoveryStep::Found);
}

/// A preferences store that cannot be read.
struct UnreadablePreferences;

impl PreferencesStore for UnreadablePreferences {
    fn appearance(
        &self,
    ) -> Result<
        Option<crate::ports::preferences::AppearancePreferences>,
        crate::errors::ApplicationError,
    > {
        Err(unreadable())
    }
    fn save_appearance(
        &self,
        _: crate::ports::preferences::AppearancePreferences,
    ) -> Result<(), crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn checks_for_updates(&self) -> Result<bool, crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn save_checks_for_updates(&self, _: bool) -> Result<(), crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn recordings_folder(&self) -> Result<Option<PathBuf>, crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn save_recordings_folder(
        &self,
        _: Option<&Path>,
    ) -> Result<(), crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn file_name_template(
        &self,
    ) -> Result<Option<openrecord_domain::naming::FileNameTemplate>, crate::errors::ApplicationError>
    {
        Err(unreadable())
    }
    fn save_file_name_template(
        &self,
        _: Option<&openrecord_domain::naming::FileNameTemplate>,
    ) -> Result<(), crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn camera_name(
        &self,
    ) -> Result<Option<crate::ports::virtual_camera::CameraName>, crate::errors::ApplicationError>
    {
        Err(unreadable())
    }
    fn save_camera_name(
        &self,
        _: &crate::ports::virtual_camera::CameraName,
    ) -> Result<(), crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn disk_space_limits(
        &self,
    ) -> Result<Option<crate::ports::preferences::DiskSpaceLimits>, crate::errors::ApplicationError>
    {
        Err(unreadable())
    }
    fn save_disk_space_limits(
        &self,
        _: Option<crate::ports::preferences::DiskSpaceLimits>,
    ) -> Result<(), crate::errors::ApplicationError> {
        Err(unreadable())
    }
    fn recovery_preferences(
        &self,
    ) -> Result<
        Option<crate::ports::preferences::RecoveryPreferences>,
        crate::errors::ApplicationError,
    > {
        Err(unreadable())
    }
}

fn unreadable() -> crate::errors::ApplicationError {
    crate::errors::ApplicationError::Adapter("the preferences could not be read".into())
}

#[test]
fn the_startup_scan_follows_the_preferences_and_runs_when_they_cannot_be_read() {
    use crate::in_memory::InMemoryPreferencesStore;
    use crate::ports::preferences::RecoveryPreferences;

    let store = InMemoryPreferencesStore::default();
    assert!(scans_at_start(&store), "on until the user turns it off");
    store
        .save_recovery_preferences(RecoveryPreferences {
            scan_at_start: false,
        })
        .unwrap();
    assert!(!scans_at_start(&store));
    store
        .save_recovery_preferences(RecoveryPreferences::DEFAULT)
        .unwrap();
    assert!(scans_at_start(&store));
    assert!(scans_at_start(&UnreadablePreferences));
}

/// The folder chosen for repaired copies.
const COPIES: &str = "/mnt/copies";

/// [`service`], with copies going to `folder`.
fn service_into(port: Port, folder: Option<&str>) -> (StartupRecoveryService, Arc<Port>) {
    let port = Arc::new(port);
    let folder = folder.map(PathBuf::from);
    let service = StartupRecoveryService::new(
        Arc::clone(&port) as _,
        Ok(PathBuf::from(DIR)),
        Arc::new(Outputs::default()),
    )
    .with_copies_folder(Arc::new(move || folder.clone()));
    (service, port)
}

fn place(service: &StartupRecoveryService, name: &str) -> CopyPlace {
    match item(service, name).step {
        RecoveryStep::Repaired(copy) => copy.place,
        other => panic!("not repaired: {other:?}"),
    }
}

#[test]
fn a_copy_goes_to_the_folder_chosen_and_lets_the_original_go() {
    let (service, port) = service_into(Port::answering(folder()), Some(COPIES));
    service.scan().unwrap();
    service.repair(item(&service, "whole.mp4").key).unwrap();
    assert_eq!(place(&service, "whole.mp4"), CopyPlace::ChosenFolder);
    service
        .remove_original(&confirmed(&item(&service, "whole.mp4")))
        .unwrap();
    assert_eq!(
        port.calls(),
        [
            "scan []",
            "look in copies",
            "into copies",
            "repair whole.mp4",
            "validate whole.recovered.mp4",
            "discard whole.mp4",
        ]
    );
}

#[test]
fn a_folder_that_cannot_take_a_copy_leaves_it_next_to_the_recording_and_says_why() {
    let name = || "copies".to_owned();
    let io = |kind| RecoveryError::Io { name: name(), kind };
    for (error, problem) in [
        (
            RecoveryError::DirectoryUnreadable {
                name: name(),
                kind: io::ErrorKind::NotFound,
            },
            CopiesFolderProblem::Missing,
        ),
        (
            RecoveryError::InsufficientSpace {
                needed: 2,
                available: 1,
            },
            CopiesFolderProblem::Full,
        ),
        (io(io::ErrorKind::StorageFull), CopiesFolderProblem::Full),
        (
            io(io::ErrorKind::PermissionDenied),
            CopiesFolderProblem::Unusable,
        ),
    ] {
        let (service, port) = service_into(
            Port {
                folder_error: Some(error),
                ..Port::answering(folder())
            },
            Some(COPIES),
        );
        service.scan().unwrap();
        service.repair(item(&service, "whole.mp4").key).unwrap();
        assert_eq!(
            place(&service, "whole.mp4"),
            CopyPlace::BesideInstead(problem)
        );
        assert_eq!(
            port.calls()[2..],
            [
                "refused copies",
                "repair whole.mp4",
                "validate whole.recovered.mp4"
            ]
        );
    }
}

#[test]
fn a_recording_that_cannot_be_copied_is_not_tried_twice() {
    let (service, port) = service_into(
        Port {
            folder_error: Some(RecoveryError::ChangedSinceScan {
                name: "whole.mp4".into(),
            }),
            ..Port::answering(folder())
        },
        Some(COPIES),
    );
    service.scan().unwrap();
    service.repair(item(&service, "whole.mp4").key).unwrap();
    assert!(matches!(
        item(&service, "whole.mp4").step,
        RecoveryStep::RepairFailed { .. }
    ));
    assert_eq!(
        port.calls(),
        ["scan []", "look in copies", "refused copies"]
    );
}

#[test]
fn a_copy_an_earlier_session_left_in_the_folder_chosen_is_used_again() {
    let (service, port) = service_into(
        Port {
            in_folder: vec![Path::new(COPIES).join("whole.recovered.mp4")],
            ..Port::answering(folder())
        },
        Some(COPIES),
    );
    service.scan().unwrap();
    service.repair(item(&service, "whole.mp4").key).unwrap();
    assert_eq!(place(&service, "whole.mp4"), CopyPlace::ChosenFolder);
    assert_eq!(
        port.calls(),
        ["scan []", "look in copies", "validate whole.recovered.mp4"]
    );
}

#[test]
fn choosing_the_recordings_own_folder_or_none_copies_next_to_the_recording() {
    for folder in [None, Some(DIR)] {
        let (service, port) = service_into(Port::answering(self::folder()), folder);
        service.scan().unwrap();
        service.repair(item(&service, "whole.mp4").key).unwrap();
        assert_eq!(place(&service, "whole.mp4"), CopyPlace::BesideRecording);
        assert_eq!(
            port.calls(),
            [
                "scan []",
                "repair whole.mp4",
                "validate whole.recovered.mp4"
            ]
        );
    }
}
