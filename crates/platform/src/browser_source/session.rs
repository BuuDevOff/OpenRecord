//! The app's side of the pages (ADR-0313): one process per open page,
//! watched by a thread of its own.
//!
//! The thread starts the process through the plugin launcher, gives it
//! the page, and publishes the pictures it sends. A process that ends, or
//! says nothing for a while, is killed and started again after a pause;
//! after [`Timings::tries`] in a row it waits for Reload. One that took
//! more memory than its limit, or found nothing to draw with, waits for
//! Reload at once. A page that did not load is loaded again from time to
//! time, since an overlay tool may start after Open Record; so is a local
//! page whose file is not there, since its drive may be plugged in again.
//!
//! Opening, reloading and closing never wait for any of it. Only the end
//! of the app does, for the threads to end the processes and remove their
//! profile folders ([`BrowserPageEngine::finish`]).

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::browser_page::{
    BrowserPage, BrowserPageEngine, BrowserPageSession, PagePicture, PageProblem, PageRequest,
    PageShown,
};
use openrecord_application::ports::plugin_process::{
    LimitHit, PluginChild, PluginLaunch, PluginLauncher, PluginPipes, ProcessLimits,
};
use tracing::{error, info, warn};

use super::profile::ProfileFolder;
use super::protocol::{picture_bytes, FromHost, HostProblem, Opening, Pictures, ToHost};
use super::HOST_ARGUMENT;

/// What a page's process, its browser's processes included, may use: the
/// processor share plugins have, and room for a browser.
pub const LIMITS: ProcessLimits = ProcessLimits {
    memory_bytes: 2 * 1024 * 1024 * 1024,
    processor_percent: 50,
};

/// How long the watch of a page waits for something at most.
#[derive(Debug, Clone, Copy)]
pub struct Timings {
    /// How often a quiet process is looked at.
    pub look: Duration,
    /// How long a process may say nothing before it is killed.
    pub silence: Duration,
    /// Pause before a process that ended is started again.
    pub pause: Duration,
    /// How long a process runs before the ones that ended before it are
    /// forgotten.
    pub steady: Duration,
    /// How often a page that did not load is loaded again, and a missing
    /// file looked for.
    pub load_again: Duration,
    /// Processes started in a row before the page waits for Reload.
    pub tries: u32,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            look: Duration::from_millis(250),
            silence: Duration::from_secs(20),
            pause: Duration::from_secs(2),
            steady: Duration::from_secs(60),
            load_again: Duration::from_secs(10),
            tries: 4,
        }
    }
}

/// Opens pages, each in a process confined as plugins are.
#[derive(Debug)]
pub struct BrowserPageProcesses {
    host: Arc<HostProgram>,
    watches: Arc<Watches>,
}

/// How many pages have a thread that has not ended.
#[derive(Debug, Default)]
struct Watches {
    count: Mutex<usize>,
    ended: Condvar,
}

/// One page counted in [`Watches`], until its thread ends.
struct Counted(Arc<Watches>);

impl Counted {
    fn new(watches: &Arc<Watches>) -> Self {
        *lock(&watches.count) += 1;
        Self(Arc::clone(watches))
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        *lock(&self.0.count) -= 1;
        self.0.ended.notify_all();
    }
}

/// How the pages' processes are started.
#[derive(Debug)]
struct HostProgram {
    launcher: Arc<dyn PluginLauncher>,
    program: PathBuf,
    args: Vec<OsString>,
    /// Where the profile folders are made.
    profiles: PathBuf,
    timings: Timings,
    /// Whether the folders left behind, by a crash or by a browser slow to
    /// end, were removed.
    swept: AtomicBool,
}

impl BrowserPageProcesses {
    /// Pages drawn by `program`, started with [`HOST_ARGUMENT`] through
    /// `launcher`, their profiles in `profiles`. Starts nothing and
    /// touches no file.
    #[must_use]
    pub fn new(launcher: Arc<dyn PluginLauncher>, program: PathBuf, profiles: PathBuf) -> Self {
        Self::with_arguments(
            launcher,
            program,
            vec![HOST_ARGUMENT.into()],
            profiles,
            Timings::default(),
        )
    }

    /// The same, with other arguments and timings: for a stand-in process.
    #[must_use]
    pub fn with_arguments(
        launcher: Arc<dyn PluginLauncher>,
        program: PathBuf,
        args: Vec<OsString>,
        profiles: PathBuf,
        timings: Timings,
    ) -> Self {
        Self {
            host: Arc::new(HostProgram {
                launcher,
                program,
                args,
                profiles,
                timings,
                swept: AtomicBool::new(false),
            }),
            watches: Arc::default(),
        }
    }
}

impl BrowserPageEngine for BrowserPageProcesses {
    fn open(&self, request: &PageRequest) -> Box<dyn BrowserPageSession> {
        let (events, inbox) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let watch = Watch {
            host: Arc::clone(&self.host),
            request: request.clone(),
            shared: Arc::clone(&shared),
            events: events.clone(),
            inbox,
            _counted: Counted::new(&self.watches),
        };
        let spawned = thread::Builder::new()
            .name("openrecord-browser-page".to_owned())
            .spawn(move || watch.run());
        if let Err(error) = spawned {
            warn!(%error, "could not start the thread of a browser source");
            lock(&shared).fail(PageProblem::Failed);
        }
        Box::new(Session { shared, events })
    }

    fn finish(&self, wait: Duration) -> bool {
        let count = lock(&self.watches.count);
        let (count, _) = self
            .watches
            .ended
            .wait_timeout_while(count, wait, |count| *count > 0)
            .unwrap_or_else(PoisonError::into_inner);
        *count == 0
    }
}

/// What a session last showed, and which of its processes may change it.
#[derive(Debug, Default)]
struct Shared {
    /// The number of the running process; one that ended is not listened
    /// to any more.
    life: u64,
    shown: PageShown,
}

impl Shared {
    fn fail(&mut self, problem: PageProblem) {
        if self.shown.problem != Some(problem) || self.shown.picture.is_some() {
            self.shown = PageShown {
                revision: self.shown.revision + 1,
                picture: None,
                problem: Some(problem),
            };
        }
    }

    fn show(&mut self, picture: Option<PagePicture>) {
        self.shown = PageShown {
            revision: self.shown.revision + 1,
            picture,
            problem: None,
        };
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An open page, as its subscribers hold it.
#[derive(Debug)]
struct Session {
    shared: Arc<Mutex<Shared>>,
    events: Sender<Event>,
}

impl BrowserPageSession for Session {
    fn shown_since(&self, revision: u64) -> Option<PageShown> {
        let shared = lock(&self.shared);
        (shared.shown.revision != revision).then(|| shared.shown.clone())
    }

    fn reload(&self) {
        let _ = self.events.send(Event::Reload);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.events.send(Event::Close);
    }
}

/// What the watch of a page hears.
#[derive(Debug)]
enum Event {
    /// A subscriber asked for the page again.
    Reload,
    /// The last subscriber went.
    Close,
    /// The process of this number said something.
    Said(u64, Said),
}

#[derive(Debug)]
enum Said {
    /// It runs, or sent a picture.
    Alive,
    Loaded,
    Problem(HostProblem),
    /// Its pipe closed, or it sent something else than the protocol.
    Ended,
}

/// How a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// The last subscriber went.
    Closed,
    /// It ended by itself, or was killed for its silence.
    Stopped,
    /// It is not started again until Reload.
    GivenUp(PageProblem),
}

/// Why the pause between two processes ended.
enum Rest {
    /// The last subscriber went.
    Closed,
    /// Reload was asked.
    Asked,
    /// The pause is over.
    Over,
}

/// The thread of one page.
struct Watch {
    host: Arc<HostProgram>,
    request: PageRequest,
    shared: Arc<Mutex<Shared>>,
    /// Cloned for the reader of each process.
    events: Sender<Event>,
    inbox: Receiver<Event>,
    _counted: Counted,
}

/// A running process and the way to its input.
struct Running {
    child: Box<dyn PluginChild>,
    /// To the writer of its input; its drop closes the pipe.
    outbox: Sender<ToHost>,
    profile: ProfileFolder,
}

impl Watch {
    fn run(self) {
        let timings = self.host.timings;
        let mut stops = 0;
        loop {
            let started = Instant::now();
            let end = self.one_process();
            if started.elapsed() >= timings.steady {
                stops = 0;
            }
            let pause = match end {
                End::Closed => return,
                End::GivenUp(problem) => {
                    lock(&self.shared).fail(problem);
                    (problem == PageProblem::FileMissing).then_some(timings.load_again)
                }
                End::Stopped => {
                    stops += 1;
                    let again = stops < timings.tries;
                    warn!(stops, again, "the process of a browser source ended");
                    lock(&self.shared).fail(if again {
                        PageProblem::Stopped
                    } else {
                        PageProblem::StoppedTooOften
                    });
                    again.then_some(timings.pause)
                }
            };
            match self.rest(pause) {
                Rest::Closed => return,
                Rest::Asked => stops = 0,
                Rest::Over => {}
            }
        }
    }

    /// Wait for Reload, for `pause` at most when given.
    fn rest(&self, pause: Option<Duration>) -> Rest {
        let until = pause.map(|pause| Instant::now() + pause);
        loop {
            let event = match until {
                None => self
                    .inbox
                    .recv()
                    .map_err(|_| RecvTimeoutError::Disconnected),
                Some(until) => self
                    .inbox
                    .recv_timeout(until.saturating_duration_since(Instant::now())),
            };
            match event {
                Ok(Event::Reload) => return Rest::Asked,
                Ok(Event::Close) | Err(RecvTimeoutError::Disconnected) => return Rest::Closed,
                Err(RecvTimeoutError::Timeout) => return Rest::Over,
                Ok(Event::Said(..)) => {}
            }
        }
    }

    /// Start a process and follow it to its end.
    fn one_process(&self) -> End {
        if let BrowserPage::File(file) = &self.request.page {
            if !Path::new(file).is_file() {
                return End::GivenUp(PageProblem::FileMissing);
            }
        }
        let life = {
            let mut shared = lock(&self.shared);
            shared.life += 1;
            shared.life
        };
        let running = match self.start(life) {
            Ok(running) => running,
            Err(error) => {
                let kind = error.kind();
                if matches!(
                    kind,
                    io::ErrorKind::NotFound
                        | io::ErrorKind::PermissionDenied
                        | io::ErrorKind::StorageFull
                ) {
                    warn!(?kind, "the process of a browser source did not start");
                } else {
                    error!(?kind, "the process of a browser source did not start");
                }
                return End::GivenUp(PageProblem::Failed);
            }
        };
        let Running {
            mut child,
            outbox,
            profile,
        } = running;
        let end = self.follow(life, child.as_mut(), &outbox);
        // Nothing it still sends is shown.
        lock(&self.shared).life += 1;
        drop(outbox);
        child.kill();
        drop(child);
        if !profile.remove() {
            warn!("the profile folder of a browser source was not removed yet");
            // Looked for again when the next page opens.
            self.host.swept.store(false, Ordering::Release);
        }
        end
    }

    fn start(&self, life: u64) -> io::Result<Running> {
        let host = &self.host;
        if !host.swept.swap(true, Ordering::AcqRel) {
            ProfileFolder::sweep(&host.profiles);
        }
        let size = self.request.size;
        let picture = picture_bytes(size.width, size.height)
            .ok_or_else(|| io::Error::other("a page out of bounds"))?;
        let profile = ProfileFolder::create(&host.profiles)?;
        let folder = profile
            .path()
            .to_str()
            .ok_or_else(|| io::Error::other("a folder without a name"))?
            .to_owned();
        // Dropped on the way out of an error below, the child ends its
        // process.
        let PluginPipes {
            input,
            output,
            child,
        } = host.launcher.launch(&PluginLaunch {
            in_time: false,
            program: &host.program,
            args: &host.args,
            working_dir: profile.path(),
            limits: LIMITS,
        })?;
        let (outbox, letters) = mpsc::channel();
        write_letters(input, letters)?;
        let _ = outbox.send(ToHost::Open(Opening {
            page: self.request.page.clone(),
            width: size.width,
            height: size.height,
            fps: self.request.fps,
            css: self.request.css.clone(),
            profile: folder,
        }));
        self.listen(life, output, picture)?;
        info!(
            width = size.width,
            height = size.height,
            fps = self.request.fps,
            "the process of a browser source started"
        );
        Ok(Running {
            child,
            outbox,
            profile,
        })
    }

    /// Read what process number `life` sends, on a thread that ends with
    /// its pipe. What the page shows is published from there, in the order
    /// the process said it.
    fn listen(
        &self,
        life: u64,
        mut output: Box<dyn Read + Send>,
        picture: usize,
    ) -> io::Result<()> {
        let shared = Arc::clone(&self.shared);
        let events = self.events.clone();
        let size = self.request.size;
        thread::Builder::new()
            .name("openrecord-browser-read".to_owned())
            .spawn(move || {
                let mut kept = Pictures::default();
                loop {
                    let said = match FromHost::read_into(&mut output, picture, &mut kept) {
                        Ok(Some(FromHost::Picture(rows))) => {
                            let mut shared = lock(&shared);
                            if shared.life != life {
                                return;
                            }
                            shared.show(Some(PagePicture { size, rows }));
                            Said::Alive
                        }
                        Ok(Some(FromHost::Ready | FromHost::Alive)) => Said::Alive,
                        Ok(Some(FromHost::Loaded)) => {
                            let mut shared = lock(&shared);
                            if shared.life == life && shared.shown.problem.is_some() {
                                shared.show(None);
                            }
                            Said::Loaded
                        }
                        Ok(Some(FromHost::Problem(problem))) => {
                            let mut shared = lock(&shared);
                            if shared.life == life && problem == HostProblem::NotLoaded {
                                shared.fail(PageProblem::NotLoaded);
                            }
                            Said::Problem(problem)
                        }
                        Ok(None) | Err(_) => Said::Ended,
                    };
                    let over = matches!(said, Said::Ended);
                    if events.send(Event::Said(life, said)).is_err() || over {
                        return;
                    }
                }
            })?;
        Ok(())
    }

    fn follow(&self, life: u64, child: &mut dyn PluginChild, outbox: &Sender<ToHost>) -> End {
        let timings = self.host.timings;
        let mut heard = Instant::now();
        let mut unloaded: Option<Instant> = None;
        loop {
            let event = self.inbox.recv_timeout(timings.look);
            // A process past its memory limit may also have closed its
            // pipe: the limit is the reason.
            if child.limit_hit() == Some(LimitHit::Memory) {
                warn!("the process of a browser source went beyond its memory limit");
                return End::GivenUp(PageProblem::TooMuchMemory);
            }
            match event {
                Ok(Event::Close) | Err(RecvTimeoutError::Disconnected) => return End::Closed,
                Ok(Event::Reload) => {
                    unloaded = None;
                    let _ = outbox.send(ToHost::Reload);
                }
                Ok(Event::Said(from, said)) if from == life => {
                    heard = Instant::now();
                    match said {
                        Said::Alive => {}
                        Said::Loaded => unloaded = None,
                        Said::Problem(HostProblem::NotLoaded) => unloaded = Some(heard),
                        Said::Problem(HostProblem::RuntimeMissing) => {
                            return End::GivenUp(PageProblem::RuntimeMissing)
                        }
                        Said::Problem(HostProblem::Failed) => {
                            return End::GivenUp(PageProblem::Failed)
                        }
                        Said::Ended => return End::Stopped,
                    }
                }
                Ok(Event::Said(..)) | Err(RecvTimeoutError::Timeout) => {}
            }
            if heard.elapsed() >= timings.silence {
                warn!("the process of a browser source stopped answering");
                return End::Stopped;
            }
            if unloaded.is_some_and(|since| since.elapsed() >= timings.load_again) {
                unloaded = Some(Instant::now());
                let _ = outbox.send(ToHost::Reload);
            }
        }
    }
}

/// Write the letters to `input` as they come, on a thread of their own: a
/// process that does not read blocks nothing else.
fn write_letters(mut input: Box<dyn Write + Send>, letters: Receiver<ToHost>) -> io::Result<()> {
    thread::Builder::new()
        .name("openrecord-browser-write".to_owned())
        .spawn(move || {
            for letter in letters {
                if letter.write(&mut input).is_err() {
                    break;
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
