//! Components written as text, compiled by the test and run as their
//! supervisor runs them.

use std::collections::BTreeMap;
use std::io::Write;
use std::time::Instant;

use openrecord_application::ports::plugin_process::ProcessLimits;
use openrecord_domain::plugin::{Capability, PluginId, PluginLimits, PluginVersion, VersionRange};

use super::*;
use crate::compatibility::HOST_API_VERSION;
use crate::gate::{GateError, HostInterface};
use crate::lifecycle::{Fault, PluginState, RestartPolicy};
use crate::process::Launch;
use crate::protocol::MAX_FRAME_BYTES;
use crate::quota::Quotas;
use crate::scratch::Scratch;
use crate::supervisor::{Activity, CallHandler, Supervisor};

#[path = "tests/sound.rs"]
mod sound;

/// How long a test waits before it fails: long, so a busy machine does
/// not fail it.
const PATIENCE: Duration = Duration::from_secs(120);

/// One page of WebAssembly memory: the least a manifest may ask for.
const PAGE: u64 = 64 * 1024;

const NOTIFY: &str = r#"
  (import "openrecord:plugin/notify@0.1.0" (instance $notify
    (type $r (enum "not-granted" "over-quota" "invalid" "failed"))
    (export "refusal" (type $refusal (eq $r)))
    (export "show" (func (param "text" string) (result (result (error $refusal)))))))
  (core func $show (canon lower (func $notify "show") (memory (core memory $m "memory"))))"#;

const LOG: &str = r#"
  (import "openrecord:plugin/log@0.1.0" (instance $log
    (export "write" (func (param "text" string)))))
  (core func $write (canon lower (func $log "write") (memory (core memory $m "memory"))))"#;

const STORAGE: &str = r#"
  (import "openrecord:plugin/storage@0.1.0" (instance $storage
    (type $r (enum "not-granted" "over-quota" "invalid" "failed"))
    (export "refusal" (type $refusal (eq $r)))
    (export "store" (func (param "key" string) (param "value" string)
      (result (result (error $refusal)))))))
  (core func $store (canon lower (func $storage "store") (memory (core memory $m "memory"))))"#;

/// A component with one page of memory, holding "hello" at 64, that
/// imports `imports` and hands `with` to its code. `body` is the core
/// module's: it exports `init` and `tick`.
fn component(imports: &str, with: &str, body: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(component
          (core module $M (memory (export "memory") 1))
          (core instance $m (instantiate $M))
          {imports}
          (core module $Main
            (import "memory" "memory" (memory 1))
            {body})
          (core instance $main (instantiate $Main
            (with "memory" (instance $m))
            (with "host" (instance {with}))))
          (func (export "init") (canon lift (core func $main "init")))
          (func (export "tick") (canon lift (core func $main "tick"))))"#
    ))
    .unwrap()
}

/// A component that imports nothing.
fn alone(init: &str, tick: &str) -> Vec<u8> {
    component(
        "",
        "",
        &format!(r#"(func (export "init") {init}) (func (export "tick") {tick})"#),
    )
}

/// A component that may call `show` with "hello": `init` is its code.
fn notifying(init: &str) -> Vec<u8> {
    component(
        NOTIFY,
        r#"(export "show" (func $show))"#,
        &format!(
            r#"(import "host" "show" (func $show (param i32 i32 i32)))
               (data (i32.const 64) "hello")
               (func (export "init") {init})
               (func (export "tick"))"#
        ),
    )
}

/// Shows "hello", and traps unless it is answered with `case`: 255 for
/// done, else the case of `refusal`.
fn show_expecting(case: u8) -> String {
    let answer = if case == 255 {
        "(i32.load8_u (i32.const 0))".to_owned()
    } else {
        format!(
            "(i32.or (i32.ne (i32.load8_u (i32.const 0)) (i32.const 1))
                     (i32.ne (i32.load8_u (i32.const 1)) (i32.const {case})))"
        )
    };
    format!(
        "(call $show (i32.const 64) (i32.const 5) (i32.const 0))
         (if {answer} (then (unreachable)))"
    )
}

fn manifest(capabilities: &[Capability]) -> PluginManifest {
    PluginManifest {
        id: PluginId::parse("org.example.component").unwrap(),
        name: "Component".into(),
        version: PluginVersion::new(1, 2, 3),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::Component,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: capabilities.to_vec(),
        // The longest calls a manifest may ask for: no test here depends
        // on a call being quick.
        limits: PluginLimits {
            call_budget_ms: 1_000,
            ..PluginLimits::DEFAULT
        },
    }
}

fn checked(bytes: &[u8], capabilities: &[Capability]) -> Result<(), ComponentError> {
    let scratch = Scratch::new("component-check");
    let file = scratch.path().join("plugin.wasm");
    std::fs::write(&file, bytes).unwrap();
    check(&file, &manifest(capabilities))
}

#[derive(Default)]
struct Handler {
    calls: Vec<Call>,
    logs: Vec<String>,
    answer: Option<Outcome>,
}

impl CallHandler for Handler {
    fn call(&mut self, _plugin: &PluginId, call: &Call) -> Outcome {
        self.calls.push(call.clone());
        self.answer.unwrap_or(Outcome::Done)
    }

    fn log(&mut self, _plugin: &PluginId, text: &str) {
        self.logs.push(text.to_owned());
    }

    fn stored(&mut self, _plugin: &PluginId) -> BTreeMap<String, u64> {
        BTreeMap::new()
    }
}

/// `bytes` under a supervisor that restarts nothing for a minute.
fn supervised(scratch: &Scratch, bytes: &[u8], manifest: PluginManifest) -> Supervisor {
    let program = scratch.path().join("plugin.wasm");
    std::fs::write(&program, bytes).unwrap();
    let granted = manifest.capabilities.clone();
    let gate = CapabilityGate::new(&manifest, &granted).unwrap();
    let launch = Launch {
        program,
        args: Vec::new(),
        working_dir: scratch.path().to_path_buf(),
    };
    let mut supervisor = Supervisor::new(manifest, &granted, launch)
        .unwrap()
        .with_quotas(Quotas {
            heartbeat_every: Duration::from_millis(20),
            handshake_deadline: PATIENCE,
            answer_deadline: PATIENCE,
            ..Quotas::for_gate(&gate)
        })
        .with_policy(RestartPolicy {
            backoff: vec![Duration::from_secs(60)],
            window: Duration::from_secs(600),
            max_restarts: 1,
        });
    supervisor.enable().unwrap();
    supervisor
}

fn poll_until(
    supervisor: &mut Supervisor,
    handler: &mut Handler,
    done: impl Fn(&Handler, Activity) -> bool,
) {
    let started = Instant::now();
    while !done(handler, supervisor.activity()) {
        assert!(
            started.elapsed() < PATIENCE,
            "still {:?}",
            supervisor.state()
        );
        supervisor.poll(handler);
        thread::sleep(Duration::from_millis(1));
    }
}

/// The fault that stops `bytes`, run with `manifest`.
fn fault_of(name: &str, bytes: &[u8], manifest: PluginManifest) -> Fault {
    let scratch = Scratch::new(name);
    let mut supervisor = supervised(&scratch, bytes, manifest);
    poll_until(&mut supervisor, &mut Handler::default(), |_, activity| {
        activity.faults > 0
    });
    assert!(matches!(supervisor.state(), PluginState::Crashed { .. }));
    supervisor.activity().last_fault.unwrap()
}

#[test]
fn a_component_that_follows_the_world_is_accepted() {
    assert_eq!(checked(&alone("", ""), &[]), Ok(()));
    assert_eq!(checked(&notifying(""), &[Capability::Notify]), Ok(()));
    let example = include_str!("../../components/run_counter.wat");
    assert_eq!(
        checked(
            &wat::parse_str(example).unwrap(),
            &[Capability::Notify, Capability::Storage { quota_bytes: 64 }]
        ),
        Ok(())
    );
}

#[test]
fn a_component_outside_its_permissions_or_the_world_is_refused() {
    let storage = Capability::Storage { quota_bytes: 64 };
    // An interface it did not ask for.
    let refused = checked(&notifying(""), &[storage]).unwrap_err();
    assert_eq!(
        refused,
        ComponentError::Gate(GateError::ImportNotJustified(HostInterface::Notify))
    );
    assert_eq!(refused.host_error(), PluginHostError::Invalid);

    let importing = |import: &str, capabilities: &[Capability]| {
        checked(&component(import, "", TWO_EXPORTS), capabilities).unwrap_err()
    };
    // The system's clock, files and network, through WASI.
    for wasi in [
        r#"(import "wasi:clocks/wall-clock@0.2.0" (instance (export "now" (func))))"#,
        r#"(import "wasi:filesystem/preopens@0.2.0" (instance))"#,
        r#"(import "wasi:sockets/tcp@0.2.0" (instance))"#,
        r#"(import "now" (func))"#,
    ] {
        let refused = importing(wasi, &[Capability::Notify, storage]);
        assert_eq!(refused, ComponentError::UnknownImport, "{wasi}");
        assert_eq!(refused.host_error(), PluginHostError::Invalid);
    }
    // A later version of the world, and one this build does not serve
    // although the permission exists.
    for (import, capability) in [
        (
            r#"(import "openrecord:plugin/notify@0.2.0" (instance))"#,
            Capability::Notify,
        ),
        (
            r#"(import "openrecord:plugin/scenes@0.1.0" (instance))"#,
            Capability::ReadScenes,
        ),
        (
            r#"(import "openrecord:plugin/files@0.1.0" (instance))"#,
            storage,
        ),
    ] {
        let refused = importing(import, &[capability]);
        assert_eq!(refused, ComponentError::MissingInterface, "{import}");
        assert_eq!(refused.host_error(), PluginHostError::Incompatible);
    }
    // Functions the world does not have, or not so.
    for import in [
        r#"(import "openrecord:plugin/notify@0.1.0" (instance (export "erase" (func))))"#,
        r#"(import "openrecord:plugin/notify@0.1.0"
             (instance (export "show" (func (param "text" u32)))))"#,
        r#"(import "openrecord:plugin/notify@0.1.0" (instance
             (export "show" (func (param "text" string) (result (result))))))"#,
        r#"(import "openrecord:plugin/notify@0.1.0" (func))"#,
        r#"(import "openrecord:plugin/types@0.1.0" (instance (export "read" (func))))"#,
    ] {
        assert_eq!(
            importing(import, &[Capability::Notify]),
            ComponentError::WrongShape,
            "{import}"
        );
    }
}

const TWO_EXPORTS: &str = r#"(func (export "init")) (func (export "tick"))"#;

#[test]
fn a_file_that_is_no_plugin_component_is_refused() {
    for bytes in [
        &b""[..],
        b"MZ not WebAssembly",
        // The text format is for authors: only binaries are run.
        include_bytes!("../../components/run_counter.wat"),
        &wat::parse_str(r#"(module (func (export "init")))"#).unwrap(),
    ] {
        assert_eq!(checked(bytes, &[]), Err(ComponentError::NotAComponent));
    }
    assert_eq!(
        checked(&wat::parse_str("(component)").unwrap(), &[]),
        Err(ComponentError::WrongShape)
    );
    let scratch = Scratch::new("component-large");
    let file = scratch.path().join("plugin.wasm");
    assert_eq!(
        check(&file, &manifest(&[])),
        Err(ComponentError::Unreadable)
    );
    File::create(&file)
        .and_then(|large| large.set_len(MAX_COMPONENT_BYTES + 1))
        .unwrap();
    assert_eq!(check(&file, &manifest(&[])), Err(ComponentError::TooLarge));
}

#[test]
fn a_component_is_welcomed_ticks_calls_and_stops_when_asked() {
    let bytes = component(
        &format!("{NOTIFY}{LOG}"),
        r#"(export "show" (func $show)) (export "write" (func $write))"#,
        &format!(
            r#"(import "host" "show" (func $show (param i32 i32 i32)))
               (import "host" "write" (func $write (param i32 i32)))
               (data (i32.const 64) "hello")
               (func (export "init") {})
               (func (export "tick") (call $write (i32.const 64) (i32.const 4)))"#,
            show_expecting(255)
        ),
    );
    let scratch = Scratch::new("component-steady");
    let mut supervisor = supervised(&scratch, &bytes, manifest(&[Capability::Notify]));
    let mut handler = Handler::default();
    poll_until(&mut supervisor, &mut handler, |handler, activity| {
        handler.logs.len() >= 3 && activity.heartbeats >= 3
    });
    assert_eq!(supervisor.state(), PluginState::Running);
    assert_eq!(
        handler.calls,
        [Call::Notify {
            text: "hello".into()
        }]
    );
    assert!(handler.logs.iter().all(|line| line == "hell"));
    assert_eq!(supervisor.activity().faults, 0);
    supervisor.disable().unwrap();
    assert_eq!(supervisor.activity().faults, 0);
}

#[test]
fn a_component_reads_why_the_host_refused() {
    // Refused by the handler, then by the supervisor for a text that is
    // no notification: the component traps on any other answer.
    let empty = "(call $show (i32.const 64) (i32.const 0) (i32.const 0))
        (if (i32.ne (i32.load8_u (i32.const 1)) (i32.const 2)) (then (unreachable)))";
    let bytes = notifying(&format!("{} {empty}", show_expecting(3)));
    let scratch = Scratch::new("component-refused");
    let mut supervisor = supervised(&scratch, &bytes, manifest(&[Capability::Notify]));
    let mut handler = Handler {
        answer: Some(Outcome::Refused(Refusal::Failed)),
        ..Handler::default()
    };
    poll_until(&mut supervisor, &mut handler, |_, activity| {
        activity.faults > 0 || (activity.refused == 2 && activity.heartbeats > 1)
    });
    assert_eq!(supervisor.activity().last_fault, None);
    assert_eq!(handler.calls.len(), 1);
}

#[test]
fn a_text_too_large_for_a_message_is_refused_and_the_component_goes_on() {
    // The whole page, as a value then as a log line.
    let bytes = component(
        &format!("{STORAGE}{LOG}"),
        r#"(export "store" (func $store)) (export "write" (func $write))"#,
        r#"(import "host" "store" (func $store (param i32 i32 i32 i32 i32)))
           (import "host" "write" (func $write (param i32 i32)))
           (data (i32.const 64) "hello")
           (func (export "init")
             (call $store (i32.const 64) (i32.const 5) (i32.const 0) (i32.const 65536)
               (i32.const 128))
             ;; `invalid`, or it traps.
             (if (i32.ne (i32.load16_u (i32.const 128)) (i32.const 0x0201))
               (then (unreachable)))
             (call $write (i32.const 0) (i32.const 65536))
             (call $write (i32.const 64) (i32.const 5)))
           (func (export "tick"))"#,
    );
    let storage = Capability::Storage {
        quota_bytes: 1 << 20,
    };
    let scratch = Scratch::new("component-too-large");
    let mut supervisor = supervised(&scratch, &bytes, manifest(&[storage]));
    let mut handler = Handler::default();
    poll_until(&mut supervisor, &mut handler, |handler, activity| {
        activity.faults > 0 || (activity.heartbeats > 1 && !handler.logs.is_empty())
    });
    assert_eq!(supervisor.activity().last_fault, None);
    assert_eq!(
        (handler.calls, handler.logs),
        (vec![], vec!["hello".into()])
    );
}

#[test]
fn code_that_never_returns_is_stopped_over_its_call_budget() {
    let mut quick = manifest(&[]);
    quick.limits.call_budget_ms = 1;
    let over = Fault::Limit(LimitHit::CallTime);
    let forever = "(loop $forever (br $forever))";
    assert_eq!(
        fault_of("component-init", &alone(forever, ""), quick.clone()),
        over
    );
    assert_eq!(
        fault_of("component-tick", &alone("", forever), quick.clone()),
        over
    );
    let at_start = component(
        "",
        "",
        &format!("(func $forever {forever}) (start $forever) {TWO_EXPORTS}"),
    );
    assert_eq!(fault_of("component-start", &at_start, quick), over);
}

#[test]
fn a_component_past_its_memory_limit_is_stopped() {
    let mut small = manifest(&[]);
    small.limits.memory_bytes = 2 * PAGE;
    let hit = Fault::Limit(LimitHit::Memory);
    // One page is there: a second fits, a third does not.
    let grow = |pages: u32| format!("(drop (memory.grow (i32.const {pages})))");
    assert_eq!(
        fault_of("component-grow", &alone(&grow(2), ""), small.clone()),
        hit
    );
    // Asked for from the start, in a table too.
    let table = component("", "", &format!("(table 20000 funcref) {TWO_EXPORTS}"));
    assert_eq!(fault_of("component-table", &table, small.clone()), hit);
    let mut tiny = small.clone();
    tiny.limits.memory_bytes = PAGE;
    let two_memories = component("", "", &format!("(memory 1) {TWO_EXPORTS}"));
    assert_eq!(fault_of("component-two-memories", &two_memories, tiny), hit);

    let scratch = Scratch::new("component-fits");
    let mut supervisor = supervised(&scratch, &alone(&grow(1), ""), small);
    poll_until(&mut supervisor, &mut Handler::default(), |_, activity| {
        activity.faults > 0 || activity.heartbeats > 1
    });
    assert_eq!(supervisor.activity().last_fault, None);
}

#[test]
fn a_component_that_traps_or_floods_is_a_fault_like_a_process() {
    // The last three are faults of the processor, which the runtime has to
    // take before they end Open Record.
    for (name, code) in [
        ("unreachable", "(unreachable)"),
        ("reads-out", "(drop (i32.load (i32.const 65536)))"),
        ("writes-far-out", "(i32.store (i32.const -4) (i32.const 1))"),
        (
            "divides-by-zero",
            "(drop (i32.div_u (i32.const 1) (i32.load (i32.const 0))))",
        ),
    ] {
        assert_eq!(
            fault_of(
                &format!("component-{name}"),
                &alone(code, ""),
                manifest(&[])
            ),
            Fault::Exited,
            "{name}"
        );
    }
    // Endless recursion: a trap, not an overflow of Open Record's stack.
    let deep = component(
        "",
        "",
        r#"(func $deep (export "init") (call $deep)) (func (export "tick"))"#,
    );
    assert_eq!(
        fault_of("component-deep", &deep, manifest(&[])),
        Fault::Exited
    );
    let flood = component(
        LOG,
        r#"(export "write" (func $write))"#,
        r#"(import "host" "write" (func $write (param i32 i32)))
           (func (export "init")
             (loop $again (call $write (i32.const 0) (i32.const 1)) (br $again)))
           (func (export "tick"))"#,
    );
    assert!(matches!(
        fault_of("component-flood", &flood, manifest(&[])),
        // Whichever comes first on this machine: both are its own fault.
        Fault::Quota | Fault::Limit(LimitHit::CallTime)
    ));
    assert_eq!(
        fault_of("component-garbage", b"MZ", manifest(&[])),
        Fault::Exited
    );
}

#[test]
fn a_component_is_never_started_as_a_program() {
    #[derive(Debug)]
    struct Refusing;
    impl PluginLauncher for Refusing {
        fn launch(&self, _launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
            panic!("a component was handed to a process launcher");
        }
    }
    let scratch = Scratch::new("component-launcher");
    let mut supervisor =
        supervised(&scratch, &alone("", ""), manifest(&[])).with_launcher(Arc::new(Refusing));
    poll_until(&mut supervisor, &mut Handler::default(), |_, activity| {
        activity.heartbeats > 1
    });
}

/// A component started without a supervisor: the test is the host.
struct Bare {
    pipes: PluginPipes,
}

impl Bare {
    fn start(scratch: &Scratch, bytes: &[u8], call_budget_ms: u32) -> Self {
        let program = scratch.path().join("plugin.wasm");
        std::fs::write(&program, bytes).unwrap();
        let manifest = manifest(&[Capability::Notify]);
        let gate = CapabilityGate::new(&manifest, &manifest.capabilities).unwrap();
        let launcher = ComponentLauncher {
            call_budget_ms,
            ..ComponentLauncher::new(&manifest, gate)
        };
        let pipes = launcher
            .launch(&PluginLaunch {
                in_time: false,
                program: &program,
                args: &[],
                working_dir: scratch.path(),
                limits: ProcessLimits {
                    memory_bytes: manifest.limits.memory_bytes,
                    processor_percent: 50,
                },
            })
            .unwrap();
        let mut bare = Self { pipes };
        bare.send(&HostMessage::Hello {
            protocol: PROTOCOL_VERSION,
            host_api: HOST_API_VERSION.to_string(),
            plugin_id: "org.example.component".into(),
            granted: vec!["notify".into()],
        });
        assert_eq!(
            bare.next(),
            Some(PluginMessage::Welcome {
                protocol: PROTOCOL_VERSION,
                plugin_id: "org.example.component".into(),
                plugin_version: "1.2.3".into(),
            })
        );
        bare
    }

    fn send(&mut self, message: &HostMessage) {
        write_frame(&mut self.pipes.input, message).unwrap();
    }

    fn next(&mut self) -> Option<PluginMessage> {
        read_frame(&mut self.pipes.output).unwrap()
    }
}

#[test]
fn heartbeats_are_answered_while_the_host_is_slow_to_answer() {
    let scratch = Scratch::new("component-slow-host");
    let mut bare = Bare::start(&scratch, &notifying(&show_expecting(255)), 1_000);
    let asked = |message| match message {
        Some(PluginMessage::Request { id, .. }) => id,
        other => panic!("{other:?}"),
    };
    let id = asked(bare.next());
    for seq in 1..=3 {
        bare.send(&HostMessage::Ping { seq });
        assert_eq!(bare.next(), Some(PluginMessage::Pong { seq }));
    }
    bare.send(&HostMessage::Reply {
        id,
        outcome: Outcome::Done,
    });
    bare.send(&HostMessage::Ping { seq: 4 });
    assert_eq!(bare.next(), Some(PluginMessage::Pong { seq: 4 }));
    bare.send(&HostMessage::Shutdown {});
    assert_eq!(bare.next(), Some(PluginMessage::Goodbye {}));
    assert_eq!(bare.next(), None);
    assert_eq!(bare.pipes.child.limit_hit(), None);
}

#[test]
fn waiting_for_the_host_costs_a_component_nothing() {
    let scratch = Scratch::new("component-waiting");
    // A budget of one tick, against an answer that takes many.
    let mut bare = Bare::start(&scratch, &notifying(&show_expecting(255)), 10);
    assert!(matches!(bare.next(), Some(PluginMessage::Request { .. })));
    thread::sleep(super::budget::TICK * 20);
    assert_eq!(bare.pipes.child.limit_hit(), None);
}

#[test]
fn a_component_asked_to_stop_while_it_waits_stops() {
    let scratch = Scratch::new("component-stop-waiting");
    let mut bare = Bare::start(&scratch, &notifying(&show_expecting(255)), 1_000);
    assert!(matches!(bare.next(), Some(PluginMessage::Request { .. })));
    bare.send(&HostMessage::Shutdown {});
    assert_eq!(bare.next(), Some(PluginMessage::Goodbye {}));
    assert_eq!(bare.next(), None);
}

/// A host that says when it is called.
struct Saying(Sender<()>);

impl Host for Saying {
    fn log(&mut self, _: &str) -> wasmtime::Result<()> {
        Ok(())
    }
    fn notify(&mut self, _: &str) -> wasmtime::Result<Outcome> {
        self.0.send(())?;
        Ok(Outcome::Done)
    }
    fn store(&mut self, _: &str, _: &str) -> wasmtime::Result<Outcome> {
        Ok(Outcome::Done)
    }
    fn load(&mut self, _: &str) -> Result<Option<String>, Refusal> {
        Ok(None)
    }
}

#[test]
fn ending_a_component_stops_the_code_that_runs() {
    // Says it runs, then never returns, within a budget of weeks.
    let bytes = notifying(&format!(
        "{} (loop $forever (br $forever))",
        show_expecting(255)
    ));
    let manifest = manifest(&[Capability::Notify]);
    let gate = CapabilityGate::new(&manifest, &manifest.capabilities).unwrap();
    let engine = engine().unwrap();
    let component = compile(&engine, &bytes, &gate).unwrap();
    let shared = Arc::new(Shared::default());
    start_ticking(engine.clone(), Arc::clone(&shared)).unwrap();
    let (says, runs) = mpsc::channel();
    let running = thread::spawn({
        let shared = Arc::clone(&shared);
        move || {
            Sandbox::new(&component, &gate, Saying(says), shared, 1 << 20, u32::MAX)
                .and_then(|mut sandbox| sandbox.init())
                .is_err()
        }
    });
    runs.recv().unwrap();
    shared.end();
    // Returns only once the code stopped.
    assert!(running.join().unwrap());
    assert!(!shared.is_over_time() && !shared.is_over_memory());
}

#[test]
fn a_component_loads_only_the_values_of_its_own_folder() {
    let scratch = Scratch::new("component-load");
    let folder = scratch.path().join(STORE_FOLDER);
    assert_eq!(stored(&folder, "runs"), Ok(None));
    std::fs::create_dir_all(folder.join("inner")).unwrap();
    std::fs::write(folder.join("runs"), "12").unwrap();
    std::fs::write(scratch.path().join("secret"), "no").unwrap();
    assert_eq!(stored(&folder, "runs"), Ok(Some("12".into())));
    for key in ["../secret", "..\\secret", "", "inner/runs", "nul", "C:"] {
        assert_eq!(stored(&folder, key), Err(Refusal::Invalid), "{key}");
    }
    assert_eq!(stored(&folder, "inner"), Err(Refusal::Failed));
    std::fs::write(folder.join("binary"), [0xFF, 0xFE]).unwrap();
    assert_eq!(stored(&folder, "binary"), Err(Refusal::Failed));
    File::create(folder.join("large"))
        .and_then(|mut large| large.write_all(&vec![b'a'; MAX_FRAME_BYTES + 1]))
        .unwrap();
    assert_eq!(stored(&folder, "large"), Err(Refusal::Failed));
}
