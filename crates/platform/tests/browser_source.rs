//! A browser source's page drawn by a real process in the plugins' job
//! object (ADR-0313): the pictures cross the pipe whole, the page runs in
//! a folder of its own, and closing it ends the process and removes the
//! folder. The process is the stand-in of `src/bin/plugin_probe.rs`: no
//! browser runs and no window opens.
//!
//! The one ignored test draws a local page through the system's WebView2
//! runtime. It opens no window either, but starts the browser's
//! processes, so it waits for the owner:
//!
//! ```text
//! cargo test -p openrecord-platform --test browser_source -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::browser_page::{
    BrowserPage, BrowserPageEngine, BrowserPageSession, PagePicture, PageProblem, PageRequest, Size,
};
use openrecord_platform::browser_source::{BrowserPageProcesses, Timings};
use openrecord_platform::SystemPluginLauncher;

const PROBE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-probe");

/// How long a test waits for something before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// A folder of the test's own, empty.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn picture(session: &dyn BrowserPageSession) -> Option<PagePicture> {
    session.shown_since(u64::MAX)?.picture
}

/// The BGRA pixel at `x`, `y`.
fn pixel(picture: &PagePicture, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * picture.size.width + x) * 4) as usize;
    picture.rows[at..at + 4].try_into().unwrap()
}

#[test]
fn a_page_crosses_from_a_confined_process_and_ends_with_it() {
    let profiles = folder("browser-page");
    let engine = BrowserPageProcesses::with_arguments(
        Arc::new(SystemPluginLauncher),
        PROBE.into(),
        vec![OsString::from("page")],
        profiles.clone(),
        Timings::default(),
    );
    let size = Size::new(1280, 720);
    let session = engine.open(&PageRequest {
        page: BrowserPage::Address("https://overlay.example/".into()),
        size,
        fps: 60,
        css: "a".repeat(8192),
    });
    let first = wait_for("the picture", || picture(session.as_ref()));
    assert_eq!(first.size, size);
    assert_eq!(pixel(&first, 0, 0), [0, 0, 255, 255]);
    assert_eq!(pixel(&first, 639, 719), [0, 0, 255, 255]);
    assert_eq!(pixel(&first, 640, 0), [0; 4]);
    assert_eq!(pixel(&first, 1279, 719), [0; 4]);

    // A folder and the file that keeps it, while it runs.
    let left = || fs::read_dir(&profiles).unwrap().count();
    assert_eq!(left(), 2);
    let seen = session.shown_since(u64::MAX).unwrap().revision;
    session.reload();
    wait_for("the page again", || session.shown_since(seen));
    drop(session);
    // The folder is the process's own: it goes only once the process
    // ended.
    wait_for("the folder removed", || (left() == 0).then_some(()));
}

/// Draws a local page through WebView2: the custom style sheet applies,
/// the page is clear where it draws nothing, half-transparent colours
/// come back straight, and what the page tries to open stays closed.
#[test]
#[ignore = "starts the system's WebView2 runtime; run by the owner"]
fn a_local_page_is_drawn_by_webview2_with_its_transparency() {
    let place = folder("browser-webview2");
    let page = place.join("page é 1.html");
    fs::write(
        &page,
        "<!doctype html><meta charset=utf-8><style>\
         div { position: absolute; top: 0; width: 100px; height: 200px; }\
         #a { left: 0; background: rgb(255, 0, 0); }\
         #b { left: 100px; background: rgba(0, 0, 255, 0.5); }\
         #c { left: 200px; }</style>\
         <div id=a></div><div id=b></div><div id=c></div>\
         <script>window.open('https://example.org/'); alert('no'); \
         location.href = 'file:///C:/Windows/win.ini';</script>",
    )
    .unwrap();
    let engine = BrowserPageProcesses::new(
        Arc::new(SystemPluginLauncher),
        PROBE.into(),
        place.join("profiles"),
    );
    let started = Instant::now();
    let session = engine.open(&PageRequest {
        page: BrowserPage::File(page.to_str().unwrap().into()),
        size: Size::new(400, 200),
        fps: 30,
        css: "#c { background: rgb(0, 255, 0); }".into(),
    });
    let mut said: Option<PageProblem> = None;
    let drawn = wait_for("the page", || {
        let shown = session.shown_since(u64::MAX)?;
        if shown.problem != said {
            said = shown.problem;
            println!("the page says: {said:?}");
        }
        shown
            .picture
            .filter(|picture| pixel(picture, 250, 100) == [0, 255, 0, 255])
    });
    println!("drawn after {} ms", started.elapsed().as_millis());
    assert_eq!(pixel(&drawn, 50, 100), [0, 0, 255, 255], "red");
    let [blue, green, red, alpha] = pixel(&drawn, 150, 100);
    assert!(
        blue >= 253 && green <= 2 && red <= 2,
        "{blue} {green} {red}"
    );
    assert!(alpha.abs_diff(128) <= 1, "{alpha}");
    assert_eq!(pixel(&drawn, 350, 100), [0; 4], "clear");

    drop(session);
    wait_for("the profile removed", || {
        (fs::read_dir(place.join("profiles")).unwrap().count() == 0).then_some(())
    });
}
