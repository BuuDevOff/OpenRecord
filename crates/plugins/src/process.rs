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
//! [`UnconfinedLauncher`] here starts it with the standard library, under
//! no limit, where the system has no launcher.

use std::ffi::OsString;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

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
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// [`PluginProcess::open_media`].
    pub fn spawn(
        launcher: &dyn PluginLauncher,
        launch: &Launch,
        limits: ProcessLimits,
        media: Arc<PluginMedia>,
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
        })?;
        match (
            start_reader(output, Arc::clone(&media)),
            start_writer(input),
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
) -> io::Result<Receiver<Result<PluginMessage, ProtocolError>>> {
    let (sender, receiver) = mpsc::sync_channel(INBOUND_QUEUE);
    thread::Builder::new()
        .name("plugin-reader".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let read = read_frame::<_, PluginMessage>(&mut reader);
                let read = match read {
                    Ok(Some(
                        message @ (PluginMessage::VideoFrame { .. }
                        | PluginMessage::NoFrame { .. }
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

fn start_writer(stdin: Box<dyn Write + Send>) -> io::Result<SyncSender<Outbound>> {
    let (sender, receiver) = mpsc::sync_channel::<Outbound>(OUTBOUND_QUEUE);
    thread::Builder::new()
        .name("plugin-writer".into())
        .spawn(move || {
            let mut writer = BufWriter::new(stdin);
            while let Ok(outbound) = receiver.recv() {
                if write_frame_with(&mut writer, &outbound.message, outbound.payload()).is_err() {
                    break;
                }
            }
        })?;
    Ok(sender)
}

/// Starts plugin processes with the standard library, under no limit:
/// the launcher where the system has none of its own, and the tests'.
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
        hide_console(&mut command);
        let mut child = command.spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("the plugin pipes were not created"));
        };
        Ok(PluginPipes {
            input: Box::new(stdin),
            output: Box::new(stdout),
            child: Box::new(UnconfinedChild(child)),
        })
    }
}

/// A process the standard library started: it never hits a limit.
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
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    /// `CREATE_NO_WINDOW`: a console program started by Open Record gets
    /// no console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}
