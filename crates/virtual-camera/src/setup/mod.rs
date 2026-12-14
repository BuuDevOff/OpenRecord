//! Installing the Windows camera component from the app (ADR-0033).
//!
//! The Windows Camera Frame Server runs in Session 0 and loads the camera
//! media source through a machine-wide COM registration, so installing it
//! needs an administrator. Open Record does it itself: the app starts its
//! own executable again, elevated through the operating system's
//! permission prompt, with one of two command lines, and that process does
//! only this step and exits, without a window:
//!
//! - `--vcam-install <SID>` copies the camera component found next to the
//!   executable into `%ProgramFiles%\OpenRecord\VirtualCamera`, registers
//!   its CLSID and adds the account `<SID>` to the allow-list;
//! - `--vcam-uninstall` removes all of that.
//!
//! Anything else on a command line that mentions `--vcam-` is refused.
//! The component is only ever read from the fixed place next to the
//! running executable, never from an argument. The SID is an argument
//! because the administrator who answers the prompt may be another account
//! than the user who clicked (over-the-shoulder elevation), so the
//! elevated process cannot take it from its own token. It must be a user
//! account SID (`S-1-5-21-…` or `S-1-12-1-…`, four parts after the prefix,
//! and not a group), as the former install script required.
//!
//! This module is the logic, compiled and tested on every platform against
//! an in-memory machine. `windows::setup` holds the Win32 calls.

mod image;
mod machine;

use std::ffi::OsString;

pub use image::{check_component, pe_machine, ComponentError, MACHINE_ARM64, MACHINE_X64};
pub use machine::{
    install, install_dir, installed_component, uninstall, AccountKind, Facts, Installed, Machine,
    MachineError, MAX_COMPONENT_BYTES, THREADING_MODEL,
};

use crate::shared::security::Sid;

/// The argument that installs the component.
pub const INSTALL_ARGUMENT: &str = "--vcam-install";
/// The argument that removes the component.
pub const UNINSTALL_ARGUMENT: &str = "--vcam-uninstall";
/// Any argument starting with this makes the process the setup step.
const ARGUMENT_PREFIX: &str = "--vcam-";

/// The oldest Windows build with Media Foundation virtual cameras.
pub const MIN_WINDOWS_BUILD: u32 = 22_000;

/// What the elevated step was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Install, allowing this user account.
    Install(Sid),
    /// Remove the component.
    Uninstall,
}

/// How the process was started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandLine {
    /// No setup argument: start the app.
    App,
    /// Exactly one of the two setup command lines.
    Setup(Command),
    /// A setup argument, but not exactly one of the two command lines.
    Refused,
}

/// Read the command line, program name excluded.
pub fn parse_command_line<I>(arguments: I) -> CommandLine
where
    I: IntoIterator<Item = OsString>,
{
    let arguments: Vec<OsString> = arguments.into_iter().collect();
    let is_setup = arguments.iter().any(|argument| {
        argument
            .to_string_lossy()
            .get(..ARGUMENT_PREFIX.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(ARGUMENT_PREFIX))
    });
    if !is_setup {
        return CommandLine::App;
    }
    let texts: Option<Vec<&str>> = arguments.iter().map(|argument| argument.to_str()).collect();
    match texts.as_deref() {
        Some([INSTALL_ARGUMENT, sid]) => user_account_sid(sid)
            .map_or(CommandLine::Refused, |sid| {
                CommandLine::Setup(Command::Install(sid))
            }),
        Some([UNINSTALL_ARGUMENT]) => CommandLine::Setup(Command::Uninstall),
        _ => CommandLine::Refused,
    }
}

/// `text` if it is the SID of a user account: local or domain
/// (`S-1-5-21-a-b-c-rid`) or Microsoft Entra ID (`S-1-12-1-a-b-c-d`).
/// Built-in identities and well-known groups (Everyone, Users,
/// Administrators) are refused: they would let every member feed the
/// camera. Local and domain groups share the user form; the elevated step
/// asks Windows about those ([`Machine::account_kind`]).
#[must_use]
pub fn user_account_sid(text: &str) -> Option<Sid> {
    let sid = Sid::parse(text)?;
    let rest = text
        .strip_prefix("S-1-5-21-")
        .or_else(|| text.strip_prefix("S-1-12-1-"))?;
    (rest.split('-').count() == 4).then_some(sid)
}

/// The elevated step's result, as its exit code. Codes the step never
/// returns (a crash, for instance) read as [`Outcome::Failed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Done.
    Done,
    /// The command line was refused.
    BadArguments,
    /// No camera component next to the executable.
    ComponentMissing,
    /// The component next to the executable is not a camera source for
    /// this PC.
    InvalidComponent,
    /// The installed component is in use and could not be replaced or
    /// deleted.
    InUse,
    /// Not 64-bit Windows 11 on x64 or ARM64.
    Unsupported,
    /// A registry or file operation failed.
    Failed,
}

impl Outcome {
    const ALL: [Self; 7] = [
        Self::Done,
        Self::BadArguments,
        Self::ComponentMissing,
        Self::InvalidComponent,
        Self::InUse,
        Self::Unsupported,
        Self::Failed,
    ];

    /// The exit code. Small numbers other than 0 are avoided: they are
    /// what any failing program returns.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::BadArguments => 40,
            Self::ComponentMissing => 41,
            Self::InvalidComponent => 42,
            Self::InUse => 43,
            Self::Unsupported => 44,
            Self::Failed => 45,
        }
    }

    /// The outcome an exit code stands for.
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        Self::ALL
            .into_iter()
            .find(|outcome| u32::from(outcome.code()) == code)
            .unwrap_or(Self::Failed)
    }
}

#[cfg(test)]
mod tests;
