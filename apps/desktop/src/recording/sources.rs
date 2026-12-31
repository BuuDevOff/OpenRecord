//! What the recordings of sources run on (ADR-0465).
//!
//! Each start asks [`SourceOutputs`] for the encoder of its picture: the one
//! in use when another recording shows the same picture encoded the same way,
//! else one of its own, made beside the program. The recording holds it until
//! its file is finished. Its file, its journal, its container and its checks
//! are those of the main recording (`program_record`).
//!
//! The main recording's encoder is never shared: it can pause, and its rate
//! follows the stream that joins it.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::emergency_reserve::EmergencyReserve;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, Recorder, RecordingChoice, RecordingContainer,
    RecordingFolder, RecordingLauncher, SceneOnAir, SplitRequest,
};
use openrecord_application::ports::source_recordings::{SourceRecording, SourceRecordingStore};
use openrecord_application::ports::volume_space::VolumeSpaceProbe;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::services::source_recordings::{
    SceneOrNone, SharedEncoder, SharedEncoders, SourceFolder, SourceRecordings,
};
use openrecord_domain::source_recording::{SourceTarget, SourceVideo};
use openrecord_storage::FsFolderCheck;

use super::program_record::ProgramRecorder;
use super::system::SystemProgram;
use super::Program;
use crate::notices::StopNotices;
use crate::recovery::{track, OutputsInUse};

/// Why a source is not recorded while the scenes it is of are not open.
pub const OTHER_COLLECTION: &str = "Open the scene collection it was set up in.";

/// What two recordings must have alike to share an encoder: what they show,
/// in the same opened collection, how it is encoded, and whether they have
/// sound.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Picture {
    target: SourceTarget,
    opened: u64,
    video: SourceVideo,
    sound: bool,
}

/// The encoders of the recordings of sources, beside the program.
pub struct SourceOutputs {
    program: Arc<SystemProgram>,
    encoders: SharedEncoders<Picture, SystemProgram>,
}

impl std::fmt::Debug for SourceOutputs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceOutputs").finish_non_exhaustive()
    }
}

impl SourceOutputs {
    /// Encoders beside `program`. Nothing is probed nor opened here.
    pub(super) fn new(program: Arc<SystemProgram>) -> Arc<Self> {
        Arc::new(Self {
            program,
            encoders: SharedEncoders::default(),
        })
    }

    /// The encoder `recording` runs on, not started yet when it is new.
    fn encoder(
        &self,
        recording: &SourceRecording,
    ) -> Result<Arc<SharedEncoder<SystemProgram>>, String> {
        let mut opened = 0;
        if let Some(scenes) = self.program.scenes() {
            // Before the key, so that a switch in between is seen.
            opened = scenes.opened();
            let (key, _) = scenes.keyed_snapshot();
            let pinned = recording.target.is_of_a_collection();
            if pinned && recording.collection.is_some() && key != recording.collection {
                return Err(OTHER_COLLECTION.to_owned());
            }
        }
        let picture = Picture {
            target: recording.target,
            opened,
            video: recording.video,
            sound: !recording.is_silent(),
        };
        self.encoders.get(picture, || {
            let (target, video) = (picture.target, picture.video);
            let launcher = Arc::new(self.program.picturing(target, video, picture.sound)?);
            let muxing = Arc::new(super::stamp::stamped_muxer());
            let outputs = ProgramOutputs::new(Arc::clone(&launcher) as _, muxing);
            Ok(SharedEncoder {
                launcher,
                outputs: Arc::new(outputs),
            })
        })
    }
}

/// Starts the files of one recording of a source.
pub(super) struct SourceLauncher {
    outputs: Arc<SourceOutputs>,
    recording: SourceRecording,
    /// The space watch's valve (ADR-0084).
    valve: SpaceValve,
}

impl SourceLauncher {
    pub(super) fn new(
        outputs: Arc<SourceOutputs>,
        recording: SourceRecording,
        valve: SpaceValve,
    ) -> Self {
        Self {
            outputs,
            recording,
            valve,
        }
    }
}

impl RecordingLauncher for SourceLauncher {
    /// Read with each status, so it probes nothing: a start says what is
    /// missing.
    fn setup(&self) -> Result<String, String> {
        Ok(String::new())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let container = RecordingContainer::FragmentedMp4;
        self.launch_selected(path, container, None, &RecordingChoice::default())
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_selected(path, container, None, &RecordingChoice::default())
    }

    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let encoder = self
            .outputs
            .encoder(&self.recording)
            .map_err(LaunchError::Failed)?;
        let outputs = Arc::clone(&encoder.outputs);
        let recorder = ProgramRecorder::new(
            Arc::clone(&encoder.launcher),
            Arc::clone(&outputs),
            Arc::new(NoOther),
        )
        .with_valve(self.valve.clone())
        .beside_others();
        let on = (Arc::clone(&encoder.launcher) as _, outputs);
        let run = recorder.launch_with(&on, path, container, split, &choice.tracks)?;
        Ok(Box::new(OnEncoder {
            run,
            _encoder: encoder,
        }))
    }
}

/// No launcher but the one beside the program.
struct NoOther;

impl RecordingLauncher for NoOther {
    fn setup(&self) -> Result<String, String> {
        Err(super::system::pictured::NOT_COMPOSED.to_owned())
    }

    fn launch(&self, _: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let reason = super::system::pictured::NOT_COMPOSED;
        Err(LaunchError::Failed(reason.to_owned()))
    }
}

/// A recording that holds its encoder for those that would share it, until
/// its file is finished.
struct OnEncoder {
    run: Box<dyn LaunchedRecording>,
    _encoder: Arc<SharedEncoder<SystemProgram>>,
}

impl LaunchedRecording for OnEncoder {
    fn recorded(&self) -> Duration {
        self.run.recorded()
    }

    fn note(&self) -> Option<String> {
        self.run.note()
    }

    fn ended(&self) -> Option<String> {
        self.run.ended()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        self.run.stop()
    }
}

/// What the recordings of sources are written with, besides the program.
pub struct SourceParts {
    /// Where the user's are kept.
    pub store: Arc<dyn SourceRecordingStore>,
    /// The folder of those that have none of their own.
    pub folder: Arc<dyn RecordingFolder>,
    /// The levels of free space and the reserve.
    pub preferences: Arc<dyn openrecord_application::ports::preferences::PreferencesStore>,
    /// What reads the free space of each folder, and what holds a reserve in
    /// it.
    pub disk: (Arc<dyn VolumeSpaceProbe>, Arc<dyn EmergencyReserve>),
    /// The files being written, which the recovery scan leaves alone.
    pub in_use: Arc<OutputsInUse>,
    /// The scene on air, for file names.
    pub scene: Arc<dyn SceneOnAir>,
    /// Told of each that stops without the user.
    pub stops: StopNotices,
}

/// The recordings of sources beside `program`. Each has a recorder of its
/// own, made at each start: its state, its file listed for the recovery, its
/// watch of the free space of its folder, with a reserve there, and its
/// notice when it ends on its own. Nothing is opened here.
#[must_use]
pub fn source_recordings(program: &Program, parts: SourceParts) -> Arc<SourceRecordings> {
    let SourceParts {
        store,
        folder,
        preferences,
        disk,
        in_use,
        scene,
        stops,
    } = parts;
    let outputs = SourceOutputs::new(Arc::clone(&program.system));
    let scene: Arc<dyn SceneOnAir> = Arc::new(SceneOrNone(scene));
    let make = move |recording: &SourceRecording| -> Arc<dyn Recorder> {
        let valve = SpaceValve::new();
        let launcher = SourceLauncher::new(Arc::clone(&outputs), recording.clone(), valve.clone());
        let launcher = super::finish::FinishingLauncher::new(Arc::new(launcher));
        let folder: Arc<dyn RecordingFolder> = Arc::new(SourceFolder::new(
            recording.clone(),
            Arc::clone(&folder),
            Arc::new(FsFolderCheck),
        ));
        let recorder =
            RecorderService::new(track(Arc::new(launcher), &in_use), Arc::clone(&folder))
                .with_scene(Arc::clone(&scene))
                .with_ended_hook(Arc::clone(&stops.ended));
        let (recorder, _) = super::watch_space_on(
            disk.clone(),
            Arc::new(recorder),
            folder,
            Arc::clone(&preferences),
            valve,
            Some(Arc::clone(&stops.low_space)),
        );
        recorder
    };
    SourceRecordings::new(store, Arc::new(make), program.system.capture_rates())
}
