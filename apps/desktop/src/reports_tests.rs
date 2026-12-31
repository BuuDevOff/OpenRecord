//! What is sent, when, and that nothing is without the consent.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use openrecord_application::services::breadcrumbs::{Breadcrumb, Step};
use openrecord_domain::audio_routing::InputKind;
use openrecord_telemetry::run_file::RUNS_DIR;
use openrecord_telemetry::state_files::TELEMETRY_CONSENT_FILE;
use openrecord_telemetry::{CrashReport, FileTelemetryConsent, Redactor};

use super::*;

/// A server that keeps what it receives.
#[derive(Clone, Default)]
struct Server {
    received: Arc<Mutex<Vec<FaultReport>>>,
    away: Arc<AtomicBool>,
}

impl FaultReports for Server {
    fn send(&self, report: &FaultReport) -> Result<(), NotReceived> {
        if self.away.load(Ordering::SeqCst) {
            return Err(NotReceived::Later);
        }
        self.received.lock().unwrap().push(report.clone());
        Ok(())
    }
}

impl Server {
    fn messages(&self) -> Vec<String> {
        let received = self.received.lock().unwrap();
        received.iter().map(|r| r.message.clone()).collect()
    }
}

struct Computer(PathBuf);

impl Computer {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("openrecord-reports-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// What a new run of the app has.
    fn run(&self) -> Sources {
        let kept = FileTelemetryConsent::new(self.0.join(TELEMETRY_CONSENT_FILE));
        Sources {
            consent: Arc::new(WatchedConsent::new(Arc::new(kept), mark_in(&self.0))),
            crashes: CrashLogFolder::new(self.0.join("crash-logs")),
            recent: RecentLog::default(),
            version: "0.1.0-alpha.3",
            last_runs: None,
            safe: None,
        }
    }

    fn crash(&self, message: &str, unix_ms: u64) {
        let crash = CrashReport {
            message: message.into(),
            location: Some("crates/ui/src/app.rs:1:2".into()),
            thread: None,
            backtrace: "0: openrecord_ui::app::run".into(),
            log: "2026-12-27T10:00:00Z  INFO openrecord_ui::app: the line before n=1 of=Nadine\n"
                .into(),
        };
        let text = crash.render(&Redactor::default(), "0.1.0-alpha.2", unix_ms.into());
        self.run().crashes.write(&text, unix_ms.into(), 7).unwrap();
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_crashes_after_the_consent_are_sent_and_each_once() {
    let computer = Computer::new("crashes");
    let server = Server::default();
    computer.crash("before anyone was asked", 1000);
    let run = computer.run();
    send_crashes(&run, &server);
    assert!(server.messages().is_empty(), "nobody said yes");

    let run = computer.run();
    run.consent.save_consent(TelemetryConsent::On).unwrap();
    send_crashes(&run, &server);
    assert!(server.messages().is_empty(), "the old one is not theirs");

    let after = now_ms() + 1;
    computer.crash("the first", after);
    computer.crash("the second", after + 1);
    server.away.store(true, Ordering::SeqCst);
    send_crashes(&computer.run(), &server);
    server.away.store(false, Ordering::SeqCst);
    send_crashes(&computer.run(), &server);
    send_crashes(&computer.run(), &server);
    assert_eq!(server.messages(), ["the first", "the second"]);
    let first = server.received.lock().unwrap()[0].clone();
    // The version that crashed, not the one that sends.
    assert_eq!(first.version, "0.1.0-alpha.2");
    assert_eq!(first.part, FaultPart::Interface);
    assert!(first.trace.starts_with("crates/ui/src/app.rs:1:2\n0: "));
    assert_eq!(
        first.log,
        "2026-12-27T10:00:00Z INFO openrecord_ui::app: the line before n=1\n"
    );

    // Turned off, then on again: what came between stays here.
    let run = computer.run();
    run.consent.save_consent(TelemetryConsent::Off).unwrap();
    computer.crash("while off", after + 2);
    send_crashes(&computer.run(), &server);
    std::thread::sleep(Duration::from_millis(10));
    run.consent.save_consent(TelemetryConsent::On).unwrap();
    send_crashes(&computer.run(), &server);
    assert_eq!(server.messages().len(), 2);

    // A no holds at every start.
    run.consent.save_consent(TelemetryConsent::Off).unwrap();
    computer.crash("after a no", now_ms() + 1);
    send_crashes(&computer.run(), &server);
    assert_eq!(server.messages().len(), 2);
}

#[test]
fn an_error_is_sent_once_with_the_log_and_only_while_allowed() {
    use tracing_subscriber::layer::SubscriberExt;

    let computer = Computer::new("errors");
    let server = Server::default();
    let run = computer.run();
    let consent = Arc::clone(&run.consent);
    let log = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(run.recent.clone()),
        )
        .with(run.recent.clone());
    let _ = start(run, Some(server.clone()));
    let wait = |count: usize| {
        let end = Instant::now() + Duration::from_secs(10);
        while server.messages().len() < count && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Time for one too many to come.
        std::thread::sleep(Duration::from_millis(50));
        server.messages()
    };
    tracing::subscriber::with_default(log, || {
        tracing::error!("while off");
        assert_eq!(wait(0), [""; 0]);
        consent.save_consent(TelemetryConsent::On).unwrap();
        tracing::warn!("a warning is for the log alone");
        tracing::error!(code = 1, "the disk is full");
        tracing::error!(code = 2, "the disk is full");
        assert_eq!(wait(1), ["the disk is full"]);
        let first = server.received.lock().unwrap()[0].clone();
        assert_eq!(first.kind, FaultKind::Error);
        assert_eq!(first.version, "0.1.0-alpha.3");
        assert!(
            first.log.contains("the disk is full code=1"),
            "{}",
            first.log
        );
        for n in 0..3 * MOST_ERRORS {
            tracing::error!("fault {n}");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(wait(MOST_ERRORS).len(), MOST_ERRORS);
        consent.save_consent(TelemetryConsent::Off).unwrap();
        tracing::error!("off again");
        assert_eq!(wait(0).len(), MOST_ERRORS);
    });
}

/// Frames as a handler writes them, short and long offsets, the modules
/// of a driver and of the system among them.
const FRAMES: &str = "0: ntdll.dll+0x112f75\n1: openrecord.exe+0x2f19\n\
    2: openrecord.exe+0x1c3f2a8b\n3: nvwgf2umx.dll+0x7f3a9c\n\
    4: KERNELBASE.dll+0x12d8ba\n5: nvEncodeAPI64.dll+0x1a2b3c4d5e\n\
    6: (unknown module)\n7: kernel32.dll+0x2e8d7";

impl Computer {
    fn runs(&self) -> RunFolder {
        RunFolder::new(self.0.join(RUNS_DIR))
    }

    /// A new run that looks for the runs before it.
    fn start(&self) -> Sources {
        Sources {
            last_runs: Some((self.runs(), None)),
            ..self.run()
        }
    }

    /// A run that says it adds the sound of an application, then ends
    /// without closing.
    fn run_that_ends_without_closing(&self, pid: u32) {
        let run = self.runs().begin("1.0.0-beta.1", now_ms(), pid).unwrap();
        let tail = run.tail().unwrap();
        tail.keep("2026-12-31T08:00:00Z  INFO openrecord_audio: opening of=Private n=2\n");
        run.doing(Breadcrumb::adding_audio_input(&InputKind::Application {
            executable: "Private Game.exe".into(),
        }));
    }

    /// The crash log a handler of native crashes leaves, of the process
    /// `pid`, whose step began `seconds` before.
    fn native_crash(&self, pid: u32, seconds: u64) {
        let text = format!(
            "Open Record crash log\nversion: 1.0.0-beta.1\nsystem: windows x86_64\n\
            time (unix ms): 1\nkind: native\ndoing: opening-encoder nvenc\n\
            step began (s before): {seconds}\nthread: encoder\n\
            location: ntdll.dll+0x112f75\n\
            message: native crash: exception 0xc0000374 (heap corruption) in ntdll.dll+0x112f75\n\
            backtrace:\n{FRAMES}\n"
        );
        let text = text.as_str();
        let crashes = self.run().crashes;
        crashes.write(text, (now_ms() + 1).into(), pid).unwrap();
    }
}

#[test]
fn a_native_crash_and_a_run_that_did_not_close_are_sent_as_crashes() {
    let computer = Computer::new("native");
    let server = Server::default();
    computer
        .run()
        .consent
        .save_consent(TelemetryConsent::On)
        .unwrap();
    std::thread::sleep(Duration::from_millis(5));
    // One run died in a handler's sight, with its run file left too; one
    // ended without a word.
    computer.run_that_ends_without_closing(11);
    computer.native_crash(11, 3);
    computer.run_that_ends_without_closing(12);
    std::thread::sleep(Duration::from_millis(5));
    let next = computer.start();
    keep_last_runs(&next);
    send_crashes(&next, &server);
    let received = server.received.lock().unwrap().clone();
    assert_eq!(received.len(), 2, "{received:?}");
    let native = &received[0];
    assert_eq!(native.kind, FaultKind::Crash);
    assert_eq!(native.part, FaultPart::Encoder);
    assert_eq!(
        native.message,
        "native crash: exception 0xc0000374 (heap corruption) in ntdll.dll+0x112f75"
    );
    // File names and offsets of every length go through the redactor
    // as they are.
    assert_eq!(
        native.trace,
        format!("ntdll.dll+0x112f75\n{FRAMES}\ndoing: opening-encoder nvenc, begun 3 s before")
    );
    // The lines of its log came from the end the run kept on the disk.
    let line = "2026-12-31T08:00:00Z INFO openrecord_audio: opening n=2\n";
    assert_eq!(native.log, line);
    let unclosed = &received[1];
    assert_eq!(unclosed.kind, FaultKind::Crash);
    assert_eq!(unclosed.part, FaultPart::Audio);
    assert_eq!(unclosed.version, "1.0.0-beta.1");
    assert!(
        unclosed
            .message
            .starts_with("the run ended without closing: adding-audio-input application-sound"),
        "{}",
        unclosed.message
    );
    assert!(unclosed.trace.contains("last sign of life after "));
    let step = "\ndoing: adding-audio-input application-sound, begun 0 s before";
    assert!(unclosed.trace.ends_with(step), "{}", unclosed.trace);
    assert_eq!(unclosed.log, line);
    for report in &received {
        let all = format!("{report:?}");
        assert!(!all.contains("Private") && !all.contains(":\\"), "{all}");
    }
    // Each once: the next start finds nothing more to keep or to send.
    let again = computer.start();
    keep_last_runs(&again);
    send_crashes(&again, &server);
    assert_eq!(server.messages().len(), 2);
    assert_eq!(computer.runs().left(None), Vec::new());
}

#[test]
fn a_crash_long_after_a_step_began_is_not_counted_in_its_part() {
    let computer = Computer::new("stale");
    let server = Server::default();
    computer
        .run()
        .consent
        .save_consent(TelemetryConsent::On)
        .unwrap();
    std::thread::sleep(Duration::from_millis(5));
    computer.native_crash(31, 7_200);
    send_crashes(&computer.run(), &server);
    let received = server.received.lock().unwrap().clone();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].part, FaultPart::Other);
    let said = "\ndoing: opening-encoder nvenc, begun 7200 s before";
    assert!(received[0].trace.ends_with(said), "{}", received[0].trace);
}

#[test]
fn a_run_that_did_not_close_stays_here_without_the_consent() {
    let computer = Computer::new("unclosed-off");
    let server = Server::default();
    computer.run_that_ends_without_closing(21);
    let next = computer.start();
    start(next, Some(server.clone())).wait(Duration::from_secs(10));
    std::thread::sleep(Duration::from_millis(50));
    assert!(server.messages().is_empty(), "nobody said yes");
    // The run file was of a time the reports were allowed. Its crash
    // log is kept on this computer, as any is, and is not sent once
    // they say yes again: it happened before.
    let kept = computer.run().crashes.since(0);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].kind, CrashKind::Unclosed);
    let run = computer.start();
    run.consent.save_consent(TelemetryConsent::On).unwrap();
    keep_last_runs(&run);
    send_crashes(&run, &server);
    assert_eq!(server.messages(), [""; 0]);
}

#[test]
fn a_safe_start_is_reported_once_and_only_while_allowed() {
    let computer = Computer::new("safe");
    let server = Server::default();
    let safe = |reason| Sources {
        safe: Some(reason),
        ..computer.run()
    };
    let failed = SafeModeReason::FailedStarts {
        unfinished_starts: 2,
    };
    send_safe_start(&safe(failed), &server);
    send_safe_start(&computer.run(), &server);
    assert!(server.messages().is_empty(), "nobody said yes");
    computer
        .run()
        .consent
        .save_consent(TelemetryConsent::On)
        .unwrap();
    send_safe_start(&computer.run(), &server);
    assert!(server.messages().is_empty(), "a normal start");
    send_safe_start(&safe(failed), &server);
    send_safe_start(&safe(SafeModeReason::Asked), &server);
    assert_eq!(
        server.messages(),
        [
            "started in safe mode: 2 starts did not finish",
            "started in safe mode: asked for"
        ]
    );
    let first = server.received.lock().unwrap()[0].clone();
    assert_eq!(
        (first.kind, first.part),
        (FaultKind::Error, FaultPart::Other)
    );
    assert_eq!(first.trace, "openrecord::safe_mode");
}

#[test]
fn an_interface_that_does_not_answer_is_sent_as_an_error_of_the_interface() {
    use tracing_subscriber::layer::SubscriberExt;

    let computer = Computer::new("hang");
    let server = Server::default();
    let run = computer.run();
    run.consent.save_consent(TelemetryConsent::On).unwrap();
    let log = tracing_subscriber::registry().with(run.recent.clone());
    let backlog = start(run, Some(server.clone()));
    backlog.wait(Duration::from_secs(10));
    tracing::subscriber::with_default(log, || {
        openrecord_telemetry::hang_watch::tell(Duration::from_secs(10));
    });
    let end = Instant::now() + Duration::from_secs(10);
    while server.messages().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let received = server.received.lock().unwrap().clone();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].kind, FaultKind::Error);
    assert_eq!(received[0].part, FaultPart::Interface);
    let words = received[0].message.as_str();
    assert!(
        words.starts_with("the interface did not answer for 10 s: "),
        "{words}"
    );
    let doing = words.rsplit(": ").next().unwrap();
    assert!(Breadcrumb::read(doing).is_some(), "{words}");
    let _ = Step::Ready;
}
