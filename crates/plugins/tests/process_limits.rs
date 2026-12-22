//! The supervisor and the limits a launcher enforces on a plugin process
//! (ADR-0269): the limits it asks for, and a limit hit stopping the
//! example plugin process as a crash with that reason.
//!
//! The launcher here starts the example plugin with the standard library
//! and reports a limit hit when the test says so; the system's launcher,
//! which enforces the limits with a job object, is tested with real
//! processes in `crates/platform/tests/plugin_launcher.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes, ProcessLimits,
};
use openrecord_domain::plugin::{
    PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::lifecycle::{Fault, PluginState, RestartPolicy};
use openrecord_plugins::process::{Launch, UnconfinedLauncher, PROCESSOR_PERCENT};
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::supervisor::{CallHandler, Supervisor};

const EXAMPLE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example");

/// How long a test waits for a state before it fails.
const PATIENCE: Duration = Duration::from_secs(30);

/// The memory the test manifest allows: 32 MiB.
const MEMORY_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Default)]
struct Ignore;

impl CallHandler for Ignore {
    fn call(&mut self, _plugin: &PluginId, _call: &Call) -> Outcome {
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, _text: &str) {}
}

/// When the scripted child reports its limit hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Report {
    /// As soon as the test sets the flag.
    WhenTold,
    /// Only once the process was killed: the plugin ended (its pipe
    /// closed) before the host asked why.
    AfterDeath,
}

/// What the scripted launcher saw and is told.
#[derive(Debug)]
struct Script {
    report: Report,
    over: AtomicBool,
    limits: Mutex<Vec<ProcessLimits>>,
    killed: AtomicBool,
}

impl Script {
    fn new(report: Report) -> Arc<Self> {
        Arc::new(Self {
            report,
            over: AtomicBool::new(report == Report::AfterDeath),
            limits: Mutex::new(Vec::new()),
            killed: AtomicBool::new(false),
        })
    }
}

/// Starts the example plugin with the standard library and reports a
/// memory limit hit as the script says.
#[derive(Debug)]
struct ScriptedLauncher(Arc<Script>);

impl PluginLauncher for ScriptedLauncher {
    fn launch(&self, launch: &PluginLaunch<'_>) -> std::io::Result<PluginPipes> {
        self.0.limits.lock().unwrap().push(launch.limits);
        let pipes = UnconfinedLauncher.launch(launch)?;
        Ok(PluginPipes {
            child: Box::new(ScriptedChild {
                inner: pipes.child,
                script: Arc::clone(&self.0),
                dead: false,
            }),
            ..pipes
        })
    }
}

#[derive(Debug)]
struct ScriptedChild {
    inner: Box<dyn PluginChild>,
    script: Arc<Script>,
    dead: bool,
}

impl PluginChild for ScriptedChild {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        let visible = match self.script.report {
            Report::WhenTold => true,
            Report::AfterDeath => self.dead,
        };
        (visible && self.script.over.load(Ordering::Acquire)).then_some(LimitHit::Memory)
    }

    fn kill(&mut self) {
        self.inner.kill();
        self.dead = true;
        self.script.killed.store(true, Ordering::Release);
    }
}

fn manifest() -> PluginManifest {
    PluginManifest {
        id: PluginId::parse("org.openrecord.example").unwrap(),
        name: "Example".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
        capabilities: Vec::new(),
        limits: PluginLimits {
            memory_bytes: MEMORY_BYTES,
            ..PluginLimits::DEFAULT
        },
    }
}

fn supervisor(mode: &str, script: &Arc<Script>) -> Supervisor {
    let launch = Launch {
        program: PathBuf::from(EXAMPLE),
        args: vec![mode.into()],
        working_dir: PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    };
    Supervisor::new(manifest(), &[], launch)
        .unwrap()
        .with_policy(RestartPolicy {
            backoff: vec![Duration::from_secs(600)],
            window: Duration::from_secs(600),
            max_restarts: 3,
        })
        .with_launcher(Arc::new(ScriptedLauncher(Arc::clone(script))))
}

/// Poll until `done` holds for the supervisor.
fn poll_until(supervisor: &mut Supervisor, done: impl Fn(&Supervisor) -> bool) {
    let started = Instant::now();
    while !done(supervisor) {
        assert!(
            started.elapsed() < PATIENCE,
            "still {:?} after {PATIENCE:?}",
            supervisor.state()
        );
        supervisor.poll(&mut Ignore);
        thread::sleep(Duration::from_millis(5));
    }
}

fn crashed_by(supervisor: &Supervisor) -> Option<Fault> {
    match supervisor.state() {
        PluginState::Crashed { fault, .. } => Some(fault),
        _ => None,
    }
}

#[test]
fn the_process_is_launched_under_the_manifest_memory_and_the_processor_share() {
    let script = Script::new(Report::WhenTold);
    let mut supervisor = supervisor("steady", &script);
    assert_eq!(
        supervisor.limits(),
        ProcessLimits {
            memory_bytes: MEMORY_BYTES,
            processor_percent: PROCESSOR_PERCENT,
        }
    );
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, |supervisor| {
        supervisor.state() == PluginState::Running
    });
    assert_eq!(*script.limits.lock().unwrap(), [supervisor.limits()]);
    assert!((1..=100).contains(&PROCESSOR_PERCENT));
}

#[test]
fn a_running_plugin_over_its_memory_limit_is_stopped_as_a_crash_with_that_reason() {
    let script = Script::new(Report::WhenTold);
    let mut supervisor = supervisor("steady", &script);
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, |supervisor| {
        supervisor.state() == PluginState::Running
    });
    assert!(!script.killed.load(Ordering::Acquire));

    script.over.store(true, Ordering::Release);
    poll_until(&mut supervisor, |supervisor| {
        crashed_by(supervisor).is_some()
    });

    assert_eq!(
        crashed_by(&supervisor),
        Some(Fault::Limit(LimitHit::Memory))
    );
    assert!(script.killed.load(Ordering::Acquire), "the process runs on");
    let activity = supervisor.activity();
    assert_eq!(activity.faults, 1);
    assert_eq!(activity.last_fault, Some(Fault::Limit(LimitHit::Memory)));
}

#[test]
fn a_plugin_that_ended_over_its_limit_is_reported_over_its_limit_not_exited() {
    // The example's `crash` mode ends right after its welcome, as a plugin
    // whose allocation failed aborts: the pipe closes before the host
    // knows why, and the limit is only told once the process is dead.
    let script = Script::new(Report::AfterDeath);
    let mut supervisor = supervisor("crash", &script);
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, |supervisor| {
        crashed_by(supervisor).is_some()
    });

    assert_eq!(
        crashed_by(&supervisor),
        Some(Fault::Limit(LimitHit::Memory))
    );
}

#[test]
fn a_plugin_that_ended_under_its_limit_still_exited() {
    let script = Script::new(Report::WhenTold);
    let mut supervisor = supervisor("crash", &script);
    supervisor.enable().unwrap();
    poll_until(&mut supervisor, |supervisor| {
        crashed_by(supervisor).is_some()
    });

    assert_eq!(crashed_by(&supervisor), Some(Fault::Exited));
}
