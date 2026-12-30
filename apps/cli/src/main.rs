//! `or`: Open Record from a terminal (ADR-0448). The installer puts it on
//! the PATH.
//!
//! It works on Open Record's files, whether the app runs or not, and only
//! on those the app reads again: it never opens the plugin host, which one
//! program at a time may hold. Each group of commands has a module.

mod command;
mod plugin;
mod script_host;

use std::io::{self, Write};
use std::process::ExitCode;

use openrecord_updates::ReleaseFiles;

use crate::command::{parse, Command, PluginCommand};
use crate::plugin::Plugins;

/// What a command could not do, as the user reads it.
type Failure = String;

fn main() -> ExitCode {
    if let Some(ended) = script_host::asked() {
        return ended;
    }
    let command = match parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(wrong) => {
            eprintln!("{wrong}");
            return ExitCode::from(2);
        }
    };
    let mut out = io::stdout().lock();
    match run(&command, &mut out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = out.flush();
            eprintln!("Error: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: &Command, out: &mut dyn Write) -> Result<(), Failure> {
    let plugin = match command {
        Command::Say(text) => {
            // A reader that left, as `or --help | head` does, is no error.
            let _ = writeln!(out, "{text}");
            return Ok(());
        }
        Command::Plugin(plugin) => plugin,
    };
    let config = openrecord_storage::config_dir()
        .ok_or("this account has no folder for Open Record's settings.")?;
    let plugins = Plugins::of(&config);
    match plugin {
        PluginCommand::Add(what) => plugins.add(what, &ReleaseFiles::new(), out),
        PluginCommand::Delete(what) => plugins.delete(what, out),
        PluginCommand::List => plugins.list(out),
    }
}
