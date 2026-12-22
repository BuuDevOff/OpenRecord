//! A plugin process and its two pipes (ADR-0215).
//!
//! The host never blocks on a plugin: a reader thread decodes what the
//! plugin writes into a bounded queue, and a writer thread sends what the
//! host queues. A plugin that stops reading fills its queue and is seen
//! as unresponsive; one that floods is slowed by the bounded queue and
//! caught by the message rate quota.
//!
//! The process starts with a cleared environment, in the folder the host
//! names, with its standard error dropped, and on Windows without a
//! console window. It is killed when [`PluginProcess`] is dropped.

use std::ffi::OsString;
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError};
use std::thread;
use std::time::Duration;

use crate::protocol::{read_frame, write_frame, HostMessage, PluginMessage, ProtocolError};

/// Messages the reader may hold before the plugin's writes wait.
const INBOUND_QUEUE: usize = 64;

/// Messages the host may queue before the plugin counts as not reading.
const OUTBOUND_QUEUE: usize = 16;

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
    child: Child,
    inbound: Receiver<Result<PluginMessage, ProtocolError>>,
    outbound: SyncSender<HostMessage>,
}

impl PluginProcess {
    /// Start `launch`'s program with piped standard input and output.
    pub fn spawn(launch: &Launch) -> std::io::Result<Self> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .current_dir(&launch.working_dir)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        hide_console(&mut command);
        let mut child = command.spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::other("the plugin pipes were not created"));
        };
        let inbound = start_reader(stdout);
        let outbound = start_writer(stdin);
        match (inbound, outbound) {
            (Ok(inbound), Ok(outbound)) => Ok(Self {
                child,
                inbound,
                outbound,
            }),
            (Err(error), _) | (_, Err(error)) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }

    /// Queue `message` for the plugin without waiting.
    pub fn send(&self, message: HostMessage) -> Result<(), SendError> {
        self.outbound
            .try_send(message)
            .map_err(|error| match error {
                TrySendError::Full(_) => SendError::NotReading,
                TrySendError::Disconnected(_) => SendError::Closed,
            })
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

    /// Stop the process now and wait for it.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for PluginProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

fn start_reader(
    stdout: ChildStdout,
) -> std::io::Result<Receiver<Result<PluginMessage, ProtocolError>>> {
    let (sender, receiver) = mpsc::sync_channel(INBOUND_QUEUE);
    thread::Builder::new()
        .name("plugin-reader".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let read = read_frame::<_, PluginMessage>(&mut reader);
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

fn start_writer(stdin: ChildStdin) -> std::io::Result<SyncSender<HostMessage>> {
    let (sender, receiver) = mpsc::sync_channel::<HostMessage>(OUTBOUND_QUEUE);
    thread::Builder::new()
        .name("plugin-writer".into())
        .spawn(move || {
            let mut writer = BufWriter::new(stdin);
            while let Ok(message) = receiver.recv() {
                if write_frame(&mut writer, &message).is_err() {
                    break;
                }
            }
        })?;
    Ok(sender)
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
