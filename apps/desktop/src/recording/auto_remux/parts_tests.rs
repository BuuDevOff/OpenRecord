//! The later parts of a split recording reach the automatic remux: only
//! the parts the recording created, in order, after its first file, on
//! files in a temporary folder and a remuxer that remembers what it was
//! asked.

use std::fs;
use std::sync::mpsc;
use std::time::Duration;

use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingContainer, RecordingLauncher,
};
use openrecord_application::ports::remux::{RemuxPlan, Remuxed, Remuxer};
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::recording::SplitLimits;
use openrecord_application::stand_ins::InMemoryVolumeSpace;

use super::super::AutoRemuxLauncher;
use super::*;

/// An empty folder of its own under the system's temporary folder.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "openrecord-remux-parts-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a temporary folder");
    dir
}

/// A remuxer that remembers what it was asked, and fails the files
/// whose name holds `fails`.
#[derive(Default)]
struct Fake {
    asked: Mutex<Vec<PathBuf>>,
    fails: Option<&'static str>,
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

    fn remux(&self, plan: &RemuxPlan, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
        if cancel.is_cancelled() {
            return Err(RemuxError::Cancelled);
        }
        self.asked.lock().unwrap().push(plan.source.clone());
        let name = plan.source.file_name().unwrap().to_string_lossy();
        if self.fails.is_some_and(|fails| name.contains(fails)) {
            return Err(RemuxError::Unreadable);
        }
        Ok(Remuxed {
            source: plan.source.clone(),
            output: plan.source.with_extension("remuxed.mp4"),
            bytes: plan.output_len,
        })
    }
}

fn service(remuxer: Arc<Fake>) -> RemuxService {
    let space = Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available: 1 << 40,
        total: 1 << 41,
    })));
    RemuxService::new(remuxer, space)
}

fn split(told: &Arc<Mutex<Vec<PathBuf>>>) -> SplitRequest {
    let told = Arc::clone(told);
    SplitRequest {
        limits: SplitLimits {
            max_bytes: None,
            max_duration: Some(Duration::from_secs(600)),
        },
        before_part: Some(Arc::new(move |part: &Path| {
            told.lock().unwrap().push(part.to_owned());
        })),
    }
}

#[test]
fn the_hook_given_hears_every_name_and_only_names_this_recording_created_are_kept() {
    let dir = folder("watch");
    let taken = dir.join("clip part 002.mp4");
    fs::write(&taken, b"another file").unwrap();
    let told = Arc::new(Mutex::new(Vec::new()));
    let parts = Parts::default();
    let watched = parts.watch(split(&told));
    let hook = watched.before_part.expect("a hook");
    // The recording tries 002, finds it taken, makes 003; it names 004
    // but stops before creating it.
    for name in [
        "clip part 002.mp4",
        "clip part 003.mp4",
        "clip part 004.mp4",
    ] {
        let part = dir.join(name);
        hook(&part);
        if name.contains("003") {
            fs::write(&part, b"part").unwrap();
        }
    }
    assert_eq!(told.lock().unwrap().len(), 3, "the given hook hears each");
    assert_eq!(parts.created(), [dir.join("clip part 003.mp4")]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn each_file_is_converted_in_order_and_a_failure_does_not_stop_the_next() {
    let dir = folder("each");
    let files: Vec<PathBuf> = ["clip.mkv", "clip part 002.mkv", "clip part 003.mkv"]
        .iter()
        .map(|name| dir.join(name))
        .collect();
    let (_canceller, cancel) = cancellation_pair();
    let policy = AutoRemux::To(Container::Mp4);

    let fake = Arc::new(Fake::default());
    let outcome = remux_each(&service(Arc::clone(&fake)), policy, &files, &cancel);
    assert_eq!(outcome, Outcome::Written);
    assert_eq!(*fake.asked.lock().unwrap(), files);

    let fake = Arc::new(Fake {
        fails: Some("002"),
        ..Fake::default()
    });
    let outcome = remux_each(&service(Arc::clone(&fake)), policy, &files, &cancel);
    assert_eq!(outcome, Outcome::Failed);
    assert_eq!(*fake.asked.lock().unwrap(), files, "003 is still converted");

    let fake = Arc::new(Fake::default());
    let outcome = remux_each(&service(Arc::clone(&fake)), AutoRemux::Off, &files, &cancel);
    assert_eq!(outcome, Outcome::Nothing);
    assert!(fake.asked.lock().unwrap().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_cancelled_remux_converts_no_further_part() {
    let dir = std::env::temp_dir();
    let files = [dir.join("clip.mkv"), dir.join("clip part 002.mkv")];
    let (canceller, cancel) = cancellation_pair();
    canceller.cancel();
    let fake = Arc::new(Fake::default());
    let outcome = remux_each(
        &service(Arc::clone(&fake)),
        AutoRemux::To(Container::Mp4),
        &files,
        &cancel,
    );
    assert_eq!(outcome, Outcome::Nothing);
    assert!(fake.asked.lock().unwrap().is_empty());
}

/// A launcher that writes its first file, then a part 002 another file
/// already has, then its own part 003, telling the split's hook of each.
struct Splitting;

impl RecordingLauncher for Splitting {
    fn setup(&self) -> Result<String, String> {
        Ok("fake".into())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::Matroska)
    }

    fn launch_in(
        &self,
        path: &Path,
        _container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        fs::write(path, b"part 1").unwrap();
        Ok(Box::new(Run(path.to_owned())))
    }

    fn splits(&self) -> bool {
        true
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let run = self.launch_in(path, container)?;
        let hook = split.before_part.expect("a hook");
        for name in ["clip part 002.mkv", "clip part 003.mkv"] {
            let part = path.with_file_name(name);
            hook(&part);
            if !part.exists() {
                fs::write(&part, b"part").unwrap();
            }
        }
        Ok(run)
    }
}

struct Run(PathBuf);

impl LaunchedRecording for Run {
    fn recorded(&self) -> Duration {
        Duration::from_secs(2)
    }

    fn ended(&self) -> Option<String> {
        None
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        Ok(RecordedFile {
            path: self.0,
            recorded: Duration::from_secs(2),
            bytes: 6,
            frames: 60,
            dropped: 0,
            complete: true,
        })
    }
}

#[test]
fn a_split_recording_has_its_first_file_then_its_own_parts_remuxed() {
    let dir = folder("launcher");
    fs::write(dir.join("clip part 002.mkv"), b"another file").unwrap();
    let fake = Arc::new(Fake::default());
    let (threads, handles) = mpsc::channel();
    let launcher = AutoRemuxLauncher::new(
        Arc::new(Splitting),
        Arc::new(service(Arc::clone(&fake))),
        Arc::new(|| AutoRemux::To(Container::Mp4)),
    )
    .with_threads(threads);
    let remuxed = Arc::new(Mutex::new(0_u32));
    launcher.jobs().when_remuxed({
        let remuxed = Arc::clone(&remuxed);
        Arc::new(move || *remuxed.lock().unwrap() += 1)
    });
    let told = Arc::new(Mutex::new(Vec::new()));
    let first = dir.join("clip.mkv");
    let run = launcher
        .launch_split(&first, RecordingContainer::Matroska, split(&told))
        .expect("the recording starts");
    assert_eq!(
        told.lock().unwrap().len(),
        2,
        "the recovery's hook hears both"
    );
    assert_eq!(run.stop().expect("it stops").path, first);
    handles
        .recv_timeout(Duration::from_secs(30))
        .expect("a remux thread")
        .join()
        .unwrap();
    assert_eq!(
        *fake.asked.lock().unwrap(),
        [first, dir.join("clip part 003.mkv")],
        "the file of another is left alone"
    );
    assert_eq!(*remuxed.lock().unwrap(), 1, "one notice for the recording");
    let _ = fs::remove_dir_all(&dir);
}
