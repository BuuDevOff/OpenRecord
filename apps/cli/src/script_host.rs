//! `or script-host <entry> --package <folder>`: the process a script runs in
//! (ADR-0454). Open Record starts it for each script the user turned on;
//! `--help` says nothing of it, as it is no use to anybody else.
//!
//! Its standard output is the protocol's: this is looked at before anything
//! may be printed.

use std::ffi::OsString;
use std::process::ExitCode;

use openrecord_plugin_scripts::{on_standard_pipes, Asked};
use openrecord_plugins::host::SCRIPT_HOST_COMMAND;

/// Run the script the command line asks for, if it is this command.
pub fn asked() -> Option<ExitCode> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != SCRIPT_HOST_COMMAND {
        return None;
    }
    let arguments: Vec<OsString> = arguments.collect();
    let ran = Asked::read(&arguments).is_some_and(on_standard_pipes);
    Some(if ran {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
