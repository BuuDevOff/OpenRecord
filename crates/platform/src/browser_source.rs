//! Web pages drawn by a process of their own (ADR-0313).
//!
//! The app's side, [`BrowserPageProcesses`], opens each page in a new
//! process, given an empty environment and only its two pipes, and ended
//! with Open Record. On Windows the plugin launcher starts it, in a job
//! object with a memory limit and a processor share; elsewhere
//! `PageProcessLauncher`, which says what it limits. The process is this same program
//! started with [`HOST_ARGUMENT`]; [`run_host_step`] recognises it before
//! anything else of the app runs, so it opens no window, log, setting or
//! credential store of the app.
//!
//! The page's side draws through the system's WebView2 runtime on Windows
//! (`webview`), the system's WebKit on macOS (`webkit`) and a
//! Chromium-family browser of the computer on Linux (`chromium`,
//! ADR-0399), never through an engine Open Record ships. The pictures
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

#[cfg(target_os = "linux")]
mod chromium;
pub mod host;
#[cfg(unix)]
mod launcher;
#[cfg(any(unix, test))]
mod local_files;
pub mod policy;
pub mod profile;
pub mod protocol;
mod session;
#[cfg(target_os = "macos")]
mod webkit;
#[cfg(windows)]
mod webview;

#[cfg(unix)]
pub use launcher::PageProcessLauncher;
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

fn run_host() -> i32 {
    #[cfg(target_os = "linux")]
    use chromium as system;
    #[cfg(target_os = "macos")]
    use webkit as system;
    #[cfg(windows)]
    use webview as system;

    system::prepare_process();
    let served = host::serve(
        std::io::stdin(),
        std::io::stdout().lock(),
        &mut system::open,
    );
    i32::from(served.is_err())
}
