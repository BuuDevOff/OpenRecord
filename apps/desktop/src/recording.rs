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

#[cfg(not(windows))]
use openrecord_application::ports::recorder::{LaunchError, LaunchedRecording};
use openrecord_application::ports::recorder::{LocalTime, RecordingFolder, RecordingLauncher};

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
    use super::*;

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
