use std::sync::{Arc, Mutex};

use super::*;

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

#[test]
fn steps_run_in_phase_order_whatever_order_they_were_added_in() {
    let log = Log::default();
    let report = GracefulShutdown::new(Duration::from_secs(10))
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            log.step("audio engine"),
        )
        .step(ShutdownPhase::FlushJournals, "scenes", log.step("scenes"))
        .step(ShutdownPhase::FinishFiles, "remux", log.step("remux"))
        .step(ShutdownPhase::StopOutputs, "live", log.step("live"))
        .step(ShutdownPhase::StopOutputs, "camera", log.step("camera"))
        .step(
            ShutdownPhase::StopOutputs,
            "recording",
            log.step("recording"),
        )
        .run();

    let order = [
        "live",
        "camera",
        "recording",
        "remux",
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
    let report = GracefulShutdown::new(Duration::from_secs(10))
        .step(ShutdownPhase::StopOutputs, "live", |_| {
            Err("the server did not answer".to_owned())
        })
        .step(ShutdownPhase::FinishFiles, "remux", |_| {
            panic!("remux broke")
        })
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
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
            ("remux", StepOutcome::Panicked),
            ("audio engine", StepOutcome::Done),
        ]
    );
    assert!(!report.is_clean());
}

#[test]
fn a_step_that_hangs_times_out_and_the_devices_are_still_released() {
    let log = Log::default();
    // Never sent to: the step waits on it forever.
    let (_never, hang) = mpsc::channel::<()>();
    let report = GracefulShutdown::new(Duration::from_millis(300))
        .step(ShutdownPhase::StopOutputs, "live", move |_| {
            let _ = hang.recv();
            Ok(())
        })
        .step(
            ShutdownPhase::ReleaseDevices,
            "audio engine",
            log.step("audio engine"),
        )
        .run();

    // The hung step took the whole budget, so nothing was left for the
    // devices: they are skipped, never started.
    assert_eq!(report.outcome("live"), Some(&StepOutcome::TimedOut));
    assert_eq!(report.outcome("audio engine"), Some(&StepOutcome::Skipped));
    assert_eq!(log.names(), Vec::<&str>::new());
    let waited = report.steps[0].waited;
    assert!(waited >= Duration::from_millis(300), "{waited:?}");
}

#[test]
fn a_step_that_hangs_past_its_own_wait_leaves_time_for_the_next() {
    let log = Log::default();
    let (_never, hang) = mpsc::channel::<()>();
    let report = GracefulShutdown::new(Duration::from_secs(10))
        // The step honours the wait it is given, as the `*_on_exit`
        // helpers do, then gives up.
        .step(ShutdownPhase::StopOutputs, "live", move |wait| {
            match hang.recv_timeout(wait.min(Duration::from_millis(50))) {
                Ok(()) => Ok(()),
                Err(_) => Err("the stream did not end in time".to_owned()),
            }
        })
        .step(ShutdownPhase::ReleaseDevices, "audio engine", log.step("audio engine"))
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
fn each_step_is_told_the_time_left_less_the_margin() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let first = Arc::clone(&told);
    let second = Arc::clone(&told);
    let report = GracefulShutdown::new(Duration::from_secs(5))
        .step(ShutdownPhase::StopOutputs, "live", move |wait| {
            first.lock().unwrap().push(wait);
            std::thread::sleep(Duration::from_millis(200));
            Ok(())
        })
        .step(ShutdownPhase::FinishFiles, "remux", move |wait| {
            second.lock().unwrap().push(wait);
            Ok(())
        })
        .run();
    assert!(report.is_clean());

    let told = told.lock().unwrap().clone();
    assert!(told[0] <= Duration::from_secs(5).saturating_sub(STEP_MARGIN));
    assert!(told[0] > Duration::from_secs(4));
    // The second step is told what the first left.
    assert!(told[1] <= told[0].saturating_sub(Duration::from_millis(200)));
}

#[test]
fn no_steps_is_a_clean_shutdown() {
    let report = GracefulShutdown::new(Duration::ZERO).run();
    assert_eq!(report.steps, Vec::new());
    assert!(report.is_clean());
}
