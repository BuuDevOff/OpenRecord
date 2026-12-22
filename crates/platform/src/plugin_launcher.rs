//! Plugin processes confined by Windows (ADR-0269).
//!
//! [`SystemPluginLauncher`] starts each plugin process in a job object of
//! its own:
//!
//! - **memory**: the process, and every process it starts, may commit at
//!   most [`ProcessLimits::memory_bytes`]; an allocation past it fails, the
//!   job posts a notice on its completion port, and
//!   [`PluginChild::limit_hit`] returns [`LimitHit::Memory`] from then on
//!   (the plugin host then stops the plugin);
//! - **processor**: a hard cap of [`ProcessLimits::processor_percent`] of
//!   the whole machine's processor time;
//! - **kill on close**: Open Record holds the only handle to the job, not
//!   inheritable; when Open Record ends, crash included, the system closes
//!   it and ends the plugin and its children;
//! - **die on unhandled exception**: no error report dialog for a plugin.
//!
//! It runs with less than the user's rights ([`rights`]): no privilege, at
//! low integrity, so Windows refuses it every write outside its own
//! working folder, which the launch opens to it, and every way into the
//! user's other programs.
//!
//! The process is created suspended, put in the job, then resumed: it
//! never runs outside it. It inherits only its two pipes, named in an
//! explicit handle list; its standard error is no handle at all. Its
//! environment is empty, it starts in its working folder, and it gets no
//! console window.
//!
//! Nothing here runs before a plugin is started: building the launcher
//! opens nothing.
//!
//! [`ProcessLimits::memory_bytes`]: openrecord_application::ports::plugin_process::ProcessLimits::memory_bytes
//! [`ProcessLimits::processor_percent`]: openrecord_application::ports::plugin_process::ProcessLimits::processor_percent
//! [`PluginChild::limit_hit`]: openrecord_application::ports::plugin_process::PluginChild::limit_hit
//! [`LimitHit::Memory`]: openrecord_application::ports::plugin_process::LimitHit::Memory

mod rights;
mod win32;

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use openrecord_application::ports::plugin_process::{PluginLaunch, PluginLauncher, PluginPipes};

/// Starts plugin processes in a job object with their limits and the
/// least rights. The working folder of a launch becomes writable by any
/// low-integrity program: give each plugin a folder of its own.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPluginLauncher;

impl PluginLauncher for SystemPluginLauncher {
    fn launch(&self, launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        win32::launch(launch)
    }
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const SPACE: u16 = b' ' as u16;
const TAB: u16 = b'\t' as u16;
const NEWLINE: u16 = b'\n' as u16;

/// The command line of `program` with `args`, as the C runtime splits it
/// back, ending with a NUL. Refused when one holds a NUL.
fn command_line(program: &Path, args: &[OsString]) -> io::Result<Vec<u16>> {
    let mut line = Vec::new();
    // The program is quoted whole: the runtime reads it up to the next
    // quote, which a path cannot hold.
    line.push(QUOTE);
    line.extend(checked(program.as_os_str())?);
    line.push(QUOTE);
    for arg in args {
        line.push(SPACE);
        append_arg(&mut line, &checked(arg)?);
    }
    line.push(0);
    Ok(line)
}

/// `path` as a NUL-ended wide string. Refused when it holds a NUL.
fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    let mut wide = checked(path.as_os_str())?;
    wide.push(0);
    Ok(wide)
}

fn checked(text: &OsStr) -> io::Result<Vec<u16>> {
    let wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a NUL in a plugin's command line",
        ));
    }
    Ok(wide)
}

/// Append one argument: quoted when empty or holding a blank, its quotes
/// and the backslashes before them escaped.
fn append_arg(line: &mut Vec<u16>, arg: &[u16]) {
    let quoted = arg.is_empty() || arg.iter().any(|&c| matches!(c, SPACE | TAB | NEWLINE));
    if quoted {
        line.push(QUOTE);
    }
    let mut backslashes = 0;
    for &c in arg {
        if c == BACKSLASH {
            backslashes += 1;
        } else {
            if c == QUOTE {
                line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(c);
    }
    if quoted {
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(program: &str, args: &[&str]) -> String {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let wide = command_line(Path::new(program), &args).unwrap();
        assert_eq!(wide.last(), Some(&0));
        String::from_utf16(&wide[..wide.len() - 1]).unwrap()
    }

    #[test]
    fn the_program_is_quoted_whole_even_with_spaces() {
        assert_eq!(
            line(r"C:\Open Source\plugin.exe", &[]),
            r#""C:\Open Source\plugin.exe""#
        );
    }

    #[test]
    fn arguments_are_quoted_and_escaped_as_the_c_runtime_splits_them() {
        assert_eq!(
            line(r"C:\p.exe", &["plain", "two words", "", r#"say "hi""#]),
            r#""C:\p.exe" plain "two words" "" "say \"hi\"""#
        );
        assert_eq!(
            line(r"C:\p.exe", &[r"C:\a dir\", r#"a\"b"#, r"tail\\"]),
            r#""C:\p.exe" "C:\a dir\\" a\\\"b tail\\"#
        );
    }

    #[test]
    fn a_nul_is_refused() {
        let args = [OsString::from("a\0b")];
        let refused = command_line(Path::new(r"C:\p.exe"), &args).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
        assert!(wide_path(Path::new("C:\\a\0b")).is_err());
    }

    #[test]
    fn building_the_launcher_starts_and_opens_nothing() {
        // A unit value: no job, no pipe and no process until a launch.
        assert_eq!(std::mem::size_of::<SystemPluginLauncher>(), 0);
    }
}
