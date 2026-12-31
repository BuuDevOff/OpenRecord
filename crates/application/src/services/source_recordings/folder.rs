//! Where one recording of a source is written, and what its files are named
//! after.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use openrecord_domain::canvas::CanvasMode;
use openrecord_domain::naming::FileNameTemplate;

use crate::ports::recorder::{
    LocalTime, RecordedTracks, RecordingContainer, RecordingFolder, SceneOnAir,
};
use crate::ports::recordings_folder::FolderCheck;
use crate::ports::source_recordings::SourceRecording;

/// The folder of one recording of a source: its own when it has one, else
/// the folder of the main recordings.
pub struct SourceFolder {
    recording: SourceRecording,
    main: Arc<dyn RecordingFolder>,
    check: Arc<dyn FolderCheck>,
}

impl SourceFolder {
    /// The folder of `recording`, checked by `check` when it is its own, or
    /// `main`.
    #[must_use]
    pub fn new(
        recording: SourceRecording,
        main: Arc<dyn RecordingFolder>,
        check: Arc<dyn FolderCheck>,
    ) -> Self {
        Self {
            recording,
            main,
            check,
        }
    }
}

impl fmt::Debug for SourceFolder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // No path: a Debug print can end up in a log.
        f.debug_struct("SourceFolder").finish_non_exhaustive()
    }
}

impl RecordingFolder for SourceFolder {
    /// Never another folder than the one chosen: a drive that is not there
    /// is said.
    fn directory(&self) -> Result<PathBuf, String> {
        let Some(folder) = &self.recording.folder else {
            return self.main.directory();
        };
        self.check
            .prepare(folder)
            .map_err(|problem| problem.to_string())?;
        Ok(folder.clone())
    }

    fn local_time(&self) -> LocalTime {
        self.main.local_time()
    }

    fn file_name_template(&self) -> FileNameTemplate {
        self.recording.file_name.clone()
    }

    fn recording_container(&self) -> RecordingContainer {
        self.recording.container
    }

    fn recorded_tracks(&self) -> RecordedTracks {
        self.recording.tracks.clone()
    }
}

/// The scene on air for a file name, empty when there is none: a source is
/// recorded without one.
pub struct SceneOrNone(pub Arc<dyn SceneOnAir>);

impl fmt::Debug for SceneOrNone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SceneOrNone").finish_non_exhaustive()
    }
}

impl SceneOnAir for SceneOrNone {
    fn scene_on_air(&self) -> Option<String> {
        Some(self.0.scene_on_air().unwrap_or_default())
    }

    fn scene_on_air_on(&self, mode: CanvasMode) -> Option<String> {
        Some(self.0.scene_on_air_on(mode).unwrap_or_default())
    }
}
