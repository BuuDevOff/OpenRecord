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

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingContainer, RecordingLauncher,
};
use openrecord_application::services::remux::{AutoRemux, RemuxService};
use tracing::{info, warn};

/// Name of the thread of an automatic remux.
pub const REMUX_THREAD: &str = "openrecord-auto-remux";

/// What decides, at each stop, whether the recording is remuxed.
pub type RemuxPolicy = Arc<dyn Fn() -> AutoRemux + Send + Sync>;

/// A launcher whose recordings are remuxed after a clean stop when the
/// policy asks for it.
pub struct AutoRemuxLauncher {
    inner: Arc<dyn RecordingLauncher>,
    service: Arc<RemuxService>,
    policy: RemuxPolicy,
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
            #[cfg(test)]
            threads: None,
        }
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

    fn wrap(&self, inner: Box<dyn LaunchedRecording>) -> Box<dyn LaunchedRecording> {
        Box::new(Remuxed {
            inner,
            service: Arc::clone(&self.service),
            policy: Arc::clone(&self.policy),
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
        self.inner.launch(path).map(|run| self.wrap(run))
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.inner
            .launch_in(path, container)
            .map(|run| self.wrap(run))
    }
}

/// A recording remuxed after its stop when the policy says so.
struct Remuxed {
    inner: Box<dyn LaunchedRecording>,
    service: Arc<RemuxService>,
    policy: RemuxPolicy,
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
            service,
            policy,
            #[cfg(test)]
            threads,
        } = *self;
        let file = inner.stop()?;
        let policy = policy();
        if policy == AutoRemux::Off {
            return Ok(file);
        }
        if !file.complete {
            info!("the recording did not finish cleanly: it is not remuxed");
            return Ok(file);
        }
        let source = file.path.clone();
        let spawned = std::thread::Builder::new()
            .name(REMUX_THREAD.into())
            .spawn(move || {
                // Nothing cancels it: the app waits for no remux at exit.
                let (_canceller, cancel) = cancellation_pair();
                match service.after_recording(policy, &source, &cancel) {
                    Ok(Some(remuxed)) => info!(bytes = remuxed.bytes, "recording remuxed"),
                    Ok(None) => {}
                    Err(error) => warn!(%error, "the recording was not remuxed"),
                }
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
            Err(error) => warn!(%error, "no thread to remux the recording"),
        }
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::sync::Mutex;
    use std::thread::JoinHandle;

    use openrecord_application::cancellation::CancellationToken;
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
        let inner = Arc::new(Launcher {
            complete,
            asked: Mutex::new(Vec::new()),
        });
        let remuxer = Arc::new(Fake::default());
        let space = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        })));
        let service = Arc::new(RemuxService::new(Arc::clone(&remuxer) as _, space));
        let (sender, threads) = mpsc::channel();
        let launcher =
            AutoRemuxLauncher::new(Arc::clone(&inner) as _, service, Arc::new(move || policy))
                .with_threads(sender);
        Rig {
            launcher,
            inner,
            remuxer,
            threads,
        }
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
        let thread = rig.threads.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(thread.thread().name(), Some(REMUX_THREAD));
        thread.join().unwrap();
        assert_eq!(
            *rig.remuxer.remuxed.lock().unwrap(),
            vec![(clip(), Container::Mp4)]
        );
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
}
