//! The pages of browser sources, one table for the whole app (ADR-0313).
//!
//! The Production preview, the studio's Program view, the recorded and
//! streamed program, every other canvas and the virtual camera subscribe
//! to the same [`BrowserPages`] through
//! [`SceneInputs`](crate::scene_inputs) (ADR-0332), so a page shown in
//! several of them is one process. On Windows that process is this program
//! started again through the plugins' launcher, in a job object with its
//! limits; the page is drawn by the system's WebView2 runtime. Elsewhere
//! the sources say this build cannot draw web pages.
//!
//! Building the table reads the switch file and nothing else: no process,
//! no browser and no profile folder exists until a running view shows a
//! browser source. A safe start keeps them off until the user turns them
//! on.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use openrecord_application::ports::browser_page::BrowserPageEngine;
use openrecord_application::services::browser_pages::BrowserPages;
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_storage::browser_switch::{JsonBrowserSwitch, BROWSER_SWITCH_FILE};
use openrecord_ui::UiServices;

static PAGES: OnceLock<Arc<BrowserPages>> = OnceLock::new();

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

/// Pages drawn by this program started again, their profiles under the
/// system's temporary folder, away from the app's own files.
#[cfg(windows)]
fn engine() -> Option<Arc<dyn BrowserPageEngine>> {
    use openrecord_platform::browser_source::BrowserPageProcesses;
    use openrecord_platform::SystemPluginLauncher;
    let program = std::env::current_exe()
        .inspect_err(|error| {
            tracing::warn!(kind = ?error.kind(), "this program's path is unknown: no browser source");
        })
        .ok()?;
    Some(Arc::new(BrowserPageProcesses::new(
        Arc::new(SystemPluginLauncher),
        program,
        std::env::temp_dir().join("OpenRecord-browser-source"),
    )))
}

#[cfg(not(windows))]
fn engine() -> Option<Arc<dyn BrowserPageEngine>> {
    None
}

#[cfg(test)]
#[path = "browser_pages_tests.rs"]
pub(crate) mod tests;
