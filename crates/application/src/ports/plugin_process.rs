//! Starting a plugin process inside the limits the system enforces
//! (ADR-0269).
//!
//! The plugin host starts every plugin process through a
//! [`PluginLauncher`]. A launcher of the system puts the process under a
//! memory limit and a processor share it cannot leave, so that it ends
//! with Open Record, and hands it only its two pipes. The host polls the
//! [`PluginChild`] for a limit the process went beyond and treats one as
//! a crash with that reason.
//!
//! Plain standard types only: the pipes are boxed readers and writers,
//! and the child is a trait object, so the plugin host needs no system
//! crate and a launcher needs no plugin crate.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;

/// What a plugin process may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessLimits {
    /// Memory the process (and every process it starts) may commit, in
    /// bytes. An allocation past it fails, and the host stops the plugin.
    pub memory_bytes: u64,
    /// The share of the whole machine's processor time the process may
    /// take, in percent (1 to 100). More is not refused; the process is
    /// made to wait.
    pub processor_percent: u8,
}

/// A limit a plugin process went beyond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LimitHit {
    /// It asked for more memory than [`ProcessLimits::memory_bytes`].
    Memory,
    /// One call into it ran longer than its call budget: only a plugin
    /// that runs in the sandbox has one (ADR-0311).
    CallTime,
}

/// How to start a plugin process.
#[derive(Debug, Clone, Copy)]
pub struct PluginLaunch<'a> {
    /// The executable, an absolute path.
    pub program: &'a Path,
    /// Its arguments.
    pub args: &'a [OsString],
    /// The folder it starts in.
    pub working_dir: &'a Path,
    /// What it may use.
    pub limits: ProcessLimits,
    /// Whether it answers in time or not at all: it processes sound the
    /// user hears now. A launcher that can runs it before the programs that
    /// can wait (ADR-0449).
    pub in_time: bool,
}

/// A started plugin process, as its launcher sees it.
pub trait PluginChild: Send + fmt::Debug {
    /// A limit the process went beyond, if any so far. Never waits.
    /// Once a limit is hit, it is returned at every later call.
    fn limit_hit(&mut self) -> Option<LimitHit>;

    /// The code the process ended with, `None` while it runs or when the
    /// launcher cannot tell. Never waits. On Windows a process the system
    /// could not finish starting ends with the reason, an `NTSTATUS`.
    fn exit_code(&mut self) -> Option<u32> {
        None
    }

    /// End the process, and every process it started, and wait for it.
    /// Calling it again does nothing.
    fn kill(&mut self);
}

/// A started plugin process and the host's ends of its two pipes.
pub struct PluginPipes {
    /// What the host writes reaches the plugin's standard input.
    pub input: Box<dyn Write + Send>,
    /// What the plugin writes on its standard output.
    pub output: Box<dyn Read + Send>,
    /// The process.
    pub child: Box<dyn PluginChild>,
}

impl fmt::Debug for PluginPipes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginPipes")
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

/// Starts plugin processes.
pub trait PluginLauncher: Send + Sync + fmt::Debug {
    /// Start `launch`'s program with a cleared environment, in its
    /// working folder, with no console window and its standard error
    /// dropped, its standard input and output piped to the host.
    fn launch(&self, launch: &PluginLaunch<'_>) -> io::Result<PluginPipes>;
}
