//! What the Record control records with, and where the files go
//! (ADR-0027).
//!
//! - On Windows, [`launcher`] records the primary display: NVENC H.264 at
//!   1920×1080 when an NVIDIA GPU offers it, rav1e AV1 at 640×360
//!   otherwise, 30 fps, into a fragmented MP4 with its recovery journal
//!   next to it.
//! - Elsewhere it reports that recording is not available on this system
//!   yet.
//!
//! [`RecordingsFolder`] is the folder the composition root names (the
//! user's Videos folder, `Open Record` inside it) and the clock the files
//! are named after. Neither logs a path: the folder holds the account
//! name.

#[cfg(all(test, windows))]
mod live;
#[cfg(windows)]
mod plan;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(not(windows))]
use openrecord_application::ports::recorder::{LaunchError, LaunchedRecording};
use openrecord_application::ports::recorder::{
    LocalTime, Recorder, RecorderError, RecordingFolder, RecordingLauncher,
};

/// How often a stop at exit asks again while a start or stop is in flight.
const BUSY_RETRY: Duration = Duration::from_millis(50);

// Why there is no folder to record to. The recorder shows each after
// "Could not start recording: ", so each stays within 31 characters.

/// Why there is nowhere to record to.
pub const NO_FOLDER: &str = "There is no Videos folder.";
/// Why the folder could not be made.
const FOLDER_FAILED: &str = "The folder could not be made.";
/// Why the folder may not be made.
const FOLDER_DENIED: &str = "No permission for the folder.";

/// The launcher of this system.
#[cfg(windows)]
#[must_use]
pub fn launcher() -> Arc<dyn RecordingLauncher> {
    Arc::new(windows::WindowsLauncher::new(windows::EncoderChoice::Auto))
}

/// The launcher of this system.
#[cfg(not(windows))]
#[must_use]
pub fn launcher() -> Arc<dyn RecordingLauncher> {
    Arc::new(Unavailable)
}

/// Why nothing is recorded on this system.
#[cfg(not(windows))]
pub const NOT_ON_THIS_SYSTEM: &str = "Recording is not available on this system yet.";

/// Recording is wired on Windows only so far.
#[cfg(not(windows))]
#[derive(Debug)]
struct Unavailable;

#[cfg(not(windows))]
impl RecordingLauncher for Unavailable {
    fn setup(&self) -> Result<String, String> {
        Err(NOT_ON_THIS_SYSTEM.to_owned())
    }

    fn launch(&self, _path: &std::path::Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        Err(LaunchError::Failed(NOT_ON_THIS_SYSTEM.to_owned()))
    }
}

/// Stop the recording still running after the window closed, so its file
/// is finished rather than left for the recovery scanner. A start or stop
/// in flight is waited for, up to `wait`. Returns whether a recording was
/// stopped.
pub fn stop_on_exit(recorder: &dyn Recorder, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        match recorder.stop() {
            Ok(file) => {
                tracing::info!(
                    complete = file.complete,
                    frames = file.frames,
                    "the recording was stopped as the window closed"
                );
                return true;
            }
            Err(RecorderError::NotRecording | RecorderError::Unavailable(_)) => return false,
            Err(RecorderError::Busy) if Instant::now() < deadline => {
                std::thread::sleep(BUSY_RETRY);
            }
            Err(error) => {
                tracing::warn!(%error, "the recording could not be stopped as the window closed");
                return false;
            }
        }
    }
}

/// Where recordings go, and the local time they are named after.
#[derive(Debug, Clone)]
pub struct RecordingsFolder {
    directory: Option<PathBuf>,
}

impl RecordingsFolder {
    /// Recordings go to `directory`, created when a recording starts;
    /// `None` when the system names no folder for them.
    #[must_use]
    pub fn new(directory: Option<PathBuf>) -> Self {
        Self { directory }
    }

    /// The folder, without creating it: what the recovery scan reads.
    #[must_use]
    pub fn path(&self) -> Option<&std::path::Path> {
        self.directory.as_deref()
    }
}

impl RecordingFolder for RecordingsFolder {
    fn directory(&self) -> Result<PathBuf, String> {
        let directory = self.directory.clone().ok_or_else(|| NO_FOLDER.to_owned())?;
        std::fs::create_dir_all(&directory).map_err(|error| {
            tracing::warn!(kind = ?error.kind(), "the recordings folder could not be created");
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                FOLDER_DENIED.to_owned()
            } else {
                FOLDER_FAILED.to_owned()
            }
        })?;
        Ok(directory)
    }

    fn local_time(&self) -> LocalTime {
        openrecord_platform::clock::local_time()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use openrecord_application::ports::recorder::{RecordedFile, RecorderStatus};

    use super::*;

    /// A recorder whose stops answer in turn, then report busy.
    struct Scripted {
        answers: Mutex<Vec<Result<RecordedFile, RecorderError>>>,
        stops: AtomicUsize,
    }

    impl Scripted {
        fn new(mut answers: Vec<Result<RecordedFile, RecorderError>>) -> Self {
            answers.reverse();
            Self {
                answers: Mutex::new(answers),
                stops: AtomicUsize::new(0),
            }
        }
    }

    impl Recorder for Scripted {
        fn status(&self) -> RecorderStatus {
            RecorderStatus::Starting
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            Err(RecorderError::Busy)
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            self.stops.fetch_add(1, Ordering::SeqCst);
            self.answers
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Err(RecorderError::Busy))
        }
    }

    fn stopped() -> RecordedFile {
        RecordedFile {
            path: PathBuf::from("clip.mp4"),
            recorded: Duration::from_secs(1),
            bytes: 1,
            frames: 30,
            dropped: 0,
            complete: true,
        }
    }

    #[test]
    fn closing_the_window_waits_for_a_start_then_stops_the_recording() {
        let recorder = Scripted::new(vec![
            Err(RecorderError::Busy),
            Err(RecorderError::Busy),
            Ok(stopped()),
        ]);
        assert!(stop_on_exit(&recorder, Duration::from_secs(10)));
        assert_eq!(recorder.stops.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn closing_the_window_with_nothing_recording_returns_at_once() {
        for answer in [
            RecorderError::NotRecording,
            RecorderError::Unavailable("Not here.".into()),
            RecorderError::Failed("A recording thread failed.".into()),
        ] {
            let recorder = Scripted::new(vec![Err(answer)]);
            assert!(!stop_on_exit(&recorder, Duration::from_secs(10)));
            assert_eq!(recorder.stops.load(Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn closing_the_window_gives_up_on_a_start_that_never_ends() {
        let recorder = Scripted::new(Vec::new());
        let started = Instant::now();
        assert!(!stop_on_exit(&recorder, Duration::from_millis(120)));
        assert!(started.elapsed() >= Duration::from_millis(120));
        assert!(recorder.stops.load(Ordering::SeqCst) >= 2);
    }

    /// A folder under the system's temporary directory, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("openrecord-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_folder_is_created_when_asked_for() {
        let scratch = Scratch::new("recordings-folder");
        let nested = scratch.0.join("Videos").join("Open Record");
        let folder = RecordingsFolder::new(Some(nested.clone()));
        assert_eq!(folder.path(), Some(nested.as_path()));
        assert!(!nested.exists(), "naming the folder does not create it");
        assert_eq!(folder.directory(), Ok(nested.clone()));
        assert!(nested.is_dir());
        // Asking again finds it.
        assert_eq!(folder.directory(), Ok(nested));
    }

    #[test]
    fn no_videos_folder_means_no_recording() {
        assert_eq!(
            RecordingsFolder::new(None).directory(),
            Err(NO_FOLDER.to_owned())
        );
    }

    #[test]
    fn a_file_in_the_way_is_reported_without_its_path() {
        let scratch = Scratch::new("recordings-blocked");
        std::fs::create_dir_all(&scratch.0).unwrap();
        let blocker = scratch.0.join("Open Record");
        std::fs::write(&blocker, b"not a folder").unwrap();
        let error = RecordingsFolder::new(Some(blocker))
            .directory()
            .unwrap_err();
        assert!(error == FOLDER_FAILED || error == FOLDER_DENIED, "{error}");
        assert!(!error.contains("openrecord-"), "{error}");
    }

    /// On Windows the setup probes the GPU; the live test covers it.
    #[cfg(not(windows))]
    #[test]
    fn elsewhere_the_launcher_says_recording_is_not_available() {
        let launcher = launcher();
        assert_eq!(launcher.setup(), Err(NOT_ON_THIS_SYSTEM.to_owned()));
        assert!(matches!(
            launcher.launch(std::path::Path::new("clip.mp4")),
            Err(LaunchError::Failed(reason)) if reason == NOT_ON_THIS_SYSTEM
        ));
    }
}
