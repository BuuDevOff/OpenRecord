use std::sync::{Arc, Mutex};

use super::*;

/// A limit no fake step comes near.
const LONG: Duration = Duration::from_secs(10);

/// The names of the steps that ran, in the order they started.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<&'static str>>>);

impl Log {
    fn step(&self, name: &'static str) -> impl FnOnce(Duration) -> Result<(), String> + Send {
        let log = self.clone();
        move |_| {
            log.0.lock().unwrap().push(name);
            Ok(())
        }
    }

    fn names(&self) -> Vec<&'static str> {
        self.0.lock().unwrap().clone()
    }
}

fn outcomes(report: &ShutdownReport) -> Vec<(&'static str, StepOutcome)> {
    report
        .steps
        .iter()
        .map(|step| (step.name, step.outcome.clone()))
        .collect()
}

/// A step that waits on a channel nobody ever sends to, whatever wait it
/// is given, and the sender to keep alive while it should hang.
fn hang() -> (
    mpsc::Sender<()>,
    impl FnOnce(Duration) -> Result<(), String> + Send,
) {
    let (never, hang) = mpsc::channel::<()>();
    (never, move |_| {
        let _ = hang.recv();
        Ok(())
    })
}

#[test]
fn steps_run_in_phase_order_whatever_order_they_were_added_in() {
    let log = Log::default();
    let report = GracefulShutdown::new(LONG)
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            LONG,
            log.step("audio engine"),
        )
        .step(
            ShutdownPhase::FlushJournals,
            "scenes",
            LONG,
            log.step("scenes"),
        )
        .step(
            ShutdownPhase::FinishFiles,
            "trailer",
            LONG,
            log.step("trailer"),
        )
        .step(ShutdownPhase::StopOutputs, "live", LONG, log.step("live"))
        .step(
            ShutdownPhase::StopOutputs,
            "camera",
            LONG,
            log.step("camera"),
        )
        .step(
            ShutdownPhase::StopOutputs,
            "recording",
            LONG,
            log.step("recording"),
        )
        .run();

    let order = [
        "live",
        "camera",
        "recording",
        "trailer",
        "scenes",
        "audio engine",
    ];
    assert_eq!(log.names(), order);
    assert_eq!(
        report
            .steps
            .iter()
            .map(|step| step.name)
            .collect::<Vec<_>>(),
        order
    );
    assert!(report.is_clean());
}

#[test]
fn a_failure_or_a_panic_does_not_stop_the_next_steps() {
    let log = Log::default();
    let report = GracefulShutdown::new(LONG)
        .step(ShutdownPhase::StopOutputs, "live", LONG, |_| {
            Err("the server did not answer".to_owned())
        })
        .step(ShutdownPhase::FinishFiles, "trailer", LONG, |_| {
            panic!("the trailer broke")
        })
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            LONG,
            log.step("audio engine"),
        )
        .run();

    assert_eq!(log.names(), ["audio engine"]);
    assert_eq!(
        outcomes(&report),
        [
            (
                "live",
                StepOutcome::Failed("the server did not answer".to_owned())
            ),
            ("trailer", StepOutcome::Panicked),
            ("audio engine", StepOutcome::Done),
        ]
    );
    assert!(!report.is_clean());
}

#[test]
fn a_step_that_hangs_times_out_at_its_limit_and_the_next_steps_still_run() {
    let log = Log::default();
    let (_never, hung) = hang();
    let report = GracefulShutdown::new(LONG)
        .step(
            ShutdownPhase::StopOutputs,
            "live",
            Duration::from_millis(100),
            hung,
        )
        .step(
            ShutdownPhase::StopOutputs,
            "recording",
            LONG,
            log.step("recording"),
        )
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            LONG,
            log.step("audio engine"),
        )
        .run();

    assert_eq!(
        outcomes(&report),
        [
            ("live", StepOutcome::TimedOut),
            ("recording", StepOutcome::Done),
            ("audio engine", StepOutcome::Done),
        ]
    );
    assert_eq!(log.names(), ["recording", "audio engine"]);
    let waited = report.steps[0].waited;
    assert!(waited >= Duration::from_millis(100), "{waited:?}");
    assert!(waited < LONG, "{waited:?}");
}

#[test]
fn steps_reached_once_the_budget_is_spent_are_skipped() {
    let log = Log::default();
    let (_never, hung) = hang();
    let report = GracefulShutdown::new(Duration::from_millis(200))
        .step(ShutdownPhase::StopOutputs, "live", LONG, hung)
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            LONG,
            log.step("audio engine"),
        )
        .run();

    // The hung step's limit is longer than the budget: it took the whole
    // budget, so the devices' step was never started.
    assert_eq!(report.outcome("live"), Some(&StepOutcome::TimedOut));
    assert_eq!(report.outcome("audio engine"), Some(&StepOutcome::Skipped));
    assert_eq!(log.names(), Vec::<&str>::new());
    let waited = report.steps[0].waited;
    assert!(waited >= Duration::from_millis(200), "{waited:?}");
}

#[test]
fn a_step_that_honours_its_wait_returns_before_it_times_out() {
    let (_never, hang) = mpsc::channel::<()>();
    let waited = Arc::new(Mutex::new(None));
    let told = Arc::clone(&waited);
    // As the `*_on_exit` helpers do: wait what it is told, then give up and
    // say so. The margin is as long as any test waits: how fast a loaded
    // machine wakes the step is not tested.
    let allowance = Duration::from_millis(200);
    let outcome = run_step(
        "live",
        Box::new(move |wait| {
            *told.lock().unwrap() = Some(wait);
            match hang.recv_timeout(wait) {
                Ok(()) => Ok(()),
                Err(_) => Err("the stream did not end in time".to_owned()),
            }
        }),
        allowance + LONG,
        LONG,
    );
    assert_eq!(
        outcome,
        StepOutcome::Failed("the stream did not end in time".to_owned())
    );
    assert_eq!(*waited.lock().unwrap(), Some(allowance));
}

#[test]
fn the_steps_after_one_that_gave_up_still_run() {
    let log = Log::default();
    let report = GracefulShutdown::new(LONG)
        .step(ShutdownPhase::StopOutputs, "live", LONG, |_| {
            Err("the stream did not end in time".to_owned())
        })
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            LONG,
            log.step("audio engine"),
        )
        .run();

    assert_eq!(
        report.outcome("live"),
        Some(&StepOutcome::Failed(
            "the stream did not end in time".to_owned()
        ))
    );
    assert_eq!(report.outcome("audio engine"), Some(&StepOutcome::Done));
    assert_eq!(log.names(), ["audio engine"]);
}

#[test]
fn each_step_is_told_the_smaller_of_its_limit_and_the_time_left_less_the_margin() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let first = Arc::clone(&told);
    let second = Arc::clone(&told);
    let third = Arc::clone(&told);
    let report = GracefulShutdown::new(Duration::from_secs(5))
        .step(ShutdownPhase::StopOutputs, "live", LONG, move |wait| {
            first.lock().unwrap().push(wait);
            std::thread::sleep(Duration::from_millis(200));
            Ok(())
        })
        .step(ShutdownPhase::FinishFiles, "trailer", LONG, move |wait| {
            second.lock().unwrap().push(wait);
            Ok(())
        })
        .step(
            ShutdownPhase::FlushJournals,
            "scenes",
            Duration::from_secs(1),
            move |wait| {
                third.lock().unwrap().push(wait);
                Ok(())
            },
        )
        .run();
    assert!(report.is_clean());

    let told = told.lock().unwrap().clone();
    // The budget is smaller than the limit.
    assert!(told[0] <= Duration::from_secs(5).saturating_sub(STEP_MARGIN));
    assert!(told[0] > Duration::from_secs(2));
    // The second step is told what the first left.
    assert!(told[1] <= told[0].saturating_sub(Duration::from_millis(200)));
    // The third step's own limit is smaller than what is left.
    let limit = Duration::from_secs(1);
    assert_eq!(told[2], limit.saturating_sub(margin_of(limit)));
    // Of a short wait the margin leaves two thirds.
    assert!(told[2] > limit / 2);
    assert_eq!(margin_of(LONG), STEP_MARGIN);
}

#[test]
fn no_steps_is_a_clean_shutdown() {
    let report = GracefulShutdown::new(Duration::ZERO).run();
    assert_eq!(report.steps, Vec::new());
    assert!(report.is_clean());
}
