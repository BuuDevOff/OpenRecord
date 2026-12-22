//! Web pages drawn by a process of their own (ADR-0313).
//!
//! The app's side, [`BrowserPageProcesses`], opens each page in a new
//! process started through the plugin launcher: a job object with a memory
//! limit and a processor share, ended with Open Record, given an empty
//! environment and only its two pipes. The process is this same program
//! started with [`HOST_ARGUMENT`]; [`run_host_step`] recognises it before
//! anything else of the app runs, so it opens no window, log, setting or
//! credential store of the app.
//!
//! The page's side draws through the system's WebView2 runtime on Windows
//! (`webview`), never through an engine Open Record ships. The pictures
//! come back over the pipe ([`protocol`]).
//!
//! Every process has a browser profile folder of its own, empty when it
//! starts and removed when it ends ([`profile`]).
//!
//! Nothing here runs before a page is opened: building
//! [`BrowserPageProcesses`] starts and touches nothing.
//!
//! An address can hold a private token: no message of this module logs
//! one, nor a path.

pub mod host;
pub mod policy;
pub mod profile;
pub mod protocol;
mod session;
#[cfg(windows)]
mod webview;

pub use session::{BrowserPageProcesses, Timings};

/// The argument that starts this program as a page's process.
pub const HOST_ARGUMENT: &str = "--browser-source-host";

/// If this process was started to draw a page, draw it until the app
/// closes its pipe, and return the exit code. `None`: this is the app.
#[must_use]
pub fn run_host_step() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    (arguments.next()? == *HOST_ARGUMENT).then(run_host)
}

#[cfg(windows)]
fn run_host() -> i32 {
    webview::prepare_process();
    let served = host::serve(
        std::io::stdin(),
        std::io::stdout().lock(),
        &mut webview::open,
    );
    i32::from(served.is_err())
}

/// No page is drawn outside Windows yet: the app opens none there.
#[cfg(not(windows))]
fn run_host() -> i32 {
    1
}
