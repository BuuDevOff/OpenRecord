//! A plugin process and its two pipes (ADR-0215).
//!
//! The host never blocks on a plugin: a reader thread decodes what the
//! plugin writes into a bounded queue, and a writer thread sends what the
//! host queues. A plugin that stops reading fills its queue and is seen
//! as unresponsive; one that floods is slowed by the bounded queue and
//! caught by the message rate quota.
//!
//! The answers that carry media go from the reader thread straight to the
//! plugin's [`PluginMedia`], and only when they were asked for (ADR-0306).
//!
//! The process starts with a cleared environment, in the folder the host
//! names, with its standard error dropped, and on Windows without a
//! console window. It is killed when [`PluginProcess`] is dropped.
//!
//! A [`PluginLauncher`] starts it (ADR-0269): Open Record's launcher on
//! Windows confines it to its memory limit and processor share, ends it
//! with Open Record and hands it only its pipes. The
//! [`UnconfinedLauncher`] here starts it with the standard library, where
//! the system has no launcher: on Linux and macOS (ADR-0398).
//!
//! What that means there, for a plugin that is a program: it runs with all
//! the rights of the user, as any program they start, with no share of the
//! processor set. On Linux it may hold no more memory than its manifest
//! says; on macOS nothing holds it. Stopping it stops the programs it
//! started, unless it had already ended by itself. When Open Record ends without stopping it, a crash included,
//! its pipes close, which tells it to end but does not force it to.
//! Plugins that are components are not concerned: the WebAssembly sandbox
//! holds them the same way on every system (ADR-0311).

use std::ffi::OsString;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::audio::{RealtimeClass, RealtimeGuard, RealtimeThreads};
use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes, ProcessLimits,
};

use crate::media::{Outbound, PluginMedia, Roles};
use crate::protocol::media::read_payload;
use crate::protocol::{read_frame, write_frame_with, HostMessage, PluginMessage, ProtocolError};

/// The share of the machine's processor time a plugin process may take,
/// in percent: half, so a plugin that spins cannot starve a recording.
pub const PROCESSOR_PERCENT: u8 = 50;

/// Messages the reader may hold before the plugin's writes wait.
const INBOUND_QUEUE: usize = 64;

/// Messages the host may queue before the plugin counts as not reading.
/// A plugin may send many requests at once and read the answers after, so
/// this holds the answers to two seconds of messages at the default rate
/// (200 each) and the host's own messages. One that never reads fills it,
/// or misses a heartbeat first.
const OUTBOUND_QUEUE: usize = 512;

/// How to start a plugin process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The executable: the manifest's entry for this system, inside the
    /// plugin's version folder.
    pub program: PathBuf,
    /// Arguments, none for a plugin installed from a package.
    pub args: Vec<OsString>,
    /// The working folder: the plugin's data folder.
    pub working_dir: PathBuf,
}

/// What came from the plugin.
#[derive(Debug, Clone, PartialEq)]
pub enum Inbound {
    /// A message.
    Message(PluginMessage),
    /// Nothing yet.
    Nothing,
    /// The pipe closed: the process ended or closed its output.
    Closed,
    /// A frame that is not a message of the protocol. The reader stops.
    Broken(ProtocolError),
}

/// Why a message could not be queued for the plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// The plugin does not read what the host sends.
    NotReading,
    /// The pipe closed.
    Closed,
}

/// A running plugin process.
#[derive(Debug)]
pub struct PluginProcess {
    child: Box<dyn PluginChild>,
    inbound: Receiver<Result<PluginMessage, ProtocolError>>,
    outbound: SyncSender<Outbound>,
    media: Arc<PluginMedia>,
    /// The number `media` was opened with, once it was.
    media_run: Option<u64>,
}

impl PluginProcess {
    /// Start `launch`'s program through `launcher`, under `limits`, with
    /// piped standard input and output. `media` takes the pictures and
    /// the sound the plugin answers with, none until
    /// [`PluginProcess::open_media`]. With `realtime` the threads of its
    /// pipes are raised and its process runs before those that can wait.
    pub fn spawn(
        launcher: &dyn PluginLauncher,
        launch: &Launch,
        limits: ProcessLimits,
        media: Arc<PluginMedia>,
        realtime: Option<&Arc<dyn RealtimeThreads>>,
    ) -> io::Result<Self> {
        let PluginPipes {
            input,
            output,
            mut child,
        } = launcher.launch(&PluginLaunch {
            program: &launch.program,
            args: &launch.args,
            working_dir: &launch.working_dir,
            limits,
            in_time: realtime.is_some(),
        })?;
        match (
            start_reader(output, Arc::clone(&media), realtime.cloned()),
            start_writer(input, realtime.cloned()),
        ) {
            (Ok(inbound), Ok(outbound)) => Ok(Self {
                child,
                inbound,
                outbound,
                media,
                media_run: None,
            }),
            (Err(error), _) | (_, Err(error)) => {
                child.kill();
                Err(error)
            }
        }
    }

    /// Queue `message` for the plugin without waiting.
    pub fn send(&self, message: HostMessage) -> Result<(), SendError> {
        self.outbound
            .try_send(message.into())
            .map_err(|error| match error {
                TrySendError::Full(_) => SendError::NotReading,
                TrySendError::Disconnected(_) => SendError::Closed,
            })
    }

    /// The way to the plugin, for what is sent to it from another thread.
    pub(crate) fn outbound(&self) -> SyncSender<Outbound> {
        self.outbound.clone()
    }

    /// Let media cross, as `roles` allow, until the process ends.
    pub(crate) fn open_media(&mut self, roles: Roles) {
        self.media_run = Some(self.media.open(self.outbound.clone(), roles));
    }

    /// The next message, waiting at most `wait` (not at all when zero).
    pub fn receive(&self, wait: Duration) -> Inbound {
        let received = if wait.is_zero() {
            self.inbound.try_recv().map_err(|error| match error {
                TryRecvError::Empty => RecvTimeoutError::Timeout,
                TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
            })
        } else {
            self.inbound.recv_timeout(wait)
        };
        match received {
            Ok(Ok(message)) => Inbound::Message(message),
            Ok(Err(error)) => Inbound::Broken(error),
            Err(RecvTimeoutError::Timeout) => Inbound::Nothing,
            Err(RecvTimeoutError::Disconnected) => Inbound::Closed,
        }
    }

    /// A limit the process went beyond, if any so far. Never waits.
    pub fn limit_hit(&mut self) -> Option<LimitHit> {
        self.child.limit_hit()
    }

    /// The code the process ended with, `None` while it runs or when its
    /// launcher cannot tell. Never waits.
    pub fn exit_code(&mut self) -> Option<u32> {
        self.child.exit_code()
    }

    /// Stop the process now and wait for it.
    pub fn kill(&mut self) {
        if let Some(run) = self.media_run.take() {
            self.media.close(run);
        }
        self.child.kill();
    }
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

fn start_reader(
    stdout: Box<dyn Read + Send>,
    media: Arc<PluginMedia>,
    realtime: Option<Arc<dyn RealtimeThreads>>,
) -> io::Result<Receiver<Result<PluginMessage, ProtocolError>>> {
    let (sender, receiver) = mpsc::sync_channel(INBOUND_QUEUE);
    thread::Builder::new()
        .name("plugin-reader".into())
        .spawn(move || {
            let _raised = raise(realtime.as_deref());
            let mut reader = BufReader::new(stdout);
            loop {
                let read = read_frame::<_, PluginMessage>(&mut reader);
                let read = match read {
                    Ok(Some(
                        message @ (PluginMessage::VideoFrame { .. }
                        | PluginMessage::NoFrame { .. }
                        | PluginMessage::FilteredFrame { .. }
                        | PluginMessage::AudioBlock { .. }
                        | PluginMessage::SoundBlock { .. }),
                    )) => match media
                        .payload_of(&message)
                        .and_then(|bytes| read_payload(&mut reader, bytes))
                    {
                        Ok(payload) => {
                            media.deliver(&message, payload);
                            continue;
                        }
                        Err(error) => Err(error),
                    },
                    other => other,
                };
                let stop = !matches!(read, Ok(Some(_)));
                let item = match read {
                    Ok(Some(message)) => Ok(message),
                    Ok(None) => break,
                    Err(error) => Err(error),
                };
                if sender.send(item).is_err() || stop {
                    break;
                }
            }
        })?;
    Ok(receiver)
}

/// Raise this thread, as long as the guard is kept.
fn raise(realtime: Option<&dyn RealtimeThreads>) -> Option<Box<dyn RealtimeGuard>> {
    realtime?.promote_current_thread(RealtimeClass::Audio)
}

fn start_writer(
    stdin: Box<dyn Write + Send>,
    realtime: Option<Arc<dyn RealtimeThreads>>,
) -> io::Result<SyncSender<Outbound>> {
    let (sender, receiver) = mpsc::sync_channel::<Outbound>(OUTBOUND_QUEUE);
    thread::Builder::new()
        .name("plugin-writer".into())
        .spawn(move || {
            let _raised = raise(realtime.as_deref());
            let mut writer = BufWriter::new(stdin);
            while let Ok(outbound) = receiver.recv() {
                if write_frame_with(&mut writer, &outbound.message, outbound.payload()).is_err() {
                    break;
                }
            }
        })?;
    Ok(sender)
}

/// Starts plugin processes with the standard library, under no limit but,
/// on Linux, that of their memory: the launcher where the system has none of its own, and the tests'.
/// Only the pipes the standard library opens reach the process, unless
/// another part of the program made a handle inheritable.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnconfinedLauncher;

impl PluginLauncher for UnconfinedLauncher {
    fn launch(&self, launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        let mut command = Command::new(launch.program);
        command
            .args(launch.args)
            .current_dir(launch.working_dir)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        set_apart(&mut command);
        let mut child = command.spawn()?;
        #[cfg(target_os = "linux")]
        if let Err(error) = limit_memory(&child, launch.limits) {
            end(&mut child);
            return Err(error);
        }
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            end(&mut child);
            return Err(io::Error::other("the plugin pipes were not created"));
        };
        Ok(PluginPipes {
            input: Box::new(stdin),
            output: Box::new(stdout),
            child: Box::new(UnconfinedChild(child)),
        })
    }
}

/// A process the standard library started: it never tells of a limit. On
/// Linux an allocation past the plugin's memory is refused, and a plugin
/// that ends for it is told as one that stopped.
#[derive(Debug)]
struct UnconfinedChild(Child);

impl PluginChild for UnconfinedChild {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        None
    }

    fn exit_code(&mut self) -> Option<u32> {
        let ended = self.0.try_wait().ok()??;
        ended.code().map(i32::cast_unsigned)
    }

    fn kill(&mut self) {
        end(&mut self.0);
    }
}

/// End `child` and, on Linux and macOS, the programs it started, which are
/// in its process group. One that had ended by itself leaves those running. On Windows they are the job's (ADR-0269).
fn end(child: &mut Child) {
    // Only while it runs: once it has ended and been waited for, its number
    // may be another program's.
    #[cfg(unix)]
    if matches!(child.try_wait(), Ok(None)) {
        let group = i32::try_from(child.id()).ok();
        if let Some(group) = group.and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Refuse the process, and each program it starts, more memory than the
/// plugin's limit: what it may write to and shares with nobody.
#[cfg(target_os = "linux")]
fn limit_memory(child: &Child, limits: ProcessLimits) -> io::Result<()> {
    use rustix::process::{prlimit, Pid, Resource, Rlimit};

    let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    let most = Some(limits.memory_bytes);
    let limit = Rlimit {
        current: most,
        maximum: most,
    };
    match prlimit(pid, Resource::Data, limit) {
        // One that has ended already is told by its pipes.
        Ok(_) | Err(rustix::io::Errno::SRCH) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// `CREATE_NO_WINDOW`: a console program started by Open Record gets no
/// console window.
#[cfg(windows)]
fn set_apart(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// In a process group of its own, so that what it starts ends with it, and
/// Ctrl+C in Open Record's terminal is not for it.
#[cfg(unix)]
fn set_apart(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::time::Instant;

    use super::*;

    fn shell(script: &str, memory_bytes: u64) -> PluginPipes {
        let folder = std::env::temp_dir();
        UnconfinedLauncher
            .launch(&PluginLaunch {
                in_time: false,
                program: Path::new("/bin/sh"),
                args: &["-c".into(), script.into()],
                working_dir: &folder,
                limits: ProcessLimits {
                    memory_bytes,
                    processor_percent: PROCESSOR_PERCENT,
                },
            })
            .unwrap()
    }

    #[test]
    fn stopping_a_plugin_stops_what_it_started() {
        // The second one holds the output open: it closes once both ended.
        let mut pipes = shell("/bin/sleep 600 & echo ready; wait", 256 << 20);
        let mut ready = [0_u8; 6];
        pipes.output.read_exact(&mut ready).unwrap();
        assert_eq!(&ready, b"ready\n");
        let began = Instant::now();
        pipes.child.kill();
        assert_eq!(pipes.output.read_to_end(&mut Vec::new()).unwrap(), 0);
        assert!(began.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_plugin_that_ended_is_not_signalled_by_its_old_number() {
        // Its child stays in the group: it would end if the group were
        // still signalled.
        let mut pipes = shell("(/bin/sleep 1; echo alive) & exit 0", 256 << 20);
        while pipes.child.exit_code().is_none() {
            thread::sleep(Duration::from_millis(5));
        }
        pipes.child.kill();
        let mut said = String::new();
        pipes.output.read_to_string(&mut said).unwrap();
        assert_eq!(said, "alive\n");
    }

    #[test]
    fn a_plugin_gets_no_environment_and_nothing_but_its_pipes() {
        let mut pipes = shell("echo \"[$HOME$USER]\"", 256 << 20);
        let mut said = String::new();
        pipes.output.read_to_string(&mut said).unwrap();
        assert_eq!(said, "[]\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_plugin_is_refused_more_memory_than_its_limit() {
        // Started once the limit is set: it waits for a line first. `tail`
        // keeps a line without an end whole in memory.
        let script = "read go; head -c 100000000 /dev/zero | tail -n 1 | wc -c";
        for (limit, whole) in [(16_u64 << 20, false), (1 << 30, true)] {
            let mut pipes = shell(script, limit);
            pipes.input.write_all(b"go\n").unwrap();
            let mut said = String::new();
            pipes.output.read_to_string(&mut said).unwrap();
            assert_eq!(said.trim() == "100000000", whole, "{limit}: {said}");
            pipes.child.kill();
        }
    }
}
