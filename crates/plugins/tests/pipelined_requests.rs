//! A plugin that sends many requests at once and reads its answers later
//! (ADR-0215): protocol 1 lets it, so within the message rate it is
//! served, not stopped as one that does not read.
//!
//! The plugin here is a script in memory: no process is started.

use std::io::{self, Cursor, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes,
};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_plugins::gate::CapabilityGate;
use openrecord_plugins::lifecycle::PluginState;
use openrecord_plugins::process::Launch;
use openrecord_plugins::protocol::{
    read_frame, write_frame, Call, HostMessage, Outcome, PluginMessage, PROTOCOL_VERSION,
};
use openrecord_plugins::quota::Quotas;
use openrecord_plugins::supervisor::{CallHandler, Supervisor};

/// How long a test waits for a state before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// Counts the calls that passed the supervisor's checks.
#[derive(Debug, Default)]
struct Count(u32);

impl CallHandler for Count {
    fn call(&mut self, _plugin: &PluginId, _call: &Call) -> Outcome {
        self.0 += 1;
        Outcome::Done
    }

    fn log(&mut self, _plugin: &PluginId, _text: &str) {}
}

/// What the host wrote to the plugin, and whether the plugin reads yet.
#[derive(Debug, Default)]
struct Input {
    reads: Mutex<bool>,
    reading: Condvar,
    received: Mutex<Vec<u8>>,
}

impl Input {
    fn read_now(&self) {
        *self.reads.lock().unwrap() = true;
        self.reading.notify_all();
    }

    /// The identifiers answered so far, in order.
    fn answered(&self) -> Vec<u64> {
        let mut frames = Cursor::new(self.received.lock().unwrap().clone());
        let mut answered = Vec::new();
        while let Ok(Some(message)) = read_frame::<_, HostMessage>(&mut frames) {
            if let HostMessage::Reply { id, .. } = message {
                answered.push(id);
            }
        }
        answered
    }
}

/// The host's end of the plugin's input: a write waits until the plugin
/// reads, as on a full pipe.
struct HostWrites(Arc<Input>);

impl Write for HostWrites {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut reads = self.0.reads.lock().unwrap();
        while !*reads {
            reads = self.0.reading.wait(reads).unwrap();
        }
        drop(reads);
        self.0.received.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The plugin's output: `frames`, then silence until it is killed.
struct PluginWrites {
    frames: Cursor<Vec<u8>>,
    killed: Receiver<()>,
}

impl Read for PluginWrites {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        match self.frames.read(into)? {
            0 => {
                let _ = self.killed.recv();
                Ok(0)
            }
            read => Ok(read),
        }
    }
}

#[derive(Debug)]
struct Child {
    alive: Option<Sender<()>>,
    input: Arc<Input>,
}

impl PluginChild for Child {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        None
    }

    fn kill(&mut self) {
        self.alive = None;
        self.input.read_now();
    }
}

/// Starts a plugin that welcomes and sends `requests` requests at once.
#[derive(Debug)]
struct Pipelining {
    requests: u64,
    input: Arc<Input>,
}

impl PluginLauncher for Pipelining {
    fn launch(&self, _: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        let mut frames = Vec::new();
        let welcome = PluginMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            plugin_id: "org.openrecord.example".into(),
            plugin_version: "1.0.0".into(),
        };
        write_frame(&mut frames, &welcome).unwrap();
        for id in 0..self.requests {
            let call = Call::Notify { text: "hi".into() };
            write_frame(&mut frames, &PluginMessage::Request { id, call }).unwrap();
        }
        let (alive, killed) = mpsc::channel();
        Ok(PluginPipes {
            input: Box::new(HostWrites(Arc::clone(&self.input))),
            output: Box::new(PluginWrites {
                frames: Cursor::new(frames),
                killed,
            }),
            child: Box::new(Child {
                alive: Some(alive),
                input: Arc::clone(&self.input),
            }),
        })
    }
}

/// A supervisor of a plugin granted `capabilities` that sends a second's
/// worth of notifications at once, how many that is, and its input.
fn pipelining(capabilities: &[Capability]) -> (Supervisor, Quotas, Arc<Input>) {
    let manifest = PluginManifest {
        id: PluginId::parse("org.openrecord.example").unwrap(),
        name: "Example".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 0)),
        capabilities: capabilities.to_vec(),
        limits: PluginLimits::DEFAULT,
    };
    let quotas = Quotas {
        // No heartbeat: the script answers none.
        heartbeat_every: Duration::from_secs(3600),
        ..Quotas::for_gate(&CapabilityGate::new(&manifest, capabilities).unwrap())
    };
    let input = Arc::new(Input::default());
    let launch = Launch {
        program: PathBuf::from("in-memory"),
        args: Vec::new(),
        working_dir: PathBuf::new(),
    };
    let mut supervisor = Supervisor::new(manifest, capabilities, launch)
        .unwrap()
        .with_quotas(quotas)
        .with_launcher(Arc::new(Pipelining {
            requests: u64::from(quotas.messages_per_second),
            input: Arc::clone(&input),
        }));
    supervisor.enable().unwrap();
    (supervisor, quotas, input)
}

#[test]
fn a_second_of_requests_sent_at_once_is_answered_before_the_plugin_reads() {
    let (mut supervisor, quotas, input) = pipelining(&[]);
    let requests = u64::from(quotas.messages_per_second);

    // Every request is served while the plugin has read nothing yet.
    let started = Instant::now();
    while supervisor.activity().refused < requests {
        assert!(started.elapsed() < PATIENCE, "{:?}", supervisor.activity());
        supervisor.poll(&mut Count::default());
        assert_eq!(supervisor.activity().last_fault, None);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(supervisor.state(), PluginState::Running);

    // It then reads them all.
    input.read_now();
    while (input.answered().len() as u64) < requests {
        assert!(started.elapsed() < PATIENCE, "answers missing");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(input.answered(), (0..requests).collect::<Vec<_>>());
}

#[test]
fn a_flood_of_notifications_is_refused_beyond_the_minutes_quota() {
    let (mut supervisor, quotas, _input) = pipelining(&[Capability::Notify]);
    let requests = u64::from(quotas.messages_per_second);
    let mut shown = Count::default();
    let started = Instant::now();
    while supervisor.activity().done + supervisor.activity().refused < requests {
        assert!(started.elapsed() < PATIENCE, "{:?}", supervisor.activity());
        supervisor.poll(&mut shown);
        thread::sleep(Duration::from_millis(1));
    }
    // Only the first ones reach the app, and a refusal is no fault. (The
    // patience is a minute at most, the length of the quota's window.)
    assert_eq!(shown.0, 10);
    assert_eq!(supervisor.activity().refused, requests - 10);
    assert_eq!(supervisor.state(), PluginState::Running);
}
