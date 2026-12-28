//! Browser sources drawn for real on Linux and macOS (ADR-0399): a page's
//! process of this repository, the computer's own browser or WebKit, and
//! pages served by the test itself on this computer. No window is shown.
//!
//! They start a browser, so they wait to be asked for:
//!
//! ```text
//! cargo test -p openrecord-platform --test browser_source_live -- --ignored --nocapture --test-threads 1
//! ```
//!
//! On Linux they need Chromium, Chrome, Edge, Brave or Vivaldi, and a user
//! who is not root: the browser refuses to run without its sandbox there.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::browser_page::{
    BrowserPage, BrowserPageEngine, BrowserPageSession, PagePicture, PageProblem, PageRequest, Size,
};
use openrecord_platform::browser_source::{BrowserPageProcesses, PageProcessLauncher};

const PROBE: &str = env!("CARGO_BIN_EXE_openrecord-plugin-probe");

/// How long a test waits for something before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

/// A folder of the test's own, empty, removed with it.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let place =
            std::env::temp_dir().join(format!("openrecord-live-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&place);
        fs::create_dir_all(&place).unwrap();
        Self(place)
    }

    fn file(&self, name: &str, content: &str) -> BrowserPage {
        let file = self.0.join(name);
        fs::write(&file, content).unwrap();
        BrowserPage::File(file.to_str().unwrap().into())
    }

    fn profiles(&self) -> PathBuf {
        self.0.join("profiles")
    }

    fn open(&self, page: BrowserPage, size: Size, fps: u32, css: &str) -> Page {
        let engine =
            BrowserPageProcesses::new(Arc::new(PageProcessLauncher), PROBE.into(), self.profiles());
        let session = engine.open(&PageRequest {
            page,
            size,
            fps,
            css: css.into(),
        });
        Page { engine, session }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Page {
    engine: BrowserPageProcesses,
    session: Box<dyn BrowserPageSession>,
}

impl Page {
    fn picture(&self) -> Option<PagePicture> {
        self.session.shown_since(u64::MAX)?.picture
    }

    fn problem(&self) -> Option<PageProblem> {
        self.session.shown_since(u64::MAX)?.problem
    }

    fn wait(&self, what: &str, x: u32, y: u32, bgra: [u8; 4]) -> PagePicture {
        let mut last = None;
        let started = Instant::now();
        loop {
            let shown = self.session.shown_since(u64::MAX).unwrap();
            if let Some(picture) = shown.picture {
                let now = pixel(&picture, x, y);
                if now == bgra {
                    println!("{what} after {} ms", started.elapsed().as_millis());
                    return picture;
                }
                last = Some(now);
            }
            assert!(
                started.elapsed() < PATIENCE,
                "timed out waiting for {what}: {last:?}, {:?}",
                shown.problem
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Close the page; its process and its folder go.
    fn close(self, place: &Place) {
        drop(self.session);
        assert!(self.engine.finish(PATIENCE));
        assert_eq!(fs::read_dir(place.profiles()).unwrap().count(), 0);
    }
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

/// The BGRA pixel at `x`, `y`.
fn pixel(picture: &PagePicture, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * picture.size.width + x) * 4) as usize;
    picture.rows[at..at + 4].try_into().unwrap()
}

/// What a site answers to an address: the status, a header and the body.
type Answers = dyn Fn(&str) -> (u16, String, String) + Send + Sync;

/// A site of this computer that keeps what it was asked.
struct Site {
    port: u16,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Site {
    fn new(answers: impl Fn(&str, u16) -> (u16, String, String) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        let answers: Arc<Answers> = Arc::new(move |path| answers(path, port));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (kept, answers) = (Arc::clone(&kept), Arc::clone(&answers));
                thread::spawn(move || answer(&stream, &kept, answers.as_ref()));
            }
        });
        Self { port, asked }
    }

    fn page(&self, path: &str) -> BrowserPage {
        BrowserPage::Address(format!("http://127.0.0.1:{}{path}", self.port))
    }

    fn was_asked(&self, path: &str) -> bool {
        self.asked.lock().unwrap().iter().any(|asked| asked == path)
    }
}

fn answer(stream: &TcpStream, kept: &Mutex<Vec<String>>, answers: &Answers) {
    let mut lines = BufReader::new(stream).lines();
    let Some(Ok(first)) = lines.next() else {
        return;
    };
    while lines
        .next()
        .is_some_and(|line| line.is_ok_and(|line| !line.is_empty()))
    {}
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    kept.lock().unwrap().push(path.clone());
    let (status, header, body) = answers(&path);
    let _ = write!(
        &*stream,
        "HTTP/1.1 {status} x\r\n{header}\r\nAccess-Control-Allow-Origin: *\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

const HTML: &str = "Content-Type: text/html";
const SCRIPT: &str = "Content-Type: text/javascript";

/// A page of one colour.
fn plain(colour: &str) -> String {
    format!("<body style='margin:0;background:{colour}'>")
}

/// The custom style sheet applies, the page is clear where it draws
/// nothing, half-transparent colours come back straight, and what the page
/// tries to open stays closed.
#[test]
#[ignore = "starts the computer's browser"]
fn a_local_page_is_drawn_with_its_transparency_live() {
    let place = Place::new("local");
    let page = place.file(
        "page é 1.html",
        "<!doctype html><meta charset=utf-8><link rel=stylesheet href='own%20style.css'>\
         <div id=a></div><div id=b></div><div id=c></div>\
         <script>window.open('https://example.org/'); alert('no'); \
         location.href = 'file:///etc/passwd';</script>",
    );
    place.file(
        "own style.css",
        "div { position: absolute; top: 0; width: 100px; height: 200px; }\
         #a { left: 0; background: rgb(255, 0, 0); }\
         #b { left: 100px; background: rgba(0, 0, 255, 0.5); }\
         #c { left: 200px; }",
    );
    let page = place.open(
        page,
        Size::new(400, 200),
        30,
        "#c { background: rgb(0, 255, 0); }",
    );
    let drawn = page.wait("the page", 250, 100, [0, 255, 0, 255]);
    assert_eq!(pixel(&drawn, 50, 100), [0, 0, 255, 255], "red");
    let [blue, green, red, alpha] = pixel(&drawn, 150, 100);
    assert!(
        blue >= 253 && green <= 2 && red <= 2,
        "{blue} {green} {red}"
    );
    assert!(alpha.abs_diff(128) <= 1, "{alpha}");
    assert_eq!(pixel(&drawn, 350, 100), [0; 4], "clear");
    // It stays: the page went nowhere.
    thread::sleep(Duration::from_secs(1));
    let still = page.picture().unwrap();
    assert_eq!(pixel(&still, 250, 100), [0, 255, 0, 255]);
    assert_eq!(page.problem(), None);
    #[cfg(target_os = "linux")]
    linux::the_sandbox_is_on();
    #[cfg(target_os = "linux")]
    let started = linux::started();
    page.close(&place);
    #[cfg(target_os = "linux")]
    linux::all_ended(&started);
}

/// The folder of a local page is read by that page alone: not by a frame
/// of another site in it, nor through a redirect, nor from a worker of the
/// frame.
#[test]
#[ignore = "starts the computer's browser"]
fn the_folder_of_a_local_page_is_closed_to_other_sites_live() {
    let place = Place::new("closed");
    let site = Site::new(|path, port| {
        let own = "/own.js";
        // The name of the folder as each system serves it.
        let local = if cfg!(target_os = "macos") {
            "openrecord-page://page"
        } else {
            "https://openrecord-page.example"
        };
        match path {
            "/frame" => (
                200,
                HTML.into(),
                format!(
                    "<script>window.secret = () => fetch('/leaked-script');\
                     const add = (from) => {{ const script = document.createElement('script'); \
                     script.src = from; script.onload = () => fetch('/loaded'); \
                     script.onerror = () => fetch('/refused'); document.head.append(script); }};\
                     add('{local}{own}'); add('/redirect');\
                     fetch('{local}{own}', {{mode: 'no-cors'}})\
                     .then(() => fetch('/leaked-fetch'), () => fetch('/refused-fetch'));\
                     new Worker('/worker.js');\
                     const inner = document.createElement('iframe'); \
                     inner.src = '{local}/inner.html'; document.documentElement.append(inner);\
                     </script>"
                ),
            ),
            "/redirect" => (302, format!("Location: {local}{own}"), String::new()),
            "/worker.js" => (
                200,
                SCRIPT.into(),
                format!(
                    "fetch('{local}{own}', {{mode: 'no-cors'}})\
                     .then(() => fetch('http://localhost:{port}/leaked-worker'), \
                     () => fetch('http://localhost:{port}/refused-worker'));"
                ),
            ),
            _ => (200, "Content-Type: text/plain".into(), String::new()),
        }
    });
    let port = site.port;
    let to = |path: &str| format!("http://localhost:{port}{path}");
    place.file("own.js", "window.secret && window.secret();");
    place.file("own.json", "{\"to\": \"/own-json\"}");
    place.file("own-worker.js", "postMessage('/own-worker')");
    place.file(
        "own-frame.html",
        "<script src=own.js></script><script>fetch('own.json').then((answer) => answer.json())\
         .then(({to}) => parent.said(to + '-in-frame'))</script>",
    );
    place.file(
        "inner.html",
        &format!("<script>fetch('{}')</script>", to("/leaked-frame")),
    );
    let page = place.file(
        "page.html",
        &format!(
            "{}<script>window.secret = () => fetch('{}');\
             window.said = (path) => fetch('{}' + path);\
             fetch('own.json').then((answer) => answer.json()).then(({{to}}) => said(to));\
             new Worker('own-worker.js').onmessage = ({{data}}) => said(data);</script>\
             <script src=own.js></script><iframe src=own-frame.html></iframe>\
             <iframe src='{}'></iframe>",
            plain("rgb(0, 0, 255)"),
            to("/own"),
            to(""),
            to("/frame"),
        ),
    );
    let page = place.open(page, Size::new(700, 400), 30, "");
    page.wait("the page", 690, 390, [255, 0, 0, 255]);
    let started = Instant::now();
    let expected = [
        "/own",
        "/own-json",
        "/own-json-in-frame",
        "/own-worker",
        "/refused-fetch",
        "/refused-worker",
    ];
    while !expected.iter().all(|path| site.was_asked(path)) {
        let asked = site.asked.lock().unwrap().clone();
        assert!(started.elapsed() < PATIENCE, "{asked:?}");
        thread::sleep(Duration::from_millis(5));
    }
    wait_for("both scripts refused", || {
        let asked = site.asked.lock().unwrap();
        (asked.iter().filter(|path| *path == "/refused").count() == 2).then_some(())
    });
    assert!(site.was_asked("/redirect"));
    thread::sleep(Duration::from_millis(500));
    let asked = site.asked.lock().unwrap().clone();
    assert!(
        !asked
            .iter()
            .any(|path| path.contains("leaked") || path == "/loaded"),
        "{asked:?}"
    );
    page.close(&place);
}

/// A site that answers an error is not shown until it does better, a
/// redirect is followed, and a page may not go where it should not.
#[test]
#[ignore = "starts the computer's browser"]
fn a_page_that_does_not_load_is_shown_once_it_does_live() {
    let place = Place::new("late");
    let site = {
        let times = Mutex::new(0);
        Site::new(move |path, _| {
            match path {
            "/late" => {
                let mut times = times.lock().unwrap();
                *times += 1;
                if *times == 1 {
                    (500, HTML.into(), plain("red"))
                } else {
                    (302, "Location: /there".into(), String::new())
                }
            }
            "/there" => (
                200,
                HTML.into(),
                format!(
                    "{}<script>setTimeout(() => location.href = 'https://openrecord-page.example/', 200)\
                     </script>",
                    plain("rgb(0, 255, 0)")
                ),
            ),
            _ => (404, HTML.into(), String::new()),
        }
        })
    };
    let page = place.open(site.page("/late"), Size::new(64, 64), 30, "");
    wait_for("the problem", || {
        assert!(page.picture().is_none(), "an error is not shown");
        (page.problem() == Some(PageProblem::NotLoaded)).then_some(())
    });
    page.session.reload();
    page.wait("the page", 10, 10, [0, 255, 0, 255]);
    page.close(&place);

    // Nobody answers there.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let address = BrowserPage::Address(format!("http://127.0.0.1:{port}/"));
    let page = place.open(address, Size::new(64, 64), 30, "");
    wait_for("the problem", || {
        assert!(page.picture().is_none());
        (page.problem() == Some(PageProblem::NotLoaded)).then_some(())
    });
    page.close(&place);
}

/// A page looked at a few times a second shows the end of a movement, and
/// a still page sends nothing.
#[test]
#[ignore = "starts the computer's browser"]
fn a_movement_ends_on_its_last_picture_live() {
    let place = Place::new("moves");
    let page = place.file(
        "page.html",
        "<body style='margin:0;background:red'><script>let n = 0;\
         function step() { n++; document.body.style.background = n < 40 ? \
         `rgb(${n * 5}, 0, 0)` : 'rgb(0, 255, 0)'; if (n < 40) requestAnimationFrame(step); }\
         setTimeout(step, 500);</script>",
    );
    let page = place.open(page, Size::new(64, 64), 5, "");
    page.wait("the end", 10, 10, [0, 255, 0, 255]);
    thread::sleep(Duration::from_secs(1));
    let revision = page.session.shown_since(u64::MAX).unwrap().revision;
    thread::sleep(Duration::from_secs(2));
    assert!(
        page.session.shown_since(revision).is_none(),
        "a still page sent a picture"
    );
    page.close(&place);
}

/// Prints how many pictures a second a busy page gives, at the sizes of
/// overlays.
#[test]
#[ignore = "starts the computer's browser, and measures"]
fn a_busy_page_is_measured_live() {
    let place = Place::new("busy");
    let page = place.file(
        "page.html",
        "<body style='margin:0'><canvas id=c></canvas><script>\
         c.width = innerWidth; c.height = innerHeight; const g = c.getContext('2d');\
         const dots = Array.from({length: 300}, (_, i) => [i * 37 % c.width, i * 91 % c.height]);\
         let n = 0; function step() { n++; g.clearRect(0, 0, c.width, c.height);\
         dots.forEach(([x, y], i) => { const r = 20 + i % 40;\
         const s = g.createRadialGradient(0, 0, 0, 0, 0, r);\
         s.addColorStop(0, `hsla(${(i * 7 + n) % 360}, 90%, 50%, .9)`); \
         s.addColorStop(1, 'transparent'); g.fillStyle = s;\
         g.setTransform(1, 0, 0, 1, (x + n * (i % 7)) % c.width, y);\
         g.fillRect(-r, -r, 2 * r, 2 * r); g.setTransform(1, 0, 0, 1, 0, 0); });\
         requestAnimationFrame(step); } step();</script>",
    );
    for size in [Size::new(1920, 1080), Size::new(800, 600)] {
        let page = place.open(page.clone(), size, 60, "");
        wait_for("the first picture", || page.picture());
        thread::sleep(Duration::from_secs(1));
        let (started, mut count, mut revision) = (Instant::now(), 0, 0);
        while started.elapsed() < Duration::from_secs(5) {
            if let Some(shown) = page.session.shown_since(revision) {
                revision = shown.revision;
                count += 1;
            }
            thread::sleep(Duration::from_millis(1));
        }
        println!(
            "{}x{}: {:.1} pictures a second",
            size.width,
            size.height,
            f64::from(count) / started.elapsed().as_secs_f64()
        );
        assert!(count > 0);
        page.close(&place);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;

    /// A field of `/proc/<id>/status`.
    fn field(id: u32, name: &str) -> Option<String> {
        let status = fs::read_to_string(format!("/proc/{id}/status")).ok()?;
        let line = status.lines().find(|line| line.starts_with(name))?;
        Some(line[name.len()..].trim().to_owned())
    }

    /// The processes the test started, and those they started, with their
    /// command lines.
    pub fn started() -> Vec<(u32, String)> {
        let parents: Vec<(u32, u32)> = fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .filter_map(|id| Some((id, field(id, "PPid:")?.parse().ok()?)))
            .collect();
        let mut found = vec![std::process::id()];
        let mut at = 0;
        while let Some(parent) = found.get(at).copied() {
            let children = parents.iter().filter(|(_, of)| *of == parent);
            found.extend(children.map(|(id, _)| *id));
            at += 1;
        }
        let line = |id: u32| fs::read(format!("/proc/{id}/cmdline")).unwrap_or_default();
        let text = |line: Vec<u8>| String::from_utf8_lossy(&line).replace('\0', " ");
        let children = found.into_iter().skip(1);
        children.map(|id| (id, text(line(id)))).collect()
    }

    /// Nothing of `before` runs any more.
    pub fn all_ended(before: &[(u32, String)]) {
        assert!(before.len() > 3, "{before:?}");
        wait_for("every process ended", || {
            let left = before.iter().filter(|(id, _)| {
                field(*id, "State:").is_some_and(|state| !state.starts_with('Z'))
            });
            (left.count() == 0).then_some(())
        });
    }

    /// The processes of the browser that draw pages.
    fn renderers() -> Vec<u32> {
        started()
            .into_iter()
            .filter(|(_, line)| line.contains("--type=renderer"))
            .map(|(id, _)| id)
            .collect()
    }

    pub fn the_sandbox_is_on() {
        let all = started();
        for (_, line) in &all {
            assert!(!line.contains("no-sandbox"), "{line}");
        }
        let drawing = renderers();
        assert_ne!(drawing.len(), 0, "{all:?}");
        for id in drawing {
            assert_eq!(field(id, "Seccomp:").as_deref(), Some("2"));
            // It lives in process numbers of its own.
            let numbers = field(id, "NSpid:").unwrap();
            assert!(numbers.split_whitespace().count() > 1, "{numbers}");
        }
    }

    /// A page's process killed without a word takes its browser with it.
    #[test]
    #[ignore = "starts the computer's browser"]
    fn a_browser_ends_with_a_killed_process_live() {
        let place = Place::new("killed");
        let page = place.file("page.html", &plain("rgb(0, 255, 0)"));
        let page = place.open(page, Size::new(64, 64), 30, "");
        page.wait("the page", 10, 10, [0, 255, 0, 255]);
        let before = started();
        let (host, _) = before
            .iter()
            .find(|(_, line)| line.contains("--browser-source-host"))
            .unwrap();
        assert!(std::process::Command::new("kill")
            .args(["-9", &host.to_string()])
            .status()
            .unwrap()
            .success());
        all_ended(&before);
        page.close(&place);
    }

    /// A page whose process ended is opened again by itself.
    #[test]
    #[ignore = "starts the computer's browser"]
    fn a_page_whose_process_ended_is_opened_again_live() {
        let place = Place::new("crash");
        let page = place.file("page.html", &plain("rgb(0, 255, 0)"));
        let page = place.open(page, Size::new(64, 64), 30, "");
        page.wait("the page", 10, 10, [0, 255, 0, 255]);
        for id in renderers() {
            assert!(std::process::Command::new("kill")
                .args(["-9", &id.to_string()])
                .status()
                .unwrap()
                .success());
        }
        wait_for("the end noticed", || {
            (page.problem() == Some(PageProblem::Stopped)).then_some(())
        });
        page.wait("the page again", 10, 10, [0, 255, 0, 255]);
        page.close(&place);
    }
}
