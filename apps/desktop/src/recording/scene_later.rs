//! A recording started before the scene had a source records the primary
//! display to its end: its picture is chosen at the start. A new user
//! often presses Record first and adds a source after, sees it in the
//! preview, and would find out from the file alone that it is not there.
//! [`SceneLater`] says so under Record as soon as the scene holds a
//! source, with what to do.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingChoice, RecordingContainer,
    RecordingLauncher, SplitRequest,
};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_domain::studio::StudioCanvas;
use openrecord_ui::UiServices;

/// Under Record while the display is recorded and the scene has a source
/// since.
pub const SCENE_NOT_RECORDED: &str =
    "This recording shows the display, not the scene: stop and record again.";

/// Asks something of the app now. Quick: called with the recorder's lock
/// held.
pub type Asked = Arc<dyn Fn() -> bool + Send + Sync>;

/// Whether the scene Record composes holds a source now: the PC canvas's
/// Program of the studio of `services`, or the active scene without a
/// shared studio.
#[must_use]
pub fn scene_holds_a_source(services: &UiServices) -> Asked {
    let scenes = Arc::clone(&services.scenes.service);
    let followed = services
        .studio
        .shared(&scenes)
        .map(|studio| FollowedProgram::new(Arc::clone(studio), StudioCanvas::Pc));
    Arc::new(move || {
        let on_air = match &followed {
            Some(program) => program.scene(),
            None => scenes.active(),
        };
        let collection = followed
            .as_ref()
            .and_then(FollowedProgram::scenes)
            .unwrap_or_else(|| scenes.snapshot());
        on_air
            .and_then(|scene| collection.scene(scene))
            .is_some_and(|scene| !scene.items.is_empty())
    })
}

/// The recordings of a launcher, each saying when the scene got its first
/// source after its start.
pub struct SceneLater {
    inner: Arc<dyn RecordingLauncher>,
    holds: Asked,
    /// Whether the program runs already for a stream: a recording that
    /// joins it records the picture that one started with.
    streaming: Asked,
}

impl std::fmt::Debug for SceneLater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneLater").finish_non_exhaustive()
    }
}

impl SceneLater {
    /// The recordings of `inner`; `holds` says whether the scene holds a
    /// source, `streaming` whether the program streams.
    #[must_use]
    pub fn new(inner: Arc<dyn RecordingLauncher>, holds: Asked, streaming: Asked) -> Self {
        Self {
            inner,
            holds,
            streaming,
        }
    }

    /// Launch with `launch`, watching the scene when it is still empty.
    fn watching(
        &self,
        launch: impl FnOnce() -> Result<Box<dyn LaunchedRecording>, LaunchError>,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let empty = !(self.holds)() && !(self.streaming)();
        let run = launch()?;
        Ok(if empty {
            Box::new(OfTheDisplay {
                inner: run,
                holds: Arc::clone(&self.holds),
            })
        } else {
            run
        })
    }
}

impl RecordingLauncher for SceneLater {
    fn setup(&self) -> Result<String, String> {
        self.inner.setup()
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.watching(|| self.inner.launch(path))
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.watching(|| self.inner.launch_in(path, container))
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
        self.watching(|| self.inner.launch_split(path, container, split))
    }

    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        // Another canvas composes a scene of its own, and is not recorded
        // without one.
        if !choice.is_own_picture() {
            return self.inner.launch_selected(path, container, split, choice);
        }
        self.watching(|| self.inner.launch_selected(path, container, split, choice))
    }
}

/// A recording of the primary display, started with no source in the
/// scene.
struct OfTheDisplay {
    inner: Box<dyn LaunchedRecording>,
    holds: Asked,
}

impl LaunchedRecording for OfTheDisplay {
    fn recorded(&self) -> Duration {
        self.inner.recorded()
    }

    /// That the scene is not recorded matters more than what the
    /// recording says of its sound or its encoder.
    fn note(&self) -> Option<String> {
        if (self.holds)() {
            return Some(SCENE_NOT_RECORDED.to_owned());
        }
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
        self.inner.stop()
    }
}
