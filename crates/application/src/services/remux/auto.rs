//! The automatic remux of ADR-0122 §5 around the Record control.
//!
//! [`AutoRemuxRecorder`] passes every call to the recorder it wraps. When
//! a stop through it returns a recording that finished cleanly and the
//! policy, asked at that moment, names a container, the recording is
//! copied to it on a thread of its own ([`AUTO_REMUX_THREAD`]) through
//! [`RemuxService::after_recording`], after its free-space check. The
//! recording is never changed or removed; a refused or failed remux is
//! logged, kept as [`AutoRemuxRecorder::last`] and leaves no file behind.
//!
//! A recording that ends on its own (a failure, the low-space stop of
//! ADR-0084) is not remuxed: only a stop asked through this recorder is.
//! [`AutoRemuxRecorder::close`] cancels the remuxes in flight, waits for
//! them and refuses new ones; the composition root calls it before the
//! app exits, so an exit never leaves a half-written copy.
//!
//! Logs carry what happened, never a path.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use tracing::{info, warn};

use super::{AutoRemux, RemuxFailure, RemuxService};
use crate::cancellation::{cancellation_pair, Canceller};
use crate::ports::recorder::{RecordedFile, Recorder, RecorderError, RecorderStatus};
use crate::ports::remux::Remuxed;

/// The name of the threads that remux finished recordings.
pub const AUTO_REMUX_THREAD: &str = "openrecord-auto-remux";

/// Where finished recordings go: asked at each stop, so a change in
/// Settings applies to the next recording without a restart.
pub type AutoRemuxPolicy = Arc<dyn Fn() -> AutoRemux + Send + Sync>;

/// The last automatic remux of this session.
pub type AutoRemuxOutcome = Result<Remuxed, RemuxFailure>;

/// A recorder whose finished recordings are remuxed when the policy says
/// so. See the module documentation.
pub struct AutoRemuxRecorder {
    inner: Arc<dyn Recorder>,
    remux: Arc<RemuxService>,
    policy: AutoRemuxPolicy,
    jobs: Mutex<Jobs>,
    last: Arc<Mutex<Option<AutoRemuxOutcome>>>,
}

#[derive(Default)]
struct Jobs {
    closed: bool,
    running: Vec<Job>,
}

/// A remux in flight. Dropping the canceller would cancel it, so it is
/// kept until the thread is joined.
struct Job {
    canceller: Canceller,
    handle: JoinHandle<()>,
}

impl std::fmt::Debug for AutoRemuxRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let jobs = lock(&self.jobs);
        f.debug_struct("AutoRemuxRecorder")
            .field("closed", &jobs.closed)
            .field("running", &jobs.running.len())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Every change under these locks is complete before anything that
    // can panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AutoRemuxRecorder {
    /// `inner`, with each recording it finishes remuxed by `remux` as
    /// `policy` says at the time of the stop.
    #[must_use]
    pub fn new(
        inner: Arc<dyn Recorder>,
        remux: Arc<RemuxService>,
        policy: AutoRemuxPolicy,
    ) -> Self {
        Self {
            inner,
            remux,
            policy,
            jobs: Mutex::new(Jobs::default()),
            last: Arc::new(Mutex::new(None)),
        }
    }

    /// What the last automatic remux of this session gave, once it is
    /// done; `None` before the first one ends.
    #[must_use]
    pub fn last(&self) -> Option<AutoRemuxOutcome> {
        lock(&self.last).clone()
    }

    /// How many remuxes are still running.
    #[must_use]
    pub fn running(&self) -> usize {
        let mut jobs = lock(&self.jobs);
        prune(&mut jobs.running);
        jobs.running.len()
    }

    /// Cancel every remux in flight, wait for their threads, and remux
    /// nothing from now on. A cancelled remux removes what it wrote.
    /// Returns how many were still running.
    pub fn close(&self) -> usize {
        let running = {
            let mut jobs = lock(&self.jobs);
            jobs.closed = true;
            std::mem::take(&mut jobs.running)
        };
        let count = running
            .iter()
            .filter(|job| !job.handle.is_finished())
            .count();
        for job in running {
            job.canceller.cancel();
            if job.handle.join().is_err() {
                warn!("an automatic remux thread panicked");
            }
        }
        if count > 0 {
            info!(count, "automatic remuxes cancelled at exit");
        }
        count
    }

    /// Wait for every remux in flight without cancelling it.
    pub fn wait(&self) {
        let running = std::mem::take(&mut lock(&self.jobs).running);
        for job in running {
            if job.handle.join().is_err() {
                warn!("an automatic remux thread panicked");
            }
            drop(job.canceller);
        }
    }

    /// Remux `file` when it finished cleanly and the policy names a
    /// container.
    fn after_stop(&self, file: &RecordedFile) {
        if !file.complete {
            info!("the recording did not finish cleanly: no automatic remux");
            return;
        }
        let policy = (self.policy)();
        if policy == AutoRemux::Off {
            return;
        }
        let mut jobs = lock(&self.jobs);
        if jobs.closed {
            info!("closing: the recording is not remuxed");
            return;
        }
        prune(&mut jobs.running);
        let (canceller, cancel) = cancellation_pair();
        let remux = Arc::clone(&self.remux);
        let last = Arc::clone(&self.last);
        let source: PathBuf = file.path.clone();
        let spawned = std::thread::Builder::new()
            .name(AUTO_REMUX_THREAD.into())
            .spawn(move || {
                let outcome = remux_now(&remux, policy, &source, &cancel);
                if let Some(outcome) = outcome {
                    *lock(&last) = Some(outcome);
                }
            });
        match spawned {
            Ok(handle) => jobs.running.push(Job { canceller, handle }),
            Err(error) => warn!(%error, "the automatic remux could not start"),
        }
    }
}

/// The remux of `source` as `policy` says; `None` when it did nothing.
fn remux_now(
    remux: &RemuxService,
    policy: AutoRemux,
    source: &Path,
    cancel: &crate::cancellation::CancellationToken,
) -> Option<AutoRemuxOutcome> {
    match remux.after_recording(policy, source, cancel) {
        Ok(None) => None,
        Ok(Some(remuxed)) => {
            info!(
                bytes = remuxed.bytes,
                "the recording was remuxed on its own"
            );
            Some(Ok(remuxed))
        }
        Err(failure) => {
            // The service logged why.
            warn!("the automatic remux did not happen; the recording is kept as it is");
            Some(Err(failure))
        }
    }
}

/// Drop the jobs whose thread ended.
fn prune(running: &mut Vec<Job>) {
    running.retain(|job| !job.handle.is_finished());
}

impl Recorder for AutoRemuxRecorder {
    fn status(&self) -> RecorderStatus {
        self.inner.status()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.inner.start()
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        let file = self.inner.stop()?;
        self.after_stop(&file);
        Ok(file)
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.inner.pause()
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.inner.resume()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::cancellation::CancellationToken;
    use crate::ports::muxing::Container;
    use crate::ports::remux::{RemuxError, RemuxPlan, Remuxer};
    use crate::ports::volume_space::VolumeSpace;
    use crate::stand_ins::InMemoryVolumeSpace;

    /// A recorder whose stop returns `file`.
    struct Fake {
        file: Mutex<RecordedFile>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Fake {
        fn new(complete: bool) -> Arc<Self> {
            Arc::new(Self {
                file: Mutex::new(RecordedFile {
                    path: PathBuf::from("rec").join("clip.mp4"),
                    recorded: Duration::from_secs(3),
                    bytes: 1_000,
                    frames: 90,
                    dropped: 0,
                    complete,
                }),
                calls: Mutex::new(Vec::new()),
            })
        }
    }

    impl Recorder for Fake {
        fn status(&self) -> RecorderStatus {
            self.calls.lock().unwrap().push("status");
            RecorderStatus::Starting
        }
        fn start(&self) -> Result<PathBuf, RecorderError> {
            self.calls.lock().unwrap().push("start");
            Ok(self.file.lock().unwrap().path.clone())
        }
        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            self.calls.lock().unwrap().push("stop");
            Ok(self.file.lock().unwrap().clone())
        }
        fn pause(&self) -> Result<(), RecorderError> {
            self.calls.lock().unwrap().push("pause");
            Ok(())
        }
        fn resume(&self) -> Result<(), RecorderError> {
            self.calls.lock().unwrap().push("resume");
            Ok(())
        }
    }

    /// A remuxer that plans `len` bytes and, when gated, waits for the
    /// gate or a cancellation before it writes.
    struct Copier {
        len: u64,
        gate: Option<Mutex<mpsc::Receiver<()>>>,
        sources: Mutex<Vec<PathBuf>>,
        cancelled: AtomicBool,
    }

    impl Copier {
        fn new(len: u64) -> Arc<Self> {
            Arc::new(Self {
                len,
                gate: None,
                sources: Mutex::new(Vec::new()),
                cancelled: AtomicBool::new(false),
            })
        }
    }

    impl Remuxer for Copier {
        fn targets(&self) -> Vec<Container> {
            vec![Container::Mp4]
        }
        fn plan(&self, source: &Path, target: Container) -> Result<RemuxPlan, RemuxError> {
            Ok(RemuxPlan {
                source: source.to_path_buf(),
                target,
                output_len: self.len,
                tracks: 1,
                samples: 90,
                duration: Duration::from_secs(3),
            })
        }
        fn remux(
            &self,
            plan: &RemuxPlan,
            cancel: &CancellationToken,
        ) -> Result<Remuxed, RemuxError> {
            if let Some(gate) = &self.gate {
                let gate = gate.lock().unwrap();
                loop {
                    if cancel.is_cancelled() {
                        self.cancelled.store(true, Ordering::SeqCst);
                        return Err(RemuxError::Cancelled);
                    }
                    if gate.recv_timeout(Duration::from_millis(5)).is_ok() {
                        break;
                    }
                }
            }
            self.sources.lock().unwrap().push(plan.source.clone());
            Ok(Remuxed {
                source: plan.source.clone(),
                output: plan.source.with_extension("remuxed.mp4"),
                bytes: plan.output_len,
            })
        }
    }

    fn service(copier: &Arc<Copier>, available: u64) -> Arc<RemuxService> {
        let space = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available,
            total: u64::MAX,
        })));
        Arc::new(RemuxService::new(Arc::clone(copier) as _, space).with_headroom(100))
    }

    fn policy(policy: AutoRemux) -> AutoRemuxPolicy {
        Arc::new(move || policy)
    }

    #[test]
    fn a_finished_recording_is_remuxed_when_the_policy_names_a_container() {
        let inner = Fake::new(true);
        let copier = Copier::new(500);
        let recorder = AutoRemuxRecorder::new(
            inner.clone(),
            service(&copier, 10_000),
            policy(AutoRemux::To(Container::Mp4)),
        );
        let file = recorder.stop().expect("stopped");
        assert_eq!(file.path, PathBuf::from("rec").join("clip.mp4"));
        recorder.wait();
        assert_eq!(
            *copier.sources.lock().unwrap(),
            std::slice::from_ref(&file.path)
        );
        let last = recorder.last().expect("an outcome").expect("remuxed");
        assert_eq!(last.bytes, 500);
        assert_eq!(recorder.running(), 0);
    }

    #[test]
    fn nothing_is_remuxed_when_the_policy_is_off_or_the_recording_did_not_finish() {
        let copier = Copier::new(500);
        let off = AutoRemuxRecorder::new(
            Fake::new(true),
            service(&copier, 10_000),
            policy(AutoRemux::Off),
        );
        off.stop().expect("stopped");
        off.wait();
        let cut = AutoRemuxRecorder::new(
            Fake::new(false),
            service(&copier, 10_000),
            policy(AutoRemux::To(Container::Mp4)),
        );
        cut.stop().expect("stopped");
        cut.wait();
        assert!(copier.sources.lock().unwrap().is_empty());
        assert!(off.last().is_none());
        assert!(cut.last().is_none());
    }

    #[test]
    fn the_policy_is_asked_at_each_stop() {
        let copier = Copier::new(500);
        let on = Arc::new(AtomicBool::new(false));
        let asked = Arc::clone(&on);
        let recorder = AutoRemuxRecorder::new(
            Fake::new(true),
            service(&copier, 10_000),
            Arc::new(move || {
                if asked.load(Ordering::SeqCst) {
                    AutoRemux::To(Container::Mp4)
                } else {
                    AutoRemux::Off
                }
            }),
        );
        recorder.stop().expect("stopped");
        recorder.wait();
        assert!(copier.sources.lock().unwrap().is_empty());
        on.store(true, Ordering::SeqCst);
        recorder.stop().expect("stopped");
        recorder.wait();
        assert_eq!(copier.sources.lock().unwrap().len(), 1);
    }

    #[test]
    fn too_little_space_is_reported_and_the_recording_kept() {
        let copier = Copier::new(500);
        let recorder = AutoRemuxRecorder::new(
            Fake::new(true),
            service(&copier, 599),
            policy(AutoRemux::To(Container::Mp4)),
        );
        let file = recorder.stop().expect("the stop itself succeeds");
        assert!(file.complete);
        recorder.wait();
        assert_eq!(
            recorder.last(),
            Some(Err(RemuxFailure::NotEnoughSpace {
                available: 599,
                needed: 600
            }))
        );
        assert!(copier.sources.lock().unwrap().is_empty());
    }

    #[test]
    fn close_cancels_a_remux_in_flight_and_refuses_new_ones() {
        let (open, gate) = mpsc::channel();
        let copier = Arc::new(Copier {
            len: 500,
            gate: Some(Mutex::new(gate)),
            sources: Mutex::new(Vec::new()),
            cancelled: AtomicBool::new(false),
        });
        let recorder = AutoRemuxRecorder::new(
            Fake::new(true),
            service(&copier, 10_000),
            policy(AutoRemux::To(Container::Mp4)),
        );
        recorder.stop().expect("stopped");
        assert_eq!(recorder.running(), 1);
        assert_eq!(recorder.close(), 1);
        assert!(copier.cancelled.load(Ordering::SeqCst));
        assert_eq!(
            recorder.last(),
            Some(Err(RemuxFailure::Remux(RemuxError::Cancelled)))
        );
        // Closed: a later stop records nothing new.
        recorder.stop().expect("stopped");
        assert_eq!(recorder.running(), 0);
        drop(open);
        assert!(copier.sources.lock().unwrap().is_empty());
    }

    #[test]
    fn every_other_call_reaches_the_recorder_it_wraps() {
        let inner = Fake::new(true);
        let copier = Copier::new(1);
        let recorder = AutoRemuxRecorder::new(
            inner.clone(),
            service(&copier, 10_000),
            policy(AutoRemux::Off),
        );
        assert_eq!(recorder.status(), RecorderStatus::Starting);
        recorder.start().expect("started");
        recorder.pause().expect("paused");
        recorder.resume().expect("resumed");
        recorder.stop().expect("stopped");
        assert_eq!(
            *inner.calls.lock().unwrap(),
            ["status", "start", "pause", "resume", "stop"]
        );
        let debug = format!("{recorder:?}");
        assert!(!debug.contains("clip"), "{debug}");
    }
}
