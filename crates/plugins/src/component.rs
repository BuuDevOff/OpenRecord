//! Component plugins: WebAssembly components run by Open Record in a
//! sandbox (ADR-0064, ADR-0311).
//!
//! A [`ComponentLauncher`] is a [`PluginLauncher`] that starts no
//! program: it runs the component on a thread of its own and speaks
//! protocol 1 for it, on two pipes in memory. The
//! [`Supervisor`](crate::supervisor::Supervisor) therefore checks a
//! component as it checks a process: the same handshake, heartbeats,
//! capability gate, quotas, faults and restarts. What differs is on this
//! side of the pipes:
//!
//! - the component is linked to the interfaces its granted capabilities
//!   justify and to nothing else ([`check`]): no file, network, clock,
//!   environment or program of the system;
//! - its memory stops at the manifest's `memory_bytes` and each call into
//!   it at `call_budget_ms`: past either, it ends with a
//!   [`LimitHit`];
//! - ending it stops its code within one tick, wherever it is.
//!
//! The component's `init` runs once it is welcomed, then `tick` after
//! each heartbeat is answered, and `make-sound` each time Open Record asks
//! a sound source for its next block (ADR-0342). While the component waits for the answer
//! to a request, its heartbeats are answered for it.

mod budget;
mod pipe;
mod sandbox;

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes,
};
use openrecord_domain::plugin::{PluginKind, PluginManifest};
use wasmtime::Engine;

use self::budget::{start_ticking, Shared};
use self::pipe::{pipe, Channel, Reader, Writer};
use self::sandbox::{compile, engine, Host, Sandbox};
pub use self::sandbox::{ComponentError, MAX_COMPONENT_BYTES};
use crate::gate::CapabilityGate;
use crate::package::CheckedPackage;
use crate::protocol::media::samples_to_bytes;
use crate::protocol::{
    is_key, read_frame, write_frame, write_frame_with, Call, HostMessage, Outcome, PluginMessage,
    ProtocolError, Refusal, MAX_FRAME_BYTES, PROTOCOL_VERSION,
};
use crate::runtime::STORE_FOLDER;

/// Time from start to the component's welcome: it is compiled meanwhile,
/// which on a busy machine takes longer than starting a program.
pub const START_DEADLINE: Duration = Duration::from_secs(30);

/// How long ending a component waits for its thread. Its code stops
/// within a tick; compiling cannot be stopped, and ends on its own.
const END_WAIT: Duration = Duration::from_millis(250);

/// The stack of a component's thread: half a megabyte is the
/// component's, the rest the compiler's.
const STACK_BYTES: usize = 4 * 1024 * 1024;

/// Whether the component in `file` can run with the capabilities
/// `manifest` asks for: it compiles, imports only what they justify, and
/// has the shape of the world `openrecord:plugin/plugin`. Runs none of
/// its code. Takes as long as compiling it.
pub fn check(file: &Path, manifest: &PluginManifest) -> Result<(), ComponentError> {
    check_bytes(&read_component(file)?, manifest)
}

/// [`check`] on a component's `bytes`, of at most
/// [`MAX_COMPONENT_BYTES`].
pub(crate) fn check_bytes(bytes: &[u8], manifest: &PluginManifest) -> Result<(), ComponentError> {
    let gate = CapabilityGate::new(manifest, &manifest.capabilities)?;
    let engine = engine().map_err(|_| ComponentError::NotAComponent)?;
    compile(&engine, bytes, &gate).map(drop)
}

/// [`check`] on the entry of a package just checked, whose files are in
/// `folder`; nothing to do for a program or a script.
pub(crate) fn check_package(
    folder: &Path,
    package: &CheckedPackage,
) -> Result<(), PluginHostError> {
    let manifest = package.file.manifest();
    match manifest.kind {
        PluginKind::MediaProcess | PluginKind::Script | PluginKind::Effect => Ok(()),
        PluginKind::Component => check(&folder.join(package.entry.as_str()), manifest)
            .map_err(ComponentError::host_error),
    }
}

fn read_component(path: &Path) -> Result<Vec<u8>, ComponentError> {
    let file = File::open(path).map_err(|_| ComponentError::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(MAX_COMPONENT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ComponentError::Unreadable)?;
    if bytes.len() as u64 > MAX_COMPONENT_BYTES {
        return Err(ComponentError::TooLarge);
    }
    Ok(bytes)
}

/// Starts one plugin's component inside Open Record.
#[derive(Debug, Clone)]
pub struct ComponentLauncher {
    gate: CapabilityGate,
    version: String,
    call_budget_ms: u32,
}

impl ComponentLauncher {
    /// Start the component of `manifest`, linked to what `gate` holds.
    #[must_use]
    pub fn new(manifest: &PluginManifest, gate: CapabilityGate) -> Self {
        Self {
            gate,
            version: manifest.version.to_string(),
            call_budget_ms: manifest.limits.call_budget_ms,
        }
    }
}

impl PluginLauncher for ComponentLauncher {
    fn launch(&self, launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        let engine =
            engine().map_err(|_| io::Error::other("components do not run on this system"))?;
        let shared = Arc::new(Shared::default());
        start_ticking(engine.clone(), Arc::clone(&shared))?;
        let (to_component, from_host, inbound) = pipe();
        let (to_host, from_component, outbound) = pipe();
        let (running, done) = mpsc::channel();
        let task = Task {
            end: End(Arc::clone(&shared)),
            engine: engine.clone(),
            launcher: self.clone(),
            program: launch.program.to_path_buf(),
            store: launch.working_dir.join(STORE_FOLDER),
            memory: launch.limits.memory_bytes,
            link: Link {
                reader: from_host,
                writer: to_host,
                next_request: 0,
                ticks_due: false,
                sounds_due: VecDeque::new(),
            },
            running,
        };
        // Built first: if the thread does not start, the task and the
        // child are dropped, and with them the ticking thread ends.
        let child = ComponentChild {
            engine,
            shared,
            pipes: [inbound, outbound],
            done,
        };
        thread::Builder::new()
            .name("plugin-component".into())
            .stack_size(STACK_BYTES)
            .spawn(move || task.run())?;
        Ok(PluginPipes {
            input: Box::new(to_component),
            output: Box::new(from_component),
            child: Box::new(child),
        })
    }
}

/// The component as its supervisor sees it.
struct ComponentChild {
    engine: Engine,
    shared: Arc<Shared>,
    pipes: [Arc<Channel>; 2],
    /// Closes when the component's thread ends.
    done: Receiver<()>,
}

impl std::fmt::Debug for ComponentChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComponentChild").finish_non_exhaustive()
    }
}

impl PluginChild for ComponentChild {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        if self.shared.is_over_memory() {
            Some(LimitHit::Memory)
        } else if self.shared.is_over_time() {
            Some(LimitHit::CallTime)
        } else {
            None
        }
    }

    fn kill(&mut self) {
        self.shared.end();
        self.engine.increment_epoch();
        for pipe in &self.pipes {
            pipe.close();
        }
        match self.done.recv_timeout(END_WAIT) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {}
            Err(RecvTimeoutError::Timeout) => {
                // Only compiling lasts: the thread ends right after it.
                tracing::debug!("a component still compiles after it was ended");
            }
        }
    }
}

/// Ends the ticking thread with the component's.
struct End(Arc<Shared>);

impl Drop for End {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// What the component's thread owns.
struct Task {
    engine: Engine,
    launcher: ComponentLauncher,
    program: PathBuf,
    /// The folder that holds what the plugin stored.
    store: PathBuf,
    memory: u64,
    link: Link,
    end: End,
    /// Dropped last: the thread is done.
    running: Sender<()>,
}

impl Task {
    /// Run the component until it is asked to stop, ended, or fails. Its
    /// supervisor sees the pipes close.
    fn run(self) {
        let _running = self.running;
        let shared = Arc::clone(&self.end.0);
        let _end = self.end;
        let mut link = self.link;
        let Ok(Some(HostMessage::Hello { plugin_id, .. })) = read_frame(&mut link.reader) else {
            return;
        };
        let component = match read_component(&self.program)
            .and_then(|bytes| compile(&self.engine, &bytes, &self.launcher.gate))
        {
            Ok(component) => component,
            Err(error) => {
                tracing::warn!(plugin = %plugin_id, %error, "component not started");
                return;
            }
        };
        let welcome = PluginMessage::Welcome {
            protocol: PROTOCOL_VERSION,
            plugin_id: plugin_id.clone(),
            plugin_version: self.launcher.version,
        };
        if link.send(&welcome).is_err() {
            return;
        }
        let host = ComponentHost {
            link,
            store: self.store,
        };
        let served = Sandbox::new(
            &component,
            &self.launcher.gate,
            host,
            Arc::clone(&shared),
            self.memory,
            self.launcher.call_budget_ms,
        )
        .and_then(serve);
        if served.is_err() && !shared.is_ended() {
            // The error may quote the component: only its kind is kept.
            tracing::warn!(plugin = %plugin_id, "component stopped by a fault");
        }
    }
}

/// Call the component as heartbeats come, until the host says to stop.
fn serve(mut sandbox: Sandbox<ComponentHost>) -> wasmtime::Result<()> {
    sandbox.init()?;
    loop {
        // What came while the component ran or waited for an answer comes
        // first, its sound before its tick: it has a time to be ready by.
        if let Some((seq, ms)) = sandbox.host().link.sounds_due.pop_front() {
            let (sample_rate, channels, samples) = sandbox.make_sound(ms)?;
            let link = &mut sandbox.host().link;
            link.sound(seq, sample_rate, channels, &samples)?;
        } else if std::mem::take(&mut sandbox.host().link.ticks_due) {
            sandbox.tick()?;
        } else {
            match sandbox.host().link.receive()? {
                FromHost::Due => {}
                FromHost::Reply { .. } => return Err(wasmtime::format_err!("out of turn")),
                FromHost::Closed => return Ok(()),
            }
        }
    }
}

/// What the host sent that the component's side does not settle alone.
enum FromHost {
    /// A heartbeat, answered already, or sound to make: noted in the
    /// link, for the component's next turn.
    Due,
    Reply {
        id: u64,
        outcome: Outcome,
    },
    /// Asked to stop, answered already, or the pipe closed.
    Closed,
}

/// The component's ends of the two pipes, and protocol 1 on them.
struct Link {
    reader: Reader,
    writer: Writer,
    next_request: u64,
    /// A heartbeat came while the component waited for an answer.
    ticks_due: bool,
    /// The blocks of sound to make, oldest first. Open Record asks for no
    /// more than [`MAX_SOUNDS`](crate::media::MAX_SOUNDS) before the first
    /// is answered.
    sounds_due: VecDeque<(u64, u32)>,
}

impl Link {
    fn send(&mut self, message: &PluginMessage) -> Result<(), ProtocolError> {
        write_frame(&mut self.writer, message)
    }

    /// The next message. Heartbeats are answered here, so a component is
    /// not taken for a hung one while its host is slow.
    fn receive(&mut self) -> Result<FromHost, ProtocolError> {
        match read_frame(&mut self.reader)? {
            None => Ok(FromHost::Closed),
            Some(HostMessage::Ping { seq }) => {
                self.send(&PluginMessage::Pong { seq })?;
                self.ticks_due = true;
                Ok(FromHost::Due)
            }
            Some(HostMessage::MakeSound { seq, ms }) => {
                self.sounds_due.push_back((seq, ms));
                Ok(FromHost::Due)
            }
            Some(HostMessage::Reply { id, outcome }) => Ok(FromHost::Reply { id, outcome }),
            Some(HostMessage::Shutdown {}) => {
                self.send(&PluginMessage::Goodbye {})?;
                Ok(FromHost::Closed)
            }
            // A second hello, or media a component does not handle.
            Some(_) => Err(ProtocolError::Malformed),
        }
    }

    /// Answer `seq` with what the component made. Its size is checked by
    /// the host, as a program's is.
    fn sound(
        &mut self,
        seq: u64,
        sample_rate: u32,
        channels: u32,
        samples: &[f32],
    ) -> Result<(), ProtocolError> {
        let payload = samples_to_bytes(samples);
        let message = PluginMessage::SoundBlock {
            seq,
            sample_rate,
            channels: u8::try_from(channels).unwrap_or(u8::MAX),
            bytes: u32::try_from(payload.len()).unwrap_or(u32::MAX),
        };
        write_frame_with(&mut self.writer, &message, &payload)
    }

    /// Ask the host and wait for its answer. An error when the component
    /// was asked to stop meanwhile: its code goes no further.
    fn ask(&mut self, call: Call) -> wasmtime::Result<Outcome> {
        self.next_request += 1;
        let asked = self.next_request;
        match self.send(&PluginMessage::Request { id: asked, call }) {
            Ok(()) => {}
            // Refused as the host would, had it fitted a frame.
            Err(ProtocolError::TooLarge(_)) => return Ok(Outcome::Refused(Refusal::Invalid)),
            Err(error) => return Err(error.into()),
        }
        loop {
            match self.receive()? {
                FromHost::Due => {}
                FromHost::Reply { id, outcome } if id == asked => return Ok(outcome),
                FromHost::Reply { .. } => return Err(wasmtime::format_err!("another's answer")),
                FromHost::Closed => return Err(wasmtime::format_err!("asked to stop")),
            }
        }
    }
}

/// Does what the component asks through protocol 1, so its supervisor
/// checks each request; only reading back its own values is done here.
struct ComponentHost {
    link: Link,
    store: PathBuf,
}

impl Host for ComponentHost {
    fn log(&mut self, text: &str) -> wasmtime::Result<()> {
        match self.link.send(&PluginMessage::Log {
            text: text.to_owned(),
        }) {
            // Too long for a frame, so for a log line: dropped.
            Ok(()) | Err(ProtocolError::TooLarge(_)) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn notify(&mut self, text: &str) -> wasmtime::Result<Outcome> {
        self.link.ask(Call::Notify {
            text: text.to_owned(),
        })
    }

    fn store(&mut self, key: &str, value: &str) -> wasmtime::Result<Outcome> {
        self.link.ask(Call::Store {
            key: key.to_owned(),
            value: value.to_owned(),
        })
    }

    fn load(&mut self, key: &str) -> Result<Option<String>, Refusal> {
        load(&self.store, key)
    }
}

/// What `folder` keeps under `key`. The interface is linked only to a
/// component that holds `storage`, and a key is a plain file name, so
/// nothing outside the folder is read.
pub(crate) fn load(folder: &Path, key: &str) -> Result<Option<String>, Refusal> {
    if !is_key(key) {
        return Err(Refusal::Invalid);
    }
    let path = folder.join(key);
    match path.symlink_metadata() {
        Ok(found) if found.is_file() && found.len() <= MAX_FRAME_BYTES as u64 => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(_) | Err(_) => return Err(Refusal::Failed),
    }
    let mut value = String::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FRAME_BYTES as u64).read_to_string(&mut value))
        .map(|_| Some(value))
        .map_err(|_| Refusal::Failed)
}

#[cfg(test)]
#[path = "component/tests.rs"]
mod tests;
