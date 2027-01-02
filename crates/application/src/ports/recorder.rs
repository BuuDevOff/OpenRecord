//! Recorder ports: what the Record control of the desktop application
//! drives, and what the composition root provides to it (ADR-0027).
//!
//! The UI sees [`Recorder`]: a status it can show and two blocking calls,
//! start and stop, that it runs on the background executor. Behind it,
//! [`crate::services::recorder::RecorderService`] keeps the lifecycle and
//! names the files; the composition root supplies a [`RecordingLauncher`]
//! (which source, encoder and container this build records with) and a
//! [`RecordingFolder`] (where files go and what time it is there).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::canvas::CanvasMode;
use openrecord_domain::naming::FileNameTemplate;
use thiserror::Error;

use crate::services::recording::SplitLimits;

mod codec;
mod container;
mod selection;

pub use codec::RecordingCodec;
pub use container::{NotCrashSafe, RecordingContainer};
pub use selection::{
    check_tracks, default_canvases, kept_codecs, recorded_canvases, RecordedCanvas,
    RecordedCanvases, RecordedTracks, RecordingSelection, SelectionProblem,
};

/// What a launcher says of an encoder that did not open. Short: it is shown
/// in the status line, behind what could not start.
pub const ENCODER_NOT_STARTED: &str = "The encoder could not start.";

/// What one recording left on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedFile {
    /// The recording.
    pub path: PathBuf,
    /// Time recorded, on the media clock.
    pub recorded: Duration,
    /// Bytes written to the file.
    pub bytes: u64,
    /// Video frames written.
    pub frames: u64,
    /// Frames the source delivered that the pipeline could not take.
    pub dropped: u64,
    /// Whether the pipeline finished cleanly. When it did not, the file
    /// holds the fragments written before the failure, and its journal lets
    /// the recovery scanner repair it (ADR-0025).
    pub complete: bool,
}

/// What the Record control can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecorderStatus {
    /// Nothing can be recorded in this build or on this computer.
    Unavailable {
        /// Why, in one sentence for the user.
        reason: String,
    },
    /// Ready to start.
    Ready {
        /// What a recording will capture, in one sentence for the user.
        setup: String,
        /// The last recording of this session.
        last: Option<RecordedFile>,
        /// Why the last start or stop failed, until the next one.
        problem: Option<String>,
    },
    /// Opening the source, the encoder and the file.
    Starting,
    /// Recording.
    Recording {
        /// The file being written.
        path: PathBuf,
        /// Time recorded so far, pauses excluded.
        recorded: Duration,
        /// What the user should know about this recording, in one
        /// sentence shown in place of the file name, such as why it
        /// records no sound (ADR-0074). `None` when nothing is notable.
        note: Option<String>,
        /// Paused: nothing is written until it resumes (TASK.md 8.1b).
        paused: bool,
    },
    /// Draining the pipeline and closing the file.
    Stopping {
        /// The file being closed.
        path: PathBuf,
    },
}

impl RecorderStatus {
    /// Whether a recording starts or runs, paused included. Not one that
    /// closes its file: nothing more is recorded then.
    #[must_use]
    pub const fn is_on_air(&self) -> bool {
        matches!(self, Self::Starting | Self::Recording { .. })
    }
}

/// Errors of [`Recorder`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecorderError {
    /// Nothing can be recorded here.
    #[error("{0}")]
    Unavailable(String),
    /// A start or stop is already in progress, or a recording runs.
    #[error("a recording is already starting, running or stopping")]
    Busy,
    /// There is no scene to record (ADR-0411).
    #[error("Add a scene first.")]
    NoScene,
    /// Stop was asked while nothing was recording.
    #[error("nothing is being recorded")]
    NotRecording,
    /// The recordings folder cannot take the recording, for the reason
    /// given in one sentence; nothing was written. Another folder can be
    /// chosen in Settings.
    #[error("{0}")]
    Folder(String),
    /// The recording could not be started, or ended with an error.
    #[error("{0}")]
    Failed(String),
}

/// The Record control's port.
///
/// `start` and `stop` block (opening the encoder, draining the pipeline),
/// so callers on a UI thread run them on a background executor.
pub trait Recorder: Send + Sync {
    /// The current status. Cheap enough to poll a few times a second.
    fn status(&self) -> RecorderStatus;

    /// Start recording into a new file. Returns its path.
    fn start(&self) -> Result<PathBuf, RecorderError>;

    /// Stop the recording and close its file.
    fn stop(&self) -> Result<RecordedFile, RecorderError>;

    /// Pause the recording: nothing is written until [`Self::resume`],
    /// and the file plays on from there without a gap. Quick: it does
    /// not wait for the pipeline. Refused by default.
    ///
    /// # Errors
    ///
    /// [`RecorderError::NotRecording`] when nothing records;
    /// [`RecorderError::Failed`] when this recording cannot pause.
    fn pause(&self) -> Result<(), RecorderError> {
        Err(RecorderError::NotRecording)
    }

    /// Resume a paused recording. Refused by default.
    ///
    /// # Errors
    ///
    /// As [`Self::pause`].
    fn resume(&self) -> Result<(), RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// Why a launch failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LaunchError {
    /// The file already exists; nothing was written.
    #[error("the file already exists")]
    FileExists,
    /// Anything else, in one sentence for the user. Whatever the launch
    /// created is removed.
    #[error("{0}")]
    Failed(String),
}

/// A recording the launcher started.
pub trait LaunchedRecording: Send {
    /// Time recorded so far.
    fn recorded(&self) -> Duration;

    /// What the user should know about this recording, in one sentence,
    /// such as why it records no sound (ADR-0074); shown while it runs.
    /// `None` by default.
    fn note(&self) -> Option<String> {
        None
    }

    /// Whether it is paused. `false` by default.
    fn is_paused(&self) -> bool {
        false
    }

    /// Pause it (TASK.md 8.1b).
    ///
    /// # Errors
    ///
    /// A sentence for the user when it cannot pause; by default, that
    /// this recording cannot.
    fn pause(&mut self) -> Result<(), String> {
        Err(CANNOT_PAUSE.to_owned())
    }

    /// Resume it.
    ///
    /// # Errors
    ///
    /// A sentence for the user when it cannot resume.
    fn resume(&mut self) -> Result<(), String> {
        Err(CANNOT_PAUSE.to_owned())
    }

    /// Why it ended on its own, in one sentence for the user, once it
    /// has: its file could not be written, or its capture or encoder
    /// failed (TASK.md 7.7). The recorder then stops it at once, keeps
    /// the file and shows the sentence. Read with the status, so quick,
    /// and never waiting on a lock held while a pipeline opens. `None`
    /// while it runs, and by default.
    fn ended(&self) -> Option<String> {
        None
    }

    /// Stop it, drain the pipeline and close the file.
    ///
    /// # Errors
    ///
    /// A sentence for the user when the pipeline could not be stopped.
    fn stop(self: Box<Self>) -> Result<RecordedFile, String>;
}

/// Why a recording that cannot pause did not.
pub const CANNOT_PAUSE: &str = "This recording cannot be paused.";

/// What a build records with: the source, the encoder and the container,
/// chosen by the composition root.
pub trait RecordingLauncher: Send + Sync {
    /// What a recording started now captures, or why nothing can be
    /// recorded. The first call may probe the hardware; the later ones are
    /// asked with each status, so they only read what is known.
    ///
    /// # Errors
    ///
    /// Why nothing can be recorded, in one sentence for the user.
    fn setup(&self) -> Result<String, String>;

    /// Start a recording written to `path`, a new file, with its recovery
    /// journal next to it. Blocks while the capture and the encoder open.
    ///
    /// # Errors
    ///
    /// [`LaunchError::FileExists`] when `path` exists; otherwise
    /// [`LaunchError::Failed`].
    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError>;

    /// Start a recording written to `path` in `container` (ADR-0123).
    /// `path` ends in the container's extension. By default a launcher
    /// writes fragmented MP4 only: it launches that and refuses the others
    /// with [`ONLY_FRAGMENTED_MP4`], so that no file is ever written in a
    /// container other than its extension says.
    ///
    /// # Errors
    ///
    /// As [`Self::launch`]; [`LaunchError::Failed`] when the launcher does
    /// not write `container` or the container does not take the codecs.
    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        match container {
            RecordingContainer::FragmentedMp4 => self.launch(path),
            RecordingContainer::ClassicMp4
            | RecordingContainer::Mov
            | RecordingContainer::Matroska
            | RecordingContainer::WebM => Err(LaunchError::Failed(ONLY_FRAGMENTED_MP4.to_owned())),
        }
    }

    /// Whether [`Self::launch_split`] splits a recording into several
    /// files (ADR-0176). A launcher that does not records one file.
    fn splits(&self) -> bool {
        false
    }

    /// [`Self::launch_in`] into consecutive files: `path` is the first,
    /// and once a file reaches one of `split.limits` the recording goes on
    /// at the next video keyframe in a new file next to it, named after it
    /// with a part number, never over an existing file;
    /// `split.before_part` is told of each such name before the file is
    /// created. By default, for a launcher that does not
    /// [split](Self::splits), one file.
    ///
    /// # Errors
    ///
    /// As [`Self::launch_in`].
    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let _ = split;
        self.launch_in(path, container)
    }

    /// Start a recording of `choice` (TASK.md 8.1f, ADR-0191): one
    /// canvas and the audio tracks chosen, into `path` in `container`,
    /// split by `split` when it is `Some`. The recorder calls it once per
    /// canvas recorded, so recording both canvases makes two files from
    /// one start.
    ///
    /// By default a launcher records its own picture, the PC canvas, with
    /// every track: it launches [`Self::launch_split`] or
    /// [`Self::launch_in`] for a choice of the PC canvas (or none) and
    /// every track, and refuses any other choice with [`ONLY_PC_CANVAS`]
    /// or [`EVERY_TRACK_ONLY`], so that no file ever holds a canvas or a
    /// track that was not chosen. A wrapper of a launcher forwards it.
    ///
    /// # Errors
    ///
    /// As [`Self::launch_in`]; [`LaunchError::Failed`] for a choice this
    /// launcher cannot record.
    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if !choice.is_own_picture() {
            return Err(LaunchError::Failed(ONLY_PC_CANVAS.to_owned()));
        }
        if !choice.tracks.is_all() {
            return Err(LaunchError::Failed(EVERY_TRACK_ONLY.to_owned()));
        }
        match split {
            Some(split) => self.launch_split(path, container, split),
            None => self.launch_in(path, container),
        }
    }
}

/// Why a launcher that records its own picture refused another canvas.
/// Shown after "Could not start recording: ".
pub const ONLY_PC_CANVAS: &str = "This encoder records the PC canvas only.";

/// Why a launcher that records every track refused a choice of tracks.
/// Shown after "Could not start recording: ".
pub const EVERY_TRACK_ONLY: &str =
    "This build records every audio track; choose All tracks on the Recording page.";

/// What one file of a recording records (TASK.md 8.1f, ADR-0191).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecordingChoice {
    /// The canvas, or `None` for the launcher's own picture when nothing
    /// names a canvas.
    pub canvas: Option<RecordedCanvas>,
    /// The audio tracks that go into the file.
    pub tracks: RecordedTracks,
}

impl RecordingChoice {
    /// Whether it records the picture a launcher always recorded: no
    /// canvas named, or the PC canvas.
    #[must_use]
    pub fn is_own_picture(&self) -> bool {
        self.canvas
            .as_ref()
            .is_none_or(|canvas| canvas.mode == CanvasMode::Pc)
    }
}

/// The scene on air, whose name `{scene}` puts in a recording's file
/// names (TASK.md 8.1f). Asked once per file at each start.
pub trait SceneOnAir: Send + Sync {
    /// The name of the scene on air, or `None` when there is none.
    fn scene_on_air(&self) -> Option<String>;

    /// The name of the scene on air on the canvas of `mode`, which its
    /// file is named after: the two canvases may show different scenes
    /// (ADR-0194). The scene on air when they cannot.
    fn scene_on_air_on(&self, _mode: CanvasMode) -> Option<String> {
        self.scene_on_air()
    }
}

/// Told of each later file of a split recording (ADR-0176), with its
/// path, before the file is created, on the recording's mux thread: the
/// recovery scan then leaves it alone while it is written. A name tried
/// and found taken is told too.
pub type BeforePart = Arc<dyn Fn(&Path) + Send + Sync>;

/// How a launched recording is split into files (ADR-0176).
#[derive(Clone)]
pub struct SplitRequest {
    /// When the recording moves on to its next file.
    pub limits: SplitLimits,
    /// Told of each later file before it is created; a wrapper of a
    /// launcher may chain its own before the one it was given.
    pub before_part: Option<BeforePart>,
}

impl SplitRequest {
    /// Split by `limits`, telling no one of the parts.
    #[must_use]
    pub fn new(limits: SplitLimits) -> Self {
        Self {
            limits,
            before_part: None,
        }
    }
}

impl std::fmt::Debug for SplitRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplitRequest")
            .field("limits", &self.limits)
            .field("before_part", &self.before_part.is_some())
            .finish()
    }
}

/// Why a launcher that writes fragmented MP4 only refused another
/// container. Shown after "Could not start recording: ".
pub const ONLY_FRAGMENTED_MP4: &str = "This encoder records MP4 only.";

/// A local date and time, to the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    /// Year, such as 2026.
    pub year: i16,
    /// Month, 1 to 12.
    pub month: u8,
    /// Day of the month, 1 to 31.
    pub day: u8,
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
    /// Second, 0 to 59.
    pub second: u8,
}

/// Where recordings are written.
pub trait RecordingFolder: Send + Sync {
    /// The directory for new recordings, created if it is missing and
    /// checked for writing. Asked at every start.
    ///
    /// # Errors
    ///
    /// Why there is no usable directory, in one sentence for the user.
    fn directory(&self) -> Result<PathBuf, String>;

    /// The local date and time, for file names.
    fn local_time(&self) -> LocalTime;

    /// The pattern the next recording is named with. Asked once per
    /// start; the default names files as recordings always were.
    fn file_name_template(&self) -> FileNameTemplate {
        FileNameTemplate::default()
    }

    /// The container the next recording is written in (ADR-0123). Asked
    /// once per start; the default is fragmented MP4, as recordings always
    /// were.
    fn recording_container(&self) -> RecordingContainer {
        RecordingContainer::default()
    }

    /// When the next recording moves on to a new file (ADR-0176), or
    /// `None` when it is not split. Asked once per start; the default
    /// does not split, as recordings always were.
    fn split_limits(&self) -> Option<SplitLimits> {
        None
    }

    /// The canvases the next recording records, one file each, in file
    /// order (TASK.md 8.1f, ADR-0191). Asked once per start. Empty, the
    /// default, records the launcher's own picture with no canvas name,
    /// as recordings always were.
    ///
    /// # Errors
    ///
    /// Why the chosen canvases cannot be recorded, in one sentence for
    /// the user; nothing starts.
    fn recorded_canvases(&self) -> Result<Vec<RecordedCanvas>, String> {
        Ok(Vec::new())
    }

    /// The audio tracks the next recording's files hold. Asked once per
    /// start; the default is every track, as recordings always were.
    fn recorded_tracks(&self) -> RecordedTracks {
        RecordedTracks::All
    }
}
