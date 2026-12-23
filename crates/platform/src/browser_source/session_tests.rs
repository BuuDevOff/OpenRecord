//! The app's side of the pages against a page's process played in this
//! one (ADR-0313): the real protocol over real pipes, with no process, no
//! window and no browser.

use std::collections::VecDeque;
use std::fs;

use openrecord_application::ports::browser_page::Size;

use super::super::host::{serve, PageNews, PageView};
use super::*;

/// How long a test waits for something before it fails.
const PATIENCE: Duration = Duration::from_secs(60);

const SIDE: u32 = 16;

/// Never reached by the watch in these tests, but where one says so.
const NEVER: Duration = Duration::from_secs(3600);

const TIMINGS: Timings = Timings {
    look: Duration::from_millis(5),
    silence: NEVER,
    pause: Duration::from_millis(1),
    steady: NEVER,
    load_again: NEVER,
    tries: 3,
};

/// What the next process does.
#[derive(Debug, Clone, Copy)]
enum Act {
    /// Paint this shade, again at each reload one more.
    Paint(u8),
    /// Say this and end.
    Fail(HostProblem),
    /// Say the page did not load until it is reloaded, then paint.
    LoadLate(u8),
    /// End at once.
    End,
    /// Keep the pipes open and say nothing.
    Hang,
    /// Send bytes that are not of the protocol.
    Lie,
    /// Take more memory than it may.
    Hog,
}

/// What the test sees of the processes.
#[derive(Debug, Default)]
struct Seen {
    acts: VecDeque<Act>,
    started: usize,
    killed: usize,
    openings: Vec<Opening>,
    args: Vec<OsString>,
    limits: Option<ProcessLimits>,
}

#[derive(Debug, Clone, Default)]
struct FakeProcesses(Arc<Mutex<Seen>>);

struct FakePage {
    shade: u8,
    late: bool,
    news: Vec<PageNews>,
    painted: bool,
}

impl PageView for FakePage {
    fn turn(&mut self, until: Instant, rows: &mut Vec<u8>, news: &mut Vec<PageNews>) -> bool {
        thread::sleep(until.saturating_duration_since(Instant::now()));
        news.append(&mut self.news);
        if self.painted {
            return false;
        }
        self.painted = true;
        *rows = vec![self.shade; (SIDE * SIDE * 4) as usize];
        true
    }

    fn reload(&mut self) {
        self.shade += 1;
        self.painted = false;
        if std::mem::take(&mut self.late) {
            self.news.push(PageNews::Loaded);
        }
    }
}

#[derive(Debug)]
struct FakeChild {
    seen: Arc<Mutex<Seen>>,
    hog: bool,
    /// Held by a process that hangs: its end closes with it.
    held: Option<io::PipeWriter>,
    killed: bool,
}

impl PluginChild for FakeChild {
    fn limit_hit(&mut self) -> Option<LimitHit> {
        self.hog.then_some(LimitHit::Memory)
    }

    fn kill(&mut self) {
        if !std::mem::replace(&mut self.killed, true) {
            self.held = None;
            lock(&self.seen).killed += 1;
        }
    }
}

impl PluginLauncher for FakeProcesses {
    fn launch(&self, launch: &PluginLaunch<'_>) -> io::Result<PluginPipes> {
        let act = {
            let mut seen = lock(&self.0);
            seen.started += 1;
            seen.args = launch.args.to_vec();
            seen.limits = Some(launch.limits);
            seen.acts.pop_front().unwrap_or(Act::End)
        };
        assert!(launch.working_dir.is_dir());
        let (child_input, input) = io::pipe()?;
        let (output, mut child_output) = io::pipe()?;
        let mut held = None;
        match act {
            Act::End => {}
            Act::Hang => held = Some(child_output),
            Act::Lie => child_output.write_all(&[20, 1, 0, 0, 0, 1])?,
            Act::Paint(_) | Act::Fail(_) | Act::LoadLate(_) | Act::Hog => {
                let seen = Arc::clone(&self.0);
                thread::spawn(move || {
                    let _ = serve(child_input, child_output, &mut |opening| {
                        lock(&seen).openings.push(opening.clone());
                        let (shade, late) = match act {
                            Act::Fail(problem) => return Err(problem),
                            Act::LoadLate(shade) => (shade, true),
                            Act::Paint(shade) => (shade, false),
                            _ => (0, false),
                        };
                        Ok(Box::new(FakePage {
                            shade,
                            late,
                            news: late
                                .then_some(PageNews::Problem(HostProblem::NotLoaded))
                                .into_iter()
                                .collect(),
                            painted: false,
                        }))
                    });
                });
            }
        }
        Ok(PluginPipes {
            input: Box::new(input),
            output: Box::new(output),
            child: Box::new(FakeChild {
                seen: Arc::clone(&self.0),
                hog: matches!(act, Act::Hog),
                held,
                killed: false,
            }),
        })
    }
}

/// Pages over processes that act as `acts` say, one after the other.
struct Played {
    processes: FakeProcesses,
    engine: BrowserPageProcesses,
    profiles: PathBuf,
}

impl Played {
    fn new(name: &str, acts: &[Act], timings: Timings) -> Self {
        let profiles = std::env::temp_dir().join(format!(
            "openrecord-session-test-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&profiles);
        let processes = FakeProcesses::default();
        lock(&processes.0).acts = acts.iter().copied().collect();
        let engine = BrowserPageProcesses::with_arguments(
            Arc::new(processes.clone()),
            PathBuf::from("no-such-program"),
            vec![HOST_ARGUMENT.into()],
            profiles.clone(),
            timings,
        );
        Self {
            processes,
            engine,
            profiles,
        }
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        lock(&self.processes.0)
    }

    fn open(&self) -> Box<dyn BrowserPageSession> {
        self.engine.open(&request(BrowserPage::Address(
            "https://overlay.example/w".into(),
        )))
    }

    fn profiles_left(&self) -> usize {
        fs::read_dir(&self.profiles).map_or(0, Iterator::count)
    }
}

impl Drop for Played {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.profiles);
    }
}

fn request(page: BrowserPage) -> PageRequest {
    PageRequest {
        page,
        size: Size::new(SIDE, SIDE),
        fps: 60,
        css: "body {}".into(),
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// The shade shown now.
fn shade(session: &dyn BrowserPageSession) -> Option<u8> {
    let picture = session.shown_since(u64::MAX)?.picture?;
    assert_eq!(picture.rows.len(), (SIDE * SIDE * 4) as usize);
    picture.rows.first().copied()
}

fn problem(session: &dyn BrowserPageSession) -> Option<PageProblem> {
    session.shown_since(u64::MAX)?.problem
}

#[test]
fn a_page_is_drawn_reloaded_and_ended_with_its_folder() {
    let played = Played::new("drawn", &[Act::Paint(10)], TIMINGS);
    assert!(!played.profiles.exists(), "building it touches nothing");
    let session = played.open();
    wait_for("the picture", || shade(session.as_ref()) == Some(10));
    {
        let seen = played.seen();
        assert_eq!(seen.args, [OsString::from(HOST_ARGUMENT)]);
        assert_eq!(seen.limits, Some(LIMITS));
        let opening = &seen.openings[0];
        assert_eq!((opening.width, opening.height, opening.fps), (16, 16, 60));
        assert_eq!(opening.css, "body {}");
        assert!(Path::new(&opening.profile).starts_with(&played.profiles));
    }
    let revision = session.shown_since(u64::MAX).unwrap().revision;
    assert!(session.shown_since(revision).is_none(), "taken once");

    session.reload();
    wait_for("the page again", || shade(session.as_ref()) == Some(11));
    assert_eq!(played.seen().started, 1, "the same process");

    drop(session);
    wait_for("the process ended", || played.seen().killed == 1);
    wait_for("its folder removed", || played.profiles_left() == 0);
}

#[test]
fn the_end_of_the_app_waits_for_the_folders_to_go() {
    let played = Played::new("finish", &[Act::Paint(1), Act::Paint(2)], TIMINGS);
    assert!(played.engine.finish(Duration::ZERO), "nothing was opened");
    let sessions = [played.open(), played.open()];
    for session in &sessions {
        wait_for("the picture", || shade(session.as_ref()).is_some());
    }
    assert!(!played.engine.finish(Duration::ZERO), "two are open");
    drop(sessions);
    assert!(played.engine.finish(PATIENCE));
    // At once: the process of the app ends here.
    assert_eq!((played.seen().killed, played.profiles_left()), (2, 0));
}

#[test]
fn a_process_that_ends_is_started_again_a_few_times_then_waits_for_reload() {
    let acts = [Act::End, Act::Lie, Act::End, Act::Paint(7)];
    let played = Played::new("ends", &acts, TIMINGS);
    let session = played.open();
    wait_for("it to give up", || {
        problem(session.as_ref()) == Some(PageProblem::StoppedTooOften)
    });
    {
        let seen = played.seen();
        assert_eq!((seen.started, seen.killed), (3, 3));
    }
    session.reload();
    wait_for("the picture", || shade(session.as_ref()) == Some(7));
    assert_eq!(problem(session.as_ref()), None);
}

#[test]
fn a_process_that_says_nothing_is_killed() {
    let timings = Timings {
        silence: Duration::from_millis(50),
        ..TIMINGS
    };
    let played = Played::new("hangs", &[Act::Hang, Act::Hang, Act::Hang], timings);
    let session = played.open();
    wait_for("it to give up", || {
        problem(session.as_ref()) == Some(PageProblem::StoppedTooOften)
    });
    assert_eq!(played.seen().killed, 3);
}

#[test]
fn a_missing_runtime_or_too_much_memory_waits_for_reload() {
    let acts = [
        Act::Fail(HostProblem::RuntimeMissing),
        Act::Hog,
        Act::Fail(HostProblem::Failed),
        Act::Paint(3),
    ];
    let played = Played::new("given-up", &acts, TIMINGS);
    let session = played.open();
    for (started, expected) in [
        (1, PageProblem::RuntimeMissing),
        (2, PageProblem::TooMuchMemory),
        (3, PageProblem::Failed),
    ] {
        wait_for("the reason", || problem(session.as_ref()) == Some(expected));
        assert_eq!(played.seen().started, started);
        session.reload();
    }
    wait_for("the picture", || shade(session.as_ref()) == Some(3));
}

#[test]
fn a_page_that_did_not_load_is_loaded_again_by_itself() {
    let timings = Timings {
        load_again: Duration::from_millis(20),
        ..TIMINGS
    };
    let played = Played::new("late", &[Act::LoadLate(40)], timings);
    let session = played.open();
    wait_for("the reason", || {
        problem(session.as_ref()) == Some(PageProblem::NotLoaded) || played.seen().started == 1
    });
    // Painted while it was not loaded, the first shade is never shown.
    wait_for("the picture", || {
        let shown = shade(session.as_ref());
        assert_ne!(shown, Some(40));
        shown.is_some()
    });
    assert_eq!(played.seen().started, 1);
}

#[test]
fn a_local_page_that_is_not_there_starts_nothing() {
    let played = Played::new("missing", &[Act::Paint(1)], TIMINGS);
    let missing = played.profiles.join("page.html");
    let session = played.engine.open(&request(BrowserPage::File(
        missing.to_str().unwrap().to_owned(),
    )));
    wait_for("the reason", || {
        problem(session.as_ref()) == Some(PageProblem::FileMissing)
    });
    assert_eq!(played.seen().started, 0);
}

#[test]
fn a_local_page_opens_by_itself_once_its_file_is_there() {
    let timings = Timings {
        load_again: Duration::from_millis(20),
        ..TIMINGS
    };
    let played = Played::new("plugged-in", &[Act::Paint(1)], timings);
    fs::create_dir_all(&played.profiles).unwrap();
    let file = played.profiles.join("but.html");
    let session = played.engine.open(&request(BrowserPage::File(
        file.to_str().unwrap().to_owned(),
    )));
    wait_for("the reason", || {
        problem(session.as_ref()) == Some(PageProblem::FileMissing)
    });
    fs::write(&file, "<p>but</p>").unwrap();
    wait_for("the picture", || shade(session.as_ref()) == Some(1));
    assert_eq!(played.seen().started, 1);
}

/// A file of the profile another program still has open, as a browser's
/// process slow to end or an antivirus does.
#[cfg(windows)]
#[test]
fn a_profile_folder_that_stayed_goes_when_the_next_page_opens() {
    use std::os::windows::fs::OpenOptionsExt;

    let played = Played::new("stayed", &[Act::Paint(1), Act::Paint(2)], TIMINGS);
    let session = played.open();
    wait_for("the picture", || shade(session.as_ref()) == Some(1));
    let folder = PathBuf::from(&played.seen().openings[0].profile);
    let held = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(folder.join("Cookies"))
        .unwrap();
    drop(session);
    // Its lock is let go once the removal was given up.
    let lock_file = folder.with_extension("lock");
    wait_for("the removal given up", || {
        fs::OpenOptions::new()
            .write(true)
            .open(&lock_file)
            .is_ok_and(|file| file.try_lock().is_ok())
    });
    assert!(folder.exists());
    drop(held);

    wait_for("the folder gone with another page", || {
        let next = played.open();
        wait_for("a page", || session_ended_or_shown(next.as_ref()));
        !folder.exists()
    });
}

/// Whether a page came to something, a picture or a reason.
#[cfg(windows)]
fn session_ended_or_shown(session: &dyn BrowserPageSession) -> bool {
    session
        .shown_since(0)
        .is_some_and(|shown| shown.picture.is_some() || shown.problem.is_some())
}
