//! What the Record control records with, and where the files go
//! (ADR-0027, ADR-0074).
//!
//! - On Windows, [`launcher`] records the primary display: NVENC H.264 at
//!   1920×1080 when an NVIDIA GPU offers it, rav1e AV1 at 640×360
//!   otherwise, 30 fps, with the tracks the audio routing records in AAC
//!   next to it, into a fragmented MP4 with its recovery journal next to
//!   it. Without sound, the recording still starts and says why.
//! - Elsewhere it reports that recording is not available on this system
//!   yet.
//!
//! [`recordings_folder`] builds the one recordings folder the recorder,
//! the Recording page of Settings and the startup recovery scanner share
//! (the rule is the application's `RecordingsFolderService`). Nothing here
//! logs a path: the folder holds the account name.

#[cfg(windows)]
mod launch;
#[cfg(all(test, windows))]
mod live;
#[cfg(windows)]
mod plan;
#[cfg(all(test, windows))]
mod sound_tests;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::preferences::PreferencesStore;
#[cfg(not(windows))]
use openrecord_application::ports::recorder::{LaunchError, LaunchedRecording};
use openrecord_application::ports::recorder::{Recorder, RecorderError, RecordingLauncher};
use openrecord_application::ports::recordings_folder::RecordingsFolderSettings;
use openrecord_application::services::recordings_folder::RecordingsFolderService;
use openrecord_media_core::MediaClock;
use openrecord_storage::FsFolderCheck;

/// How often a stop at exit asks again while a start or stop is in flight.
const BUSY_RETRY: Duration = Duration::from_millis(50);

/// Debug builds: the folder recordings go to instead of the one chosen in
/// Settings and the Videos folder (ADR-0027), for development runs that
/// must not write there. Release builds ignore it.
pub const RECORDINGS_DIR_VARIABLE: &str = "OPENRECORD_RECORDINGS_DIR";

/// The recordings folder: in debug builds the folder
/// [`RECORDINGS_DIR_VARIABLE`] names when it is set and not empty, else
/// the folder chosen in Settings (kept in `preferences`), else `Open
/// Record` in the user's Videos folder. Folders are made and checked when
/// a recording starts or a folder is chosen, never here.
///
/// The composition root builds it once and hands the same instance to the
/// recorder, the Recording page and the startup recovery scanner, which
/// reads [`RecordingsFolderService::current`]: all three follow the same
/// rule and the same choice.
#[must_use]
pub fn recordings_folder(preferences: Arc<dyn PreferencesStore>) -> Arc<RecordingsFolderService> {
    let override_dir = cfg!(debug_assertions)
        .then(|| std::env::var_os(RECORDINGS_DIR_VARIABLE))
        .flatten()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from);
    folder_service(
        preferences,
        openrecord_storage::paths::recordings_dir(),
        override_dir,
    )
}

/// [`recordings_folder`] with the default and the override passed in.
fn folder_service(
    preferences: Arc<dyn PreferencesStore>,
    default: Option<PathBuf>,
    override_dir: Option<PathBuf>,
) -> Arc<RecordingsFolderService> {
    let mut service = RecordingsFolderService::new(
        preferences,
        Arc::new(FsFolderCheck),
        default,
        openrecord_platform::clock::local_time,
    );
    if let Some(dir) = override_dir {
        tracing::warn!("{RECORDINGS_DIR_VARIABLE} is set: recordings go to the folder it names");
        service = service.with_override(dir);
    }
    match service.state() {
        Ok(state) if state.folder.is_none() => {
            tracing::warn!(
                "no folder chosen and no Videos folder: the Record control cannot record"
            );
        }
        Ok(state) => tracing::info!(folder = state.source.log_name(), "recordings folder"),
        Err(error) => tracing::warn!(%error, "the recordings folder setting could not be read"),
    }
    Arc::new(service)
}

/// The launcher of this system: the picture stamped on `clock`, with the
/// audio of `sound`, whose engine runs on the same clock.
#[cfg(windows)]
#[must_use]
pub fn launcher(
    clock: Arc<dyn MediaClock>,
    sound: Arc<crate::sound::AppAudio>,
) -> Arc<dyn RecordingLauncher> {
    Arc::new(launch::AvLauncher::new(
        windows::WgcVideo::new(windows::EncoderChoice::Auto),
        Some(sound),
        clock,
    ))
}

/// The launcher of this system.
#[cfg(not(windows))]
#[must_use]
pub fn launcher(
    _clock: Arc<dyn MediaClock>,
    _sound: Arc<crate::sound::AppAudio>,
) -> Arc<dyn RecordingLauncher> {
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use openrecord_application::in_memory::InMemoryPreferencesStore;
    use openrecord_application::ports::recorder::{RecordedFile, RecorderStatus, RecordingFolder};
    use openrecord_application::ports::recordings_folder::{FolderProblem, FolderSource};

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

    fn preferences() -> Arc<InMemoryPreferencesStore> {
        Arc::new(InMemoryPreferencesStore::default())
    }

    #[test]
    fn the_default_folder_is_made_when_a_recording_starts() {
        let scratch = Scratch::new("recordings-folder");
        let nested = scratch.0.join("Videos").join("Open Record");
        let folder = folder_service(preferences(), Some(nested.clone()), None);
        assert_eq!(folder.current(), Some(nested.clone()));
        assert!(!nested.exists(), "naming the folder does not create it");
        assert_eq!(folder.directory(), Ok(nested.clone()));
        assert!(nested.is_dir());
        // Asking again finds it, and the write check left nothing.
        assert_eq!(folder.directory(), Ok(nested.clone()));
        assert_eq!(std::fs::read_dir(&nested).unwrap().count(), 0);
    }

    #[test]
    fn a_folder_chosen_in_settings_wins_over_the_default() {
        let scratch = Scratch::new("recordings-chosen");
        let default = scratch.0.join("Videos").join("Open Record");
        let chosen = scratch.0.join("Chosen");
        let preferences = preferences();
        let folder = folder_service(preferences.clone(), Some(default.clone()), None);
        let state = folder.choose(&chosen).unwrap();
        assert_eq!(state.source, FolderSource::Chosen);
        assert_eq!(
            preferences.recordings_folder().unwrap(),
            Some(chosen.clone())
        );
        assert_eq!(folder.directory(), Ok(chosen.clone()));
        assert_eq!(folder.current(), Some(chosen));
        assert!(!default.exists(), "the default was made");
    }

    #[test]
    fn the_debug_override_wins_over_a_chosen_folder() {
        let scratch = Scratch::new("recordings-override");
        let debug = scratch.0.join("Debug");
        let preferences = preferences();
        preferences
            .save_recordings_folder(Some(&scratch.0.join("Chosen")))
            .unwrap();
        let folder = folder_service(preferences, None, Some(debug.clone()));
        assert_eq!(folder.state().unwrap().source, FolderSource::Override);
        assert_eq!(folder.directory(), Ok(debug));
    }

    #[test]
    fn no_videos_folder_means_no_recording() {
        assert_eq!(
            folder_service(preferences(), None, None).directory(),
            Err(FolderProblem::NoFolder.to_string())
        );
    }

    #[test]
    fn a_file_in_the_way_is_reported_without_its_path() {
        let scratch = Scratch::new("recordings-blocked");
        std::fs::create_dir_all(&scratch.0).unwrap();
        let blocker = scratch.0.join("Open Record");
        std::fs::write(&blocker, b"not a folder").unwrap();
        let error = folder_service(preferences(), Some(blocker), None)
            .directory()
            .unwrap_err();
        assert_eq!(error, FolderProblem::NotAFolder.to_string());
        assert!(!error.contains("openrecord-"), "{error}");
    }

    /// On Windows the setup probes the GPU; the live test covers it.
    #[cfg(not(windows))]
    #[test]
    fn elsewhere_the_launcher_says_recording_is_not_available() {
        use crate::sound::{AppAudio, AudioEncoders, NoSound};
        let launcher = launcher(
            Arc::new(openrecord_media_core::SystemMediaClock::new()),
            Arc::new(AppAudio::unavailable(
                NoSound::NoDevices,
                AudioEncoders::platform(),
            )),
        );
        assert_eq!(launcher.setup(), Err(NOT_ON_THIS_SYSTEM.to_owned()));
        assert!(matches!(
            launcher.launch(std::path::Path::new("clip.mp4")),
            Err(LaunchError::Failed(reason)) if reason == NOT_ON_THIS_SYSTEM
        ));
    }
}
