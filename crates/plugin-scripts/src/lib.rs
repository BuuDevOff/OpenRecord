//! Runs a plugin that is a script (ADR-0454): an ES module in QuickJS or a
//! Lua 5.4 file.
//!
//! Open Record starts `or script-host <entry> --package <folder>` as it
//! starts any plugin process, and that command calls [`run`], which speaks
//! protocol 1 on the two pipes in the script's place. The script never sees
//! the protocol: it gives functions (`draw`, `audio`, `filter`...) that are
//! called one at a time.
//!
//! **What a script can do is what is offered here.** The engines are built
//! without their system parts: no file, process, network or environment. A
//! script reads the files of its own package, which its manifest lists, and
//! asks Open Record for the rest, which checks its permissions as those of
//! any plugin.
//!
//! **A script that goes wrong ends alone.** Its memory is limited, and one
//! call lasts [`clock::CALL_LIMIT`] at most: the engine is interrupted, and a
//! script that still does not return is ended with its process. Open Record
//! is told why, with the file and the line, and tells the user.
//!
//! Pixels and samples go to the engine without being copied: it is given the
//! memory they were read into, and what it answers with is written to the
//! pipe from where it is.

#![deny(missing_docs)]
#![deny(unsafe_code)]

mod asked;
mod buffers;
mod clock;
mod event;
mod files;
mod host;
mod js;
mod lua;
mod serve;
mod settings;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use clock::CALL_LIMIT;
pub use serve::{run, Ended};

/// The stack of the thread that runs a script: the engines keep to a part
/// of it.
const STACK_BYTES: usize = 16 * 1024 * 1024;

/// What `or script-host` was asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The script, a path in the package.
    pub entry: String,
    /// The folder of the package.
    pub package: PathBuf,
}

impl Asked {
    /// Read `<entry> --package <folder>`; `None` for anything else. Open
    /// Record writes them, never the package.
    #[must_use]
    pub fn read(arguments: &[OsString]) -> Option<Self> {
        let [entry, option, package] = arguments else {
            return None;
        };
        (option == "--package").then_some(Self {
            entry: entry.to_str()?.to_owned(),
            package: package.into(),
        })
    }
}

/// Run the script `asked` for on this process's standard input and output,
/// until Open Record stops it or it fails. `false` when it failed.
///
/// Nothing else may read or write them.
#[must_use]
pub fn on_standard_pipes(asked: Asked) -> bool {
    let working_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let run = move || {
        let (input, output) = standard_pipes()?;
        Ok::<_, std::io::Error>(run(&asked, &working_dir, input, output))
    };
    std::thread::Builder::new()
        .name("script".into())
        .stack_size(STACK_BYTES)
        .spawn(run)
        .and_then(|thread| {
            let ended = thread.join();
            ended.map_err(|_| std::io::Error::other("the script host panicked"))?
        })
        .is_ok_and(|ended| ended == Ended::Asked)
}

/// Both ends as plain files: Rust's own standard output looks for line ends
/// in what goes through it, pictures included.
#[cfg(windows)]
fn standard_pipes() -> std::io::Result<(std::fs::File, std::fs::File)> {
    use std::os::windows::io::AsHandle;

    let input = std::io::stdin().as_handle().try_clone_to_owned()?;
    let output = std::io::stdout().as_handle().try_clone_to_owned()?;
    Ok((input.into(), output.into()))
}

/// Both ends as plain files: Rust's own standard output looks for line ends
/// in what goes through it, pictures included.
#[cfg(unix)]
fn standard_pipes() -> std::io::Result<(std::fs::File, std::fs::File)> {
    use std::os::fd::AsFd;

    let input = std::io::stdin().as_fd().try_clone_to_owned()?;
    let output = std::io::stdout().as_fd().try_clone_to_owned()?;
    Ok((input.into(), output.into()))
}

/// Whether the script of the package in `folder`, whose entry is `entry`,
/// can be read: its own file and those it imports without condition are
/// parsed and none of its code is run. For an author's tools.
///
/// # Errors
///
/// What is wrong, with the file and the line.
pub fn check(folder: &Path, entry: &str) -> Result<(), String> {
    serve::check(folder, entry)
}
