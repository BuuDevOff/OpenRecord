//! What is sent, when, and that nothing is without the consent.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use openrecord_application::ports::telemetry_consent::TelemetryRule;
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
        self.run_as(TelemetryRule::UnlessRefused, true)
    }

    fn run_as(&self, rule: TelemetryRule, told: bool) -> Sources {
        let kept = FileTelemetryConsent::new(self.0.join(TELEMETRY_CONSENT_FILE), rule);
        Sources {
            consent: Arc::new(WatchedConsent::new(Arc::new(kept), mark_in(&self.0), told)),
            crashes: CrashLogFolder::new(self.0.join("crash-logs")),
            recent: RecentLog::default(),
            version: "0.1.0-alpha.3",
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
    computer.crash("before anyone was told", 1000);
    let run = computer.run_as(TelemetryRule::Required, false);
    send_crashes(&run, &server);
    assert!(server.messages().is_empty(), "nobody was told");

    let run = computer.run_as(TelemetryRule::UnlessRefused, false);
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

    // An alpha sends whatever another version was answered.
    run.consent.save_consent(TelemetryConsent::Off).unwrap();
    computer.crash("in an alpha", now_ms() + 1);
    send_crashes(&computer.run(), &server);
    assert_eq!(server.messages().len(), 2);
    send_crashes(&computer.run_as(TelemetryRule::Required, true), &server);
    assert_eq!(server.messages().last().unwrap(), "in an alpha");
}

#[test]
fn an_error_is_sent_once_with_the_log_and_only_while_allowed() {
    use tracing_subscriber::layer::SubscriberExt;

    let computer = Computer::new("errors");
    let server = Server::default();
    let run = computer.run_as(TelemetryRule::UnlessRefused, false);
    let consent = Arc::clone(&run.consent);
    let log = tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(run.recent.clone()),
        )
        .with(run.recent.clone());
    start(run, server.clone());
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
        tracing::warn!("while off");
        assert_eq!(wait(0), [""; 0]);
        consent.save_consent(TelemetryConsent::On).unwrap();
        tracing::warn!(code = 1, "the disk is full");
        tracing::warn!(code = 2, "the disk is full");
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
            tracing::warn!("fault {n}");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(wait(MOST_ERRORS).len(), MOST_ERRORS);
        consent.save_consent(TelemetryConsent::Off).unwrap();
        tracing::warn!("off again");
        assert_eq!(wait(0).len(), MOST_ERRORS);
    });
}
