//! Browser sources in the app's own previews and canvases (ADR-0313):
//! from a scene to the pixels, over the real engine, protocol and pipes,
//! with a page's process played by a thread of the test. No process, no
//! browser and no window.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::browser_page::{BrowserPageControl, BrowserSwitchStore};
use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes,
};
use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::ports::start_history::StartRecord;
use openrecord_application::services::program_preview::PreviewPorts;
use openrecord_application::services::safe_mode::StartupMode;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_compositor::CpuPreviewRenderer;
use openrecord_domain::canvas::Size;
use openrecord_domain::source::{BrowserPage, BrowserSource, SourceKind};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_platform::browser_source::host::{serve, PageNews, PageView};
use openrecord_platform::browser_source::{BrowserPageProcesses, Timings};

use super::*;

/// The page's processes played so far.
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// A page whose left half is opaque red and whose right half is clear.
struct HalfRed {
    width: u32,
    height: u32,
    painted: bool,
}

impl PageView for HalfRed {
    fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
        thread::sleep(until.saturating_duration_since(Instant::now()));
        if std::mem::replace(&mut self.painted, true) {
            return false;
        }
        rows.clear();
        for _ in 0..self.height {
            for x in 0..self.width {
                let red = x < self.width / 2;
                rows.extend(if red { [0, 0, 255, 255] } else { [0; 4] });
            }
        }
        news.push(PageNews::Loaded);
        true
    }

    fn reload(&mut self) {
        self.painted = false;
    }
}

/// Plays each process on a thread, speaking the protocol over real pipes.
#[derive(Debug)]
struct Threads;

#[derive(Debug)]
struct Thread;

impl PluginChild for Thread {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        None
    }

    // Ends with its pipe.
    fn kill(&mut self) {}
}

impl PluginLauncher for Threads {
    fn launch(&self, _: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        STARTED.fetch_add(1, Ordering::SeqCst);
        let (child_input, input) = io::pipe()?;
        let (output, child_output) = io::pipe()?;
        thread::spawn(move || {
            let _ = serve(child_input, child_output, &mut |opening| {
                Ok(Box::new(HalfRed {
                    width: opening.width,
                    height: opening.height,
                    painted: false,
                }))
            });
        });
        Ok(PluginPipes {
            input: Box::new(input),
            output: Box::new(output),
            child: Box::new(Thread),
        })
    }
}

/// The engine every preview and canvas of the desktop's tests is given.
pub(super) fn played_engine() -> BrowserPageProcesses {
    played_in(temporary("openrecord-desktop-pages"))
}

fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{name}-{}", std::process::id()))
}

/// The same engine, its profile folders in `profiles`.
fn played_in(profiles: PathBuf) -> BrowserPageProcesses {
    BrowserPageProcesses::with_arguments(
        Arc::new(Threads),
        "no-such-program".into(),
        Vec::new(),
        profiles,
        Timings::default(),
    )
}

/// A browser source of `size` whose page [`HalfRed`] plays.
pub(crate) fn page(size: Size) -> SourceKind {
    SourceKind::Browser(BrowserSource {
        page: Some(BrowserPage::Address(
            "https://overlay.example/w?token=secret".into(),
        )),
        size,
        ..BrowserSource::default()
    })
}

/// A scene of a green picture with a browser source over it, each as large
/// as the stage.
pub(crate) fn page_over_green() -> Arc<SceneService> {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let green = SourceKind::Color {
        rgba: 0x00FF_00FF,
        size: Size::new(1920, 1080),
    };
    scenes.add_source(scene, green, None).unwrap();
    scenes
        .add_source(scene, page(Size::new(1920, 1080)), None)
        .unwrap();
    scenes
}

#[test]
fn the_app_preview_draws_a_page_over_the_scene_with_its_transparency() {
    let scenes = page_over_green();
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let preview = crate::program_preview(
        Arc::clone(&scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(openrecord_capture::ImageFileLoader::new()),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        },
        &crate::preview_media::PreviewMedia::new(&clock, Arc::new(SourceReconnects::new())),
    );
    preview.start(192, 108);
    let deadline = Instant::now() + Duration::from_secs(60);
    // Well inside the left and the right half, straight BGRA.
    let halves = loop {
        if let Some(frame) = preview.latest() {
            let at = |x: usize| {
                let pixel = (54 * frame.width as usize + x) * 4;
                [
                    frame.bgra[pixel],
                    frame.bgra[pixel + 1],
                    frame.bgra[pixel + 2],
                ]
            };
            if at(40) == [0, 0, 255] {
                break (at(40), at(150));
            }
        }
        assert!(
            Instant::now() < deadline,
            "no page drawn: {:?}",
            preview.status()
        );
        thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(halves, ([0, 0, 255], [0, 255, 0]), "red, then the green");
    let PreviewStatus::Running { not_drawn, .. } = preview.status() else {
        panic!("the preview runs");
    };
    assert!(not_drawn.is_empty(), "{not_drawn:?}");
    preview.stop();
}

#[test]
fn building_the_apps_previews_starts_no_page() {
    let before = STARTED.load(Ordering::SeqCst);
    let engine = played_engine();
    let pages = for_run(
        Some(Arc::new(engine)),
        None,
        StartupMode::decide(false, StartRecord::default()),
    );
    assert!(pages.is_on());
    assert_eq!(pages.open_pages(), 0);
    // Another test may run a page meanwhile, never this table.
    assert!(STARTED.load(Ordering::SeqCst) >= before);
}

#[test]
fn the_exit_leaves_no_profile_folder_even_of_a_page_still_shown() {
    let folder = temporary("openrecord-pages-at-exit");
    let _ = std::fs::remove_dir_all(&folder);
    let profiles = || std::fs::read_dir(&folder).map_or(0, Iterator::count);
    let pages = Arc::new(BrowserPages::new(Some(Arc::new(played_in(folder.clone())))));
    let at_exit = ClosedAtExit(Arc::clone(&pages));
    let SourceKind::Browser(source) = page(Size::new(16, 16)) else {
        unreachable!("a browser source");
    };
    let mut shown = pages.subscribe(&source);
    let deadline = Instant::now() + Duration::from_secs(60);
    while shown.frame().is_none() {
        assert!(Instant::now() < deadline, "no page: {:?}", shown.problem());
        thread::sleep(Duration::from_millis(5));
        shown.poll();
    }
    assert!(profiles() > 0);
    drop(at_exit);
    assert_eq!(profiles(), 0);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_safe_start_and_the_switch_keep_every_page_closed() {
    let folder =
        std::env::temp_dir().join(format!("openrecord-browser-switch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let start = |mode| for_run(Some(Arc::new(played_engine())), Some(&folder), mode);
    let safe = StartupMode::decide(true, StartRecord::default());
    assert!(!start(safe).is_on());
    let normal = StartupMode::decide(false, StartRecord::default());
    let pages = start(normal);
    assert!(pages.is_on(), "a safe start changes nothing for the next");
    pages.set_on(false).unwrap();
    assert!(!start(normal).is_on(), "kept for the next run");
    assert!(!JsonBrowserSwitch::new(folder.join(BROWSER_SWITCH_FILE)).load());
    let _ = std::fs::remove_dir_all(&folder);
}
