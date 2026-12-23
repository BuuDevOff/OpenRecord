//! The optional automatic remux after each recording (TASK.md 8.7,
//! ADR-0122): a launcher wrapper whose recordings, once stopped cleanly,
//! are copied into the container [`AutoRemux`] names, on a thread of
//! their own, after the free-space check of [`RemuxService`].
//!
//! The Stop returns as soon as the recording is closed: the remux never
//! delays it, and its failure never changes the recording, which is kept
//! as it was written. A recording that did not finish cleanly is left
//! for the recovery scanner and not remuxed. The policy is read at each
//! stop, so a change in Settings applies to the next one. Logs never carry a
//! path.
//!
//! A split recording (ADR-0176) is handed to the inner launcher with its
//! split, whose hook tells the wrapper of each later part: its first file,
//! then each part it created, are remuxed in order by one job ([`parts`]).
//!
//! A recording chosen as classic MP4 or MOV is classic once stopped
//! (ADR-0264) and is not remuxed.
//!
//! A remux that ends with its copy written calls the hook given to
//! [`RemuxJobs::when_remuxed`], on the remux's thread, so that the window
//! and, while it is behind, the system say so (ADR-0247). One that fails
//! calls the hook given to [`RemuxJobs::when_failed`] the same way: the
//! user counts on that copy. A cancelled one calls neither.
//!
//! At exit, [`RemuxJobs::cancel_on_exit`] cancels every remux still
//! running and waits a bounded time for their threads: a cancelled remux
//! removes what it began to write (the name it took and its `.partial`
//! file, ADR-0122) before its thread ends, so the wait is what keeps the
//! folder clean. No remux starts once the exit has begun. The library's
//! conversions and stem exports run through [`RemuxJobs::run`], so the
//! exit cancels and waits for them the same way.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::cancellation::{cancellation_pair, CancellationToken, Canceller};
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingChoice, RecordingContainer,
    RecordingLauncher, SplitRequest,
};
use openrecord_application::services::remux::{AutoRemux, RemuxService};
use tracing::{info, warn};

use self::parts::{remux_each, Outcome, Parts};

mod parts;

/// Name of the thread of an automatic remux.
pub const REMUX_THREAD: &str = "openrecord-auto-remux";

/// Name of the thread that passes the user's Cancel on to a job.
const CANCEL_THREAD: &str = "openrecord-job-cancel";

/// What decides, at each stop, whether the recording is remuxed.
pub type RemuxPolicy = Arc<dyn Fn() -> AutoRemux + Send + Sync>;

/// What a remux that wrote its copy, or failed to, calls, on the remux's
/// thread: it must only queue, as posting a notification does.
pub type RemuxedHook = Arc<dyn Fn() + Send + Sync>;

/// The automatic remuxes, library conversions and stem exports still
/// running, shared by the launcher, the library and the app's exit.
#[derive(Debug, Default)]
pub struct RemuxJobs {
    state: Mutex<Jobs>,
    ended: Condvar,
    /// Told of each remux that wrote its copy.
    remuxed: Told,
    /// Told of each remux that failed.
    failed: Told,
}

/// A hook of [`RemuxJobs`], once given.
#[derive(Default)]
struct Told(OnceLock<RemuxedHook>);

impl Told {
    /// Keep `hook`, unless one was given already.
    fn give(&self, hook: RemuxedHook) {
        if self.0.set(hook).is_err() {
            warn!("the remux hook was already given; the new one is left out");
        }
    }

    /// Call the hook, if one was given.
    fn tell(&self) {
        if let Some(hook) = self.0.get() {
            hook();
        }
    }
}

impl std::fmt::Debug for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Told")
            .field(&self.0.get().is_some())
            .finish()
    }
}

#[derive(Debug, Default)]
struct Jobs {
    /// Set once the app exits: no remux starts after it.
    closing: bool,
    /// Identifier of the last job.
    last: u64,
    /// The remuxes running, each with its canceller until it is
    /// cancelled.
    running: Vec<(u64, Option<Canceller>)>,
}

impl RemuxJobs {
    /// Call `hook` each time a remux writes its copy, from now on. Only
    /// the first hook given is kept.
    pub fn when_remuxed(&self, hook: RemuxedHook) {
        self.remuxed.give(hook);
    }

    /// Call `hook` each time a remux fails, from now on; one cancelled is
    /// not a failure. Only the first hook given is kept.
    pub fn when_failed(&self, hook: RemuxedHook) {
        self.failed.give(hook);
    }

    /// Register a remux about to start: its identifier and its token, or
    /// `None` once the exit has begun.
    fn begin(&self) -> Option<(u64, CancellationToken)> {
        let mut jobs = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if jobs.closing {
            return None;
        }
        jobs.last += 1;
        let id = jobs.last;
        let (canceller, cancel) = cancellation_pair();
        jobs.running.push((id, Some(canceller)));
        Some((id, cancel))
    }

    /// The remux `id` ended, whatever its outcome.
    fn end(&self, id: u64) {
        let mut jobs = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.running.retain(|(job, _)| *job != id);
        drop(jobs);
        self.ended.notify_all();
    }

    /// Run `work` as one of these jobs: the token it gets is cancelled by
    /// `cancel`, the user's, and by the exit, which then waits for `work`
    /// to return. `None`, `work` left alone, once the exit has begun.
    pub fn run<T>(
        &self,
        cancel: &CancellationToken,
        work: impl FnOnce(&CancellationToken) -> T,
    ) -> Option<T> {
        let (id, token) = self.begin()?;
        let _ending = Ending { jobs: self, id };
        Some(std::thread::scope(|scope| {
            // Dropped when `work` ends, whatever its end: the forwarding
            // thread ends with it.
            let (_working, worked) = cancellation_pair();
            let forwarding = std::thread::Builder::new()
                .name(CANCEL_THREAD.into())
                .spawn_scoped(scope, move || {
                    cancel.wait_either(&worked);
                    if cancel.is_cancelled() {
                        self.cancel(id);
                    }
                });
            if let Err(error) = forwarding {
                warn!(%error, "no thread to pass a cancellation on");
            }
            work(&token)
        }))
    }

    /// Cancel the job `id`; it stays listed until it ends.
    fn cancel(&self, id: u64) {
        let mut jobs = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, canceller)) = jobs.running.iter_mut().find(|(job, _)| *job == id) {
            *canceller = None;
        }
    }

    /// How many remuxes run now.
    // Read by the tests only.
    #[cfg_attr(not(test), allow(dead_code))]
    #[must_use]
    pub fn running(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .running
            .len()
    }

    /// At exit: start no remux from now on, cancel every one running and
    /// wait up to `wait` for their threads to remove what they began to
    /// write. Returns whether every one ended in time; one that did not
    /// may leave its files behind when the process ends.
    pub fn cancel_on_exit(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        let mut jobs = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        jobs.closing = true;
        let cancelled = jobs.running.len();
        // Each job stays listed until its thread ends.
        for (_, canceller) in &mut jobs.running {
            if let Some(canceller) = canceller.take() {
                canceller.cancel();
            }
        }
        while !jobs.running.is_empty() {
            let now = Instant::now();
            if now >= deadline {
                warn!(
                    left = jobs.running.len(),
                    "a remux did not end in time at exit; its files may stay"
                );
                return false;
            }
            jobs = self
                .ended
                .wait_timeout(jobs, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if cancelled > 0 {
            info!(cancelled, "the running remuxes were cancelled at exit");
        }
        true
    }
}

/// Lists its job as ended when dropped.
struct Ending<'a> {
    jobs: &'a RemuxJobs,
    id: u64,
}

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.jobs.end(self.id);
    }
}

/// A launcher whose recordings are remuxed after a clean stop when the
/// policy asks for it.
pub struct AutoRemuxLauncher {
    inner: Arc<dyn RecordingLauncher>,
    service: Arc<RemuxService>,
    policy: RemuxPolicy,
    jobs: Arc<RemuxJobs>,
    /// Tests: where the handle of each remux thread goes.
    #[cfg(test)]
    threads: Option<std::sync::mpsc::Sender<std::thread::JoinHandle<()>>>,
}

impl std::fmt::Debug for AutoRemuxLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutoRemuxLauncher").finish_non_exhaustive()
    }
}

impl AutoRemuxLauncher {
    /// Recordings of `inner`, remuxed by `service` when `policy` says so.
    #[must_use]
    pub fn new(
        inner: Arc<dyn RecordingLauncher>,
        service: Arc<RemuxService>,
        policy: RemuxPolicy,
    ) -> Self {
        Self {
            inner,
            service,
            policy,
            jobs: Arc::new(RemuxJobs::default()),
            #[cfg(test)]
            threads: None,
        }
    }

    /// The remuxes it runs, for the app to cancel at exit.
    #[must_use]
    pub fn jobs(&self) -> Arc<RemuxJobs> {
        Arc::clone(&self.jobs)
    }

    /// Tests: send the handle of each remux thread to `threads`.
    #[cfg(test)]
    #[must_use]
    fn with_threads(
        mut self,
        threads: std::sync::mpsc::Sender<std::thread::JoinHandle<()>>,
    ) -> Self {
        self.threads = Some(threads);
        self
    }

    /// `inner`, remuxed after its stop unless it is `finished` in place
    /// as classic MP4 or MOV, with the later `parts` of its split.
    fn wrap(
        &self,
        inner: Box<dyn LaunchedRecording>,
        finished: bool,
        parts: Option<Parts>,
    ) -> Box<dyn LaunchedRecording> {
        Box::new(Remuxed {
            inner,
            finished,
            parts,
            service: Arc::clone(&self.service),
            policy: Arc::clone(&self.policy),
            jobs: Arc::clone(&self.jobs),
            #[cfg(test)]
            threads: self.threads.clone(),
        })
    }
}

impl RecordingLauncher for AutoRemuxLauncher {
    fn setup(&self) -> Result<String, String> {
        self.inner.setup()
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.inner
            .launch(path)
            .map(|run| self.wrap(run, false, None))
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.inner
            .launch_in(path, container)
            .map(|run| self.wrap(run, container.finished_as().is_some(), None))
    }

    fn splits(&self) -> bool {
        self.inner.splits()
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let parts = Parts::default();
        self.inner
            .launch_split(path, container, parts.watch(split))
            .map(|run| self.wrap(run, container.finished_as().is_some(), Some(parts)))
    }

    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let parts = split.as_ref().map(|_| Parts::default());
        let split = split.map(|split| {
            parts
                .as_ref()
                .map_or(split.clone(), |parts| parts.watch(split))
        });
        self.inner
            .launch_selected(path, container, split, choice)
            .map(|run| self.wrap(run, container.finished_as().is_some(), parts))
    }
}

/// A recording remuxed after its stop when the policy says so.
struct Remuxed {
    inner: Box<dyn LaunchedRecording>,
    /// Finished in place as classic MP4 or MOV at its stop.
    finished: bool,
    /// The later parts of its split, if it splits.
    parts: Option<Parts>,
    service: Arc<RemuxService>,
    policy: RemuxPolicy,
    jobs: Arc<RemuxJobs>,
    #[cfg(test)]
    threads: Option<std::sync::mpsc::Sender<std::thread::JoinHandle<()>>>,
}

impl LaunchedRecording for Remuxed {
    fn recorded(&self) -> Duration {
        self.inner.recorded()
    }

    fn note(&self) -> Option<String> {
        self.inner.note()
    }

    fn is_paused(&self) -> bool {
        self.inner.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.inner.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.inner.resume()
    }

    fn ended(&self) -> Option<String> {
        self.inner.ended()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let Self {
            inner,
            finished,
            parts,
            service,
            policy,
            jobs,
            #[cfg(test)]
            threads,
        } = *self;
        let file = inner.stop()?;
        let policy = policy();
        if policy == AutoRemux::Off {
            return Ok(file);
        }
        if finished {
            info!("the recording is classic MP4 or MOV already: it is not remuxed");
            return Ok(file);
        }
        if !file.complete {
            info!("the recording did not finish cleanly: it is not remuxed");
            return Ok(file);
        }
        let Some((job, cancel)) = jobs.begin() else {
            info!("the app is closing: the recording is not remuxed");
            return Ok(file);
        };
        let mut files = vec![file.path.clone()];
        files.extend(parts.map_or_default(|parts| parts.created()));
        let running = Arc::clone(&jobs);
        let spawned = std::thread::Builder::new()
            .name(REMUX_THREAD.into())
            .spawn(move || {
                match remux_each(&service, policy, &files, &cancel) {
                    Outcome::Written => running.remuxed.tell(),
                    Outcome::Failed => running.failed.tell(),
                    Outcome::Nothing => {}
                }
                running.end(job);
            });
        match spawned {
            #[cfg(test)]
            Ok(handle) => {
                if let Some(threads) = threads {
                    let _ = threads.send(handle);
                }
            }
            #[cfg(not(test))]
            Ok(_) => {}
            Err(error) => {
                jobs.end(job);
                warn!(%error, "no thread to remux the recording");
            }
        }
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    use openrecord_application::ports::muxing::Container;
    use openrecord_application::ports::remux::{RemuxError, RemuxPlan, Remuxed as Done, Remuxer};
    use openrecord_application::ports::volume_space::VolumeSpace;
    use openrecord_application::stand_ins::InMemoryVolumeSpace;

    use super::*;

    /// A remuxer that remembers what it was asked to remux.
    #[derive(Default)]
    struct Fake {
        remuxed: Mutex<Vec<(PathBuf, Container)>>,
    }

    impl Remuxer for Fake {
        fn targets(&self) -> Vec<Container> {
            vec![Container::Mp4]
        }

        fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
            Ok(RemuxPlan {
                source: source.to_owned(),
                target,
                output_len: 1_000,
                tracks: 1,
                samples: 30,
                duration: Duration::from_secs(1),
            })
        }

        fn remux(&self, plan: &RemuxPlan, _cancel: &CancellationToken) -> Result<Done, RemuxError> {
            self.remuxed
                .lock()
                .unwrap()
                .push((plan.source.clone(), plan.target));
            Ok(Done {
                source: plan.source.clone(),
                output: plan.source.with_extension("remuxed.mp4"),
                bytes: plan.output_len,
            })
        }
    }

    /// A launcher whose recordings stop complete or not, and that says
    /// which container it was asked for.
    struct Launcher {
        complete: bool,
        asked: Mutex<Vec<RecordingContainer>>,
        /// The limits of each split launch.
        split: Mutex<Vec<openrecord_application::services::recording::SplitLimits>>,
    }

    impl RecordingLauncher for Launcher {
        fn setup(&self) -> Result<String, String> {
            Ok("fake".into())
        }

        fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.launch_in(path, RecordingContainer::FragmentedMp4)
        }

        fn launch_in(
            &self,
            path: &Path,
            container: RecordingContainer,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            self.asked.lock().unwrap().push(container);
            Ok(Box::new(Run {
                path: path.to_owned(),
                complete: self.complete,
            }))
        }

        fn splits(&self) -> bool {
            true
        }

        /// Tells the hook of a second part, then records as `launch_in`.
        fn launch_split(
            &self,
            path: &Path,
            container: RecordingContainer,
            split: SplitRequest,
        ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
            if let Some(before) = &split.before_part {
                before(&path.with_file_name("clip part 002.mp4"));
            }
            self.split.lock().unwrap().push(split.limits);
            self.launch_in(path, container)
        }
    }

    struct Run {
        path: PathBuf,
        complete: bool,
    }

    impl LaunchedRecording for Run {
        fn recorded(&self) -> Duration {
            Duration::from_secs(1)
        }

        fn ended(&self) -> Option<String> {
            Some("ended".into())
        }

        fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
            Ok(RecordedFile {
                path: self.path,
                recorded: Duration::from_secs(1),
                bytes: 10,
                frames: 30,
                dropped: 0,
                complete: self.complete,
            })
        }
    }

    struct Rig {
        launcher: AutoRemuxLauncher,
        inner: Arc<Launcher>,
        remuxer: Arc<Fake>,
        threads: mpsc::Receiver<JoinHandle<()>>,
    }

    fn rig(complete: bool, policy: AutoRemux) -> Rig {
        let remuxer = Arc::new(Fake::default());
        let (launcher, inner, threads) =
            launcher_with(complete, policy, Arc::clone(&remuxer) as Arc<dyn Remuxer>);
        Rig {
            launcher,
            inner,
            remuxer,
            threads,
        }
    }

    fn launcher_with(
        complete: bool,
        policy: AutoRemux,
        remuxer: Arc<dyn Remuxer>,
    ) -> (
        AutoRemuxLauncher,
        Arc<Launcher>,
        mpsc::Receiver<JoinHandle<()>>,
    ) {
        let inner = Arc::new(Launcher {
            complete,
            asked: Mutex::new(Vec::new()),
            split: Mutex::new(Vec::new()),
        });
        let space = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        })));
        let service = Arc::new(RemuxService::new(remuxer, space));
        let (sender, threads) = mpsc::channel();
        let launcher =
            AutoRemuxLauncher::new(Arc::clone(&inner) as _, service, Arc::new(move || policy))
                .with_threads(sender);
        (launcher, inner, threads)
    }

    /// A remuxer that takes its output's name and starts its `.partial`
    /// file next to the recording, as the file remuxer does, then waits:
    /// for the cancellation when `obeys`, for `release` otherwise. On the
    /// cancellation it removes both, as the port asks.
    struct Slow {
        obeys: bool,
        started: Mutex<mpsc::Sender<()>>,
        release: Mutex<mpsc::Receiver<()>>,
    }

    impl Slow {
        fn new(obeys: bool) -> (Arc<Self>, mpsc::Receiver<()>, mpsc::Sender<()>) {
            let (started, on_start) = mpsc::channel();
            let (release, released) = mpsc::channel();
            let slow = Arc::new(Self {
                obeys,
                started: Mutex::new(started),
                release: Mutex::new(released),
            });
            (slow, on_start, release)
        }

        fn names(source: &Path) -> (PathBuf, PathBuf) {
            let output = source.with_extension("remuxed.mp4");
            let partial = source.with_extension("remuxed.mp4.partial");
            (output, partial)
        }
    }

    impl Remuxer for Slow {
        fn targets(&self) -> Vec<Container> {
            vec![Container::Mp4]
        }

        fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
            Ok(RemuxPlan {
                source: source.to_owned(),
                target,
                output_len: 1_000,
                tracks: 1,
                samples: 30,
                duration: Duration::from_secs(1),
            })
        }

        fn remux(&self, plan: &RemuxPlan, cancel: &CancellationToken) -> Result<Done, RemuxError> {
            let (output, partial) = Self::names(&plan.source);
            fs::write(&output, b"").unwrap();
            fs::write(&partial, b"half").unwrap();
            self.started.lock().unwrap().send(()).unwrap();
            if self.obeys {
                // Disconnected once cancelled; the bound keeps a broken
                // test from hanging.
                let _ = cancel.receiver().recv_timeout(Duration::from_secs(30));
            } else {
                let _ = self
                    .release
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(30));
            }
            if cancel.is_cancelled() {
                fs::remove_file(&partial).unwrap();
                fs::remove_file(&output).unwrap();
                return Err(RemuxError::Cancelled);
            }
            fs::rename(&partial, &output).unwrap();
            Ok(Done {
                source: plan.source.clone(),
                output,
                bytes: 4,
            })
        }
    }

    /// An empty folder of its own under the temporary folder.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-auto-remux-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> BTreeSet<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn clip() -> PathBuf {
        std::env::temp_dir().join("folder").join("clip.mp4")
    }

    #[test]
    fn a_clean_stop_is_remuxed_on_a_thread_when_the_policy_asks() {
        let rig = rig(true, AutoRemux::To(Container::Mp4));
        let run = rig
            .launcher
            .launch_in(&clip(), RecordingContainer::FragmentedMp4)
            .unwrap();
        assert_eq!(run.ended().as_deref(), Some("ended"), "forwarded");
        let file = run.stop().unwrap();
        assert_eq!(file.path, clip());
        let thread = rig.threads.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(thread.thread().name(), Some(REMUX_THREAD));
        thread.join().unwrap();
        assert_eq!(
            *rig.remuxer.remuxed.lock().unwrap(),
            vec![(clip(), Container::Mp4)]
        );
        assert_eq!(rig.launcher.jobs().running(), 0, "the job ended");
    }

    #[test]
    fn one_hook_hears_of_each_copy_written_and_the_other_of_each_failure() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let told = |jobs: &RemuxJobs| {
            let count = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&count);
            jobs.when_remuxed(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }));
            count
        };
        let told_failed = |jobs: &RemuxJobs| {
            let count = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&count);
            jobs.when_failed(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }));
            count
        };
        let copying = rig(true, AutoRemux::To(Container::Mp4));
        let count = told(&copying.launcher.jobs());
        let failures = told_failed(&copying.launcher.jobs());
        for _ in 0..2 {
            let run = copying.launcher.launch(&clip()).unwrap();
            run.stop().unwrap();
            let thread = copying
                .threads
                .recv_timeout(Duration::from_secs(30))
                .unwrap();
            thread.join().unwrap();
        }
        assert_eq!(count.load(Ordering::SeqCst), 2, "one per copy written");
        assert_eq!(failures.load(Ordering::SeqCst), 0);

        // Off and an unclean stop tell nothing; a failed remux is told.
        for (complete, policy) in [
            (true, AutoRemux::Off),
            (false, AutoRemux::To(Container::Mp4)),
        ] {
            let rig = rig(complete, policy);
            let count = told(&rig.launcher.jobs());
            let failures = told_failed(&rig.launcher.jobs());
            rig.launcher.launch(&clip()).unwrap().stop().unwrap();
            assert!(rig.threads.try_recv().is_err(), "a remux thread started");
            assert_eq!(count.load(Ordering::SeqCst), 0);
            assert_eq!(failures.load(Ordering::SeqCst), 0);
        }
        let (launcher, _, threads) = launcher_with(
            true,
            AutoRemux::To(Container::Mp4),
            Arc::new(Failing) as Arc<dyn Remuxer>,
        );
        let count = told(&launcher.jobs());
        let failures = told_failed(&launcher.jobs());
        launcher.launch(&clip()).unwrap().stop().unwrap();
        threads
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 0, "a failed remux");
        assert_eq!(failures.load(Ordering::SeqCst), 1, "told as a failure");
    }

    /// A remuxer that fails every remux.
    struct Failing;

    impl Remuxer for Failing {
        fn targets(&self) -> Vec<Container> {
            vec![Container::Mp4]
        }

        fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
            Fake::default().plan(source, target)
        }

        fn remux(
            &self,
            _plan: &RemuxPlan,
            _cancel: &CancellationToken,
        ) -> Result<Done, RemuxError> {
            Err(RemuxError::Unreadable)
        }
    }

    #[test]
    fn nothing_is_remuxed_when_off_or_after_an_unclean_stop() {
        for (complete, policy) in [
            (true, AutoRemux::Off),
            (false, AutoRemux::To(Container::Mp4)),
        ] {
            let rig = rig(complete, policy);
            let run = rig.launcher.launch(&clip()).unwrap();
            assert_eq!(run.stop().unwrap().complete, complete);
            assert!(rig.threads.try_recv().is_err(), "a remux thread started");
            assert!(rig.remuxer.remuxed.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn the_container_asked_for_reaches_the_inner_launcher() {
        let rig = rig(true, AutoRemux::Off);
        for container in RecordingContainer::ALL {
            let path = clip().with_extension(container.extension());
            rig.launcher.launch_in(&path, container).unwrap();
        }
        assert_eq!(
            *rig.inner.asked.lock().unwrap(),
            RecordingContainer::ALL.to_vec()
        );
        assert_eq!(rig.launcher.setup(), Ok("fake".into()));
    }

    #[test]
    fn a_split_reaches_the_inner_launcher_and_its_first_file_is_remuxed() {
        use openrecord_application::services::recording::SplitLimits;
        let rig = rig(true, AutoRemux::To(Container::Mp4));
        assert!(rig.launcher.splits());
        let told = Arc::new(Mutex::new(Vec::new()));
        let limits = SplitLimits {
            max_bytes: None,
            max_duration: Some(Duration::from_secs(600)),
        };
        let split = SplitRequest {
            limits,
            before_part: Some({
                let told = Arc::clone(&told);
                Arc::new(move |part: &Path| told.lock().unwrap().push(part.to_owned()))
            }),
        };
        let run = rig
            .launcher
            .launch_split(&clip(), RecordingContainer::FragmentedMp4, split)
            .unwrap();
        assert_eq!(*rig.inner.split.lock().unwrap(), [limits]);
        assert_eq!(
            *told.lock().unwrap(),
            [clip().with_file_name("clip part 002.mp4")]
        );
        assert_eq!(run.stop().unwrap().path, clip());
        let thread = rig.threads.recv_timeout(Duration::from_secs(30)).unwrap();
        thread.join().unwrap();
        assert_eq!(
            *rig.remuxer.remuxed.lock().unwrap(),
            vec![(clip(), Container::Mp4)]
        );
    }

    #[test]
    fn a_remux_running_at_exit_is_cancelled_and_leaves_only_the_recording() {
        let dir = folder("exit");
        let source = dir.join("clip.mp4");
        fs::write(&source, b"recording").unwrap();
        let (slow, started, _release) = Slow::new(true);
        let (launcher, _, threads) = launcher_with(true, AutoRemux::To(Container::Mp4), slow);
        let jobs = launcher.jobs();
        let run = launcher
            .launch_in(&source, RecordingContainer::FragmentedMp4)
            .unwrap();
        run.stop().unwrap();
        started.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(jobs.running(), 1);
        assert_eq!(
            names(&dir),
            set(&["clip.mp4", "clip.remuxed.mp4", "clip.remuxed.mp4.partial"]),
            "the remux has begun to write"
        );

        jobs.when_failed(Arc::new(|| panic!("a cancelled remux did not fail")));
        assert!(jobs.cancel_on_exit(Duration::from_secs(10)));
        assert_eq!(jobs.running(), 0);
        assert_eq!(names(&dir), set(&["clip.mp4"]), "nothing is left behind");
        assert_eq!(fs::read(&source).unwrap(), b"recording");
        threads
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .join()
            .unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_remux_left_alone_finishes_and_no_remux_starts_once_the_exit_began() {
        let dir = folder("closing");
        let source = dir.join("clip.mp4");
        fs::write(&source, b"recording").unwrap();
        let (slow, started, release) = Slow::new(false);
        let (launcher, _, threads) = launcher_with(true, AutoRemux::To(Container::Mp4), slow);
        let jobs = launcher.jobs();
        launcher.launch(&source).unwrap().stop().unwrap();
        started.recv_timeout(Duration::from_secs(10)).unwrap();
        release.send(()).unwrap();
        threads
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(names(&dir), set(&["clip.mp4", "clip.remuxed.mp4"]));
        assert_eq!(jobs.running(), 0);

        // Nothing runs: the exit returns at once, and a recording stopped
        // after it is kept as it is.
        assert!(jobs.cancel_on_exit(Duration::ZERO));
        fs::remove_file(dir.join("clip.remuxed.mp4")).unwrap();
        let file = launcher.launch(&source).unwrap().stop().unwrap();
        assert!(file.complete);
        assert!(threads.try_recv().is_err(), "a remux started at exit");
        assert!(started.try_recv().is_err());
        assert_eq!(names(&dir), set(&["clip.mp4"]));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_remux_that_ignores_the_cancel_is_waited_for_no_longer_than_asked() {
        let dir = folder("stubborn");
        let source = dir.join("clip.mp4");
        fs::write(&source, b"recording").unwrap();
        let (slow, started, release) = Slow::new(false);
        let (launcher, _, threads) = launcher_with(true, AutoRemux::To(Container::Mp4), slow);
        let jobs = launcher.jobs();
        launcher.launch(&source).unwrap().stop().unwrap();
        started.recv_timeout(Duration::from_secs(10)).unwrap();

        let asked = Instant::now();
        assert!(!jobs.cancel_on_exit(Duration::from_millis(100)));
        let waited = asked.elapsed();
        assert!(waited >= Duration::from_millis(100), "{waited:?}");
        assert!(waited < Duration::from_secs(5), "{waited:?}");
        assert_eq!(jobs.running(), 1, "still running");

        // Once it looks at its token, it cleans up after itself.
        release.send(()).unwrap();
        threads
            .recv_timeout(Duration::from_secs(30))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(jobs.running(), 0);
        assert_eq!(names(&dir), set(&["clip.mp4"]));
        fs::remove_dir_all(&dir).unwrap();
    }
}
