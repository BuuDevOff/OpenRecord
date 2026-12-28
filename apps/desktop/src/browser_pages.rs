//! The pages of browser sources, one table for the whole app (ADR-0313).
//!
//! The Production preview, the studio's Program view, the recorded and
//! streamed program, every other canvas and the virtual camera subscribe
//! to the same [`BrowserPages`] through
//! [`SceneInputs`](crate::scene_inputs) (ADR-0332), so a page shown in
//! several of them is one process: this program started again. On Windows
//! it is in a job object with its limits and the page is drawn by the
//! system's WebView2 runtime; on macOS by the system's WebKit; on Linux by
//! the Chromium, Chrome, Edge, Brave or Vivaldi of the computer (ADR-0399).
//!
//! Building the table reads the switch file and nothing else: no process,
//! no browser and no profile folder exists until a running view shows a
//! browser source. A safe start keeps them off until the user turns them
//! on. The exit closes the pages and waits for their profile folders to be
//! removed ([`closed_at_exit`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use openrecord_application::ports::browser_page::BrowserPageEngine;
use openrecord_application::services::browser_pages::BrowserPages;
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_storage::browser_switch::{JsonBrowserSwitch, BROWSER_SWITCH_FILE};
use openrecord_ui::UiServices;

static PAGES: OnceLock<Arc<BrowserPages>> = OnceLock::new();

/// How long the exit waits for the pages: past the five seconds a profile
/// folder is tried again while its browser lets go of the files.
const CLOSE_WAIT: Duration = Duration::from_secs(8);

/// Closes the pages when dropped, and waits for them to leave nothing.
pub(crate) struct ClosedAtExit(Arc<BrowserPages>);

impl Drop for ClosedAtExit {
    fn drop(&mut self) {
        if !self.0.close(CLOSE_WAIT) {
            tracing::warn!("a browser source did not end in time: its profile folder may stay");
        }
    }
}

/// The app's pages, for the exit to close once the outputs that draw them
/// have stopped: a page's cookies and address do not outlive the app.
pub(crate) fn closed_at_exit() -> ClosedAtExit {
    ClosedAtExit(pages())
}

/// If this program was started to draw a page, draw it until the app that
/// started it lets go, then exit. Returns in the app itself.
pub(crate) fn draw_if_asked() {
    if let Some(code) = openrecord_platform::browser_source::run_host_step() {
        std::process::exit(code);
    }
}

/// `services` with the control of the browser sources, whose table is made
/// here for the run: turned on or off as the user left them in the config
/// directory, and off on a safe start. Before the previews are built.
pub(crate) fn at_launch(mut services: UiServices, mode: StartupMode) -> UiServices {
    let pages = PAGES.get_or_init(|| {
        let config_dir = openrecord_storage::config_dir();
        Arc::new(for_run(engine(), config_dir.as_deref(), mode))
    });
    services.browser_pages = Some(Arc::clone(pages) as _);
    services
}

/// The app's pages.
pub(crate) fn pages() -> Arc<BrowserPages> {
    #[cfg(not(test))]
    let unset = || Arc::new(BrowserPages::new(None));
    // Every preview and canvas the app's own functions build in a test
    // draws the pages of an engine that starts no process.
    #[cfg(test)]
    let unset = || Arc::new(BrowserPages::new(Some(Arc::new(tests::played_engine()))));
    Arc::clone(PAGES.get_or_init(unset))
}

fn for_run(
    engine: Option<Arc<dyn BrowserPageEngine>>,
    config_dir: Option<&Path>,
    mode: StartupMode,
) -> BrowserPages {
    let pages = BrowserPages::new(engine);
    let pages = match config_dir {
        Some(folder) => pages.with_switch(Arc::new(JsonBrowserSwitch::new(
            folder.join(BROWSER_SWITCH_FILE),
        ))),
        None => pages,
    };
    if mode.loads_plugins() {
        pages
    } else {
        pages.turned_off()
    }
}

/// Pages drawn by this program started again, their profiles in a folder
/// away from the app's own files.
fn engine() -> Option<Arc<dyn BrowserPageEngine>> {
    use openrecord_platform::browser_source::BrowserPageProcesses;
    #[cfg(unix)]
    use openrecord_platform::browser_source::PageProcessLauncher as Launcher;
    #[cfg(windows)]
    use openrecord_platform::SystemPluginLauncher as Launcher;
    let program = std::env::current_exe()
        .inspect_err(|error| {
            tracing::warn!(kind = ?error.kind(), "this program's path is unknown: no browser source");
        })
        .ok()?;
    Some(Arc::new(BrowserPageProcesses::new(
        Arc::new(Launcher),
        program,
        profiles(),
    )))
}

/// The folder of the pages' profiles, under the system's temporary folder,
/// which is the user's own there.
#[cfg(not(target_os = "linux"))]
fn profiles() -> PathBuf {
    std::env::temp_dir().join("OpenRecord-browser-source")
}

/// The folder of the pages' profiles, in the user's cache: every user of
/// the computer shares the temporary folder.
#[cfg(target_os = "linux")]
fn profiles() -> PathBuf {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())
    };
    absolute("XDG_CACHE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("openrecord-browser-source")
}

#[cfg(test)]
#[path = "browser_pages_tests.rs"]
pub(crate) mod tests;
