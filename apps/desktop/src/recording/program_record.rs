//! Record on the program pipeline Go Live streams from (ADR-0090): one
//! capture and one encoder for both, on NVENC, whose rate switches while
//! it runs. With rav1e, which cannot switch, Record keeps the pipeline
//! of its own that [`super::launch::AvLauncher`] opens. Each start takes
//! one or the other by the sharing check of ADR-0246, and while live
//! Record says which (`encoder_place`, ADR-0262).
//!
//! The file is the same as with a pipeline of its own: the container the
//! recorder asks for (ADR-0123: fragmented MP4, Matroska or WebM) with
//! its recovery journal, every fragment or cluster synced, the recorded
//! audio tracks after the video. A container that does not take the
//! program's video codec is refused by name before any file is created
//! or any pipeline starts, and so is one that does not take its sound's
//! codec when the program has sound. A pause cuts the same span out of every track;
//! it is not offered while live, since the stream needs every frame.
//!
//! A recording whose file can no longer be written, or whose pipeline
//! ended under it, says so ([`LaunchedRecording::ended`]), and the
//! recorder stops it at once with its file kept (TASK.md 7.7).
//!
//! A recording can be split into parts (ADR-0176): the later files are
//! named after the first by `PartFiles`, each made with its journal next
//! to it and written through the same space valve; the shared encoder is
//! asked for the keyframe each part starts on.
//!
//! Each recording's file and journal write through the space watch's
//! valve when one is given ([`ProgramRecorder::with_valve`], ADR-0084): a
//! write that finds the volume full gets the emergency reserve back, is
//! written again in its room, and the watch stops the recording.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordedTracks, RecordingChoice, RecordingCodec,
    RecordingContainer, RecordingLauncher, SplitRequest, CANNOT_PAUSE,
};
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::pause::PauseError;
use openrecord_application::services::program_output::{
    BesideId, OutputError, ProgramLauncher, ProgramOutputs, ProgramRate, ProgramRecordingReport,
    RecordingClock, RecordingEnd, RecordingSplit, RecordingTarget,
};
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::services::recording::{PartFiles, RecordingOutput};
use openrecord_domain::recording::RecordingState;
use tracing::{error, info, warn};

use super::launch::{create_output, create_output_in, name_taken, without_an_empty_file, Created};
use super::plan::{
    check_codecs, start_failure, PAUSE_FAILED, RESUME_FAILED, STOP_FAILED, WRONG_EXTENSION,
};
use super::system::SystemProgram;
use crate::sound::NoSound;
use encoder_place::{on_stream_note, ProgramEncode};

pub(super) mod canvases;
pub(super) mod chosen_codec;
pub(super) mod encoder_place;

/// Why a recording on the program did not start, when nothing more
/// precise applies.
pub const START_FAILED: &str = "The recording could not start.";

/// Why a recording is not paused while live.
pub const NO_PAUSE_LIVE: &str = "Pause is not available while live.";

/// Why one of the recordings that share an encoder was cut off.
pub const STALLED_BESIDE: &str =
    "Its disk stopped taking data, so it stopped for the others to go on; what was recorded was kept.";

/// What the Record launcher asks of the program it records on.
pub trait ProgramSide: Send + Sync {
    /// Whether Record runs on the program (ADR-0090). Probes the hardware
    /// once.
    fn records(&self) -> bool;

    /// What the program captures, or why nothing can be.
    ///
    /// # Errors
    ///
    /// Why nothing can be captured, in one sentence for the user.
    fn setup(&self) -> Result<String, String>;

    /// The video codec the program encodes when Record runs on it.
    fn video_codec(&self) -> VideoCodec;

    /// The program's stream encode, which each recording's settings are
    /// compared with to share it (ADR-0262). Asked at a start: it may try
    /// the encoder, as the first launch does (ADR-0324).
    fn encode(&self) -> ProgramEncode;

    /// The codec of each sound track `tracks` keeps that a recording on
    /// the program writes, as known before the pipeline starts; empty
    /// without sound.
    fn audio_codecs(&self, _tracks: &RecordedTracks) -> Vec<AudioCodec> {
        Vec::new()
    }

    /// Why the pipeline last started has no sound; `None` when it has.
    fn no_sound(&self) -> Option<NoSound>;

    /// What the program's canvas does not draw, in one sentence; `None`
    /// when it draws everything.
    fn canvas_note(&self) -> Option<String>;

    /// That its encoder replaces one that did not open (ADR-0330), in one
    /// sentence; `None` when the first choice opened.
    fn encoder_note(&self) -> Option<String> {
        None
    }

    /// What starts a recording of its picture in `codec` on an encoder of
    /// its own (ADR-0343, ADR-0360), its files written through `valve`;
    /// `None` when there is no encoder for it. Asked at a start: it looks
    /// for one.
    fn codec_launcher(
        self: Arc<Self>,
        _codec: RecordingCodec,
        _valve: Option<SpaceValve>,
    ) -> Option<Arc<dyn RecordingLauncher>> {
        None
    }

    /// What such a recording captures, or why it cannot; `None` when there
    /// is known to be no encoder for it.
    fn codec_setup(&self, _codec: RecordingCodec) -> Option<Result<String, String>> {
        None
    }
}

impl ProgramSide for SystemProgram {
    fn records(&self) -> bool {
        SystemProgram::records(self)
    }

    fn setup(&self) -> Result<String, String> {
        ProgramLauncher::setup(self)
    }

    /// H.264; the AV1 of a canvas beside the program without an encoder
    /// for it.
    fn video_codec(&self) -> VideoCodec {
        self.pictured_codec()
            .unwrap_or_else(|| self.path().encoder(ProgramRate::Recording).1.codec)
    }

    fn encode(&self) -> ProgramEncode {
        ProgramEncode::of_path(self.path_at_start())
    }

    /// Those of the routing's recorded tracks, when the program has an
    /// audio engine to take its sound from.
    fn audio_codecs(&self, tracks: &RecordedTracks) -> Vec<AudioCodec> {
        SystemProgram::recorded_codecs(self, tracks)
    }

    fn no_sound(&self) -> Option<NoSound> {
        SystemProgram::no_sound(self)
    }

    fn canvas_note(&self) -> Option<String> {
        SystemProgram::canvas_note(self)
    }

    fn encoder_note(&self) -> Option<String> {
        self.pictured_note().or_else(|| self.fallback_note())
    }

    fn codec_launcher(
        self: Arc<Self>,
        codec: RecordingCodec,
        valve: Option<SpaceValve>,
    ) -> Option<Arc<dyn RecordingLauncher>> {
        match codec {
            RecordingCodec::Automatic | RecordingCodec::Usual => None,
            RecordingCodec::Av1 => self.records_in_av1(valve),
            RecordingCodec::Vp9 => self.records_in_vp9(valve),
        }
    }

    fn codec_setup(&self, codec: RecordingCodec) -> Option<Result<String, String>> {
        match codec {
            RecordingCodec::Automatic | RecordingCodec::Usual => None,
            RecordingCodec::Av1 => self.av1_setup(),
            RecordingCodec::Vp9 => (!self.lacks_vp9()).then(|| SystemProgram::vp9_setup(self)),
        }
    }
}

/// The Record launcher: on the program pipeline when it runs NVENC,
/// on a pipeline of its own otherwise.
pub struct ProgramRecorder {
    program: Arc<dyn ProgramSide>,
    outputs: Arc<ProgramOutputs>,
    /// The launcher of a pipeline of its own, for rav1e.
    own: Arc<dyn RecordingLauncher>,
    /// Identifier of the last recording, for its journal.
    sessions: AtomicU64,
    /// The space watch's valve: each recording's file and journal write
    /// on through the emergency reserve's room when the volume is full
    /// (ADR-0084). `None`: a full write ends the recording.
    valve: Option<SpaceValve>,
    /// The canvases composed beside the program, which record a canvas
    /// other than its own (ADR-0276); `None`: the PC canvas alone.
    canvases: Option<Arc<dyn canvases::CanvasRecording>>,
    /// Where the codec chosen for recordings is read at each start
    /// (ADR-0343); `None`: the program's, always.
    codecs: Option<Arc<dyn PreferencesStore>>,
    /// Its recordings run beside others on one encoder (ADR-0465).
    beside: bool,
    /// Tests: the volume each recording's file and journal are written
    /// on, around the files the launch created, the later parts of a
    /// split recording's included.
    #[cfg(test)]
    volume: Option<Arc<super::launch::TestVolume>>,
}

impl std::fmt::Debug for ProgramRecorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgramRecorder").finish_non_exhaustive()
    }
}

impl ProgramRecorder {
    /// Record on `outputs`, whose launcher is `program`, or with `own`
    /// when the program cannot share its encoder.
    #[must_use]
    pub fn new<P: ProgramSide + 'static>(
        program: Arc<P>,
        outputs: Arc<ProgramOutputs>,
        own: Arc<dyn RecordingLauncher>,
    ) -> Self {
        Self {
            program,
            outputs,
            own,
            sessions: AtomicU64::new(0),
            valve: None,
            canvases: None,
            codecs: None,
            beside: false,
            #[cfg(test)]
            volume: None,
        }
    }

    /// Pass the file and the journal of each recording on the program
    /// through `valve`, the one the space watch holds the reserve with
    /// (`SpaceWatchedRecorder::with_valve`, ADR-0084). The launcher of a
    /// pipeline of its own takes the same valve on its own.
    #[must_use]
    pub fn with_valve(mut self, valve: SpaceValve) -> Self {
        self.valve = Some(valve);
        self
    }

    /// Start each recording beside those that run on the outputs, each with
    /// a file of its own (ADR-0465). None can pause.
    #[must_use]
    pub fn beside_others(mut self) -> Self {
        self.beside = true;
        self
    }

    /// Tests: write each recording's file and journal on `volume`.
    #[cfg(test)]
    #[must_use]
    pub fn with_volume(mut self, volume: super::launch::TestVolume) -> Self {
        self.volume = Some(Arc::new(volume));
        self
    }
}

/// The sentence for a recording the program did not start.
fn launch_failure(error: &OutputError) -> LaunchError {
    match error {
        OutputError::Unavailable(reason) | OutputError::Launch(reason) => {
            LaunchError::Failed(reason.clone())
        }
        OutputError::Recording(error) => LaunchError::Failed(start_failure(error).into()),
        other => {
            error!(error = %other, "the recording could not start on the program");
            LaunchError::Failed(START_FAILED.into())
        }
    }
}

/// Create part `path` of a split recording (ADR-0176) with its journal,
/// for `PartFiles`: a taken name is `AlreadyExists`, so the next name is
/// tried; a part whose journal cannot be made is removed again.
fn create_part(path: &Path, session: u64, container: Container) -> io::Result<RecordingOutput> {
    if name_taken(path) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let mut created = Created::default();
    let output =
        create_output_in(path, session, container, &mut created).map_err(|error| match error {
            LaunchError::FileExists => io::Error::from(io::ErrorKind::AlreadyExists),
            LaunchError::Failed(reason) => io::Error::other(reason),
        })?;
    created.keep();
    Ok(output)
}

/// Whether `path` ends in the extension of `container`, case aside.
fn has_extension(path: &Path, container: RecordingContainer) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(container.extension()))
}

impl RecordingLauncher for ProgramRecorder {
    fn setup(&self) -> Result<String, String> {
        if let Some(own) = self.chosen_setup() {
            return own;
        }
        if self.program.records() {
            self.program.setup()
        } else {
            self.own.setup()
        }
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let all = RecordedTracks::All;
        self.in_chosen_codec(None, (path, container, None, &all), || {
            let placement = self.placement(container, true);
            if let Some(own) = self.launch_own(&placement, |own| own.launch_in(path, container)) {
                return own;
            }
            let on = self.on_program();
            self.launch_with(&on, path, container, None, &all)
        })
    }

    /// The program splits as the application's recordings do; a pipeline
    /// of its own splits when its launcher does.
    fn splits(&self) -> bool {
        self.program.records() || self.own.splits()
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let all = RecordedTracks::All;
        self.in_chosen_codec(None, (path, container, Some(&split), &all), || {
            let placement = self.placement(container, true);
            if let Some(own) = self.launch_own(&placement, |own| {
                own.launch_split(path, container, split.clone())
            }) {
                return own;
            }
            let on = self.on_program();
            self.launch_with(&on, path, container, Some(split.clone()), &all)
        })
    }

    /// The chosen canvas with the chosen tracks (ADR-0191): the program's
    /// picture for its own canvas, the pipeline of a canvas composed
    /// beside it for another (ADR-0276). The pipeline still encodes every
    /// track, for a stream or the replay buffer, and the file gets the
    /// chosen ones. A pipeline of its own records the choice as its
    /// launcher does.
    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let beside = self.canvas_beside(choice)?;
        let asked = (path, container, split.as_ref(), &choice.tracks);
        self.in_chosen_codec(beside.as_ref(), asked, || {
            if let Some(beside) = &beside {
                return self.launch_with(beside, path, container, split.clone(), &choice.tracks);
            }
            let placement = self.placement(container, true);
            // The program's canvas, whatever its mode, is that launcher's
            // own picture.
            let tracks = RecordingChoice {
                canvas: None,
                tracks: choice.tracks.clone(),
            };
            if let Some(own) = self.launch_own(&placement, |own| {
                own.launch_selected(path, container, split.clone(), &tracks)
            }) {
                return own;
            }
            let on = self.on_program();
            self.launch_with(&on, path, container, split.clone(), &choice.tracks)
        })
    }
}

impl ProgramRecorder {
    /// The program and its outputs, which a recording of its own canvas
    /// runs on.
    fn on_program(&self) -> canvases::Beside {
        (Arc::clone(&self.program), Arc::clone(&self.outputs))
    }

    /// Record on `(program, outputs)`, the program's or those of a canvas
    /// beside it, into `path` in `container`, split into parts by `split`
    /// when there is one, the file holding the recorded tracks `tracks`
    /// keeps.
    pub(super) fn launch_with(
        &self,
        (program, outputs): &canvases::Beside,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        tracks: &RecordedTracks,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if !has_extension(path, container) {
            warn!(
                container = container.short_name(),
                "a recording was asked under another extension"
            );
            return Err(LaunchError::Failed(WRONG_EXTENSION.into()));
        }
        // The picture's codec and the sound's are known before the
        // pipeline starts: a container that refuses one is named. A
        // pipeline already running keeps the tracks it started with,
        // whatever the routing became since.
        let audio = outputs
            .recorded_codecs(tracks)
            .unwrap_or_else(|| program.audio_codecs(tracks));
        check_codecs(container, program.video_codec(), &audio)?;
        if name_taken(path) {
            return Err(LaunchError::FileExists);
        }
        let session = self.sessions.fetch_add(1, Ordering::Relaxed) + 1;
        let mut created = Created::default();
        let output = match container {
            RecordingContainer::FragmentedMp4 => create_output(path, session, &mut created)?,
            other => create_output_in(path, session, other.journaled(), &mut created)?,
        };
        #[cfg(test)]
        let output = match &self.volume {
            Some(volume) => volume(output),
            None => output,
        };
        let output = match &self.valve {
            Some(valve) => valve.back(output),
            None => output,
        };
        let target = RecordingTarget {
            container: container.container(),
            sync_policy: SyncPolicy::EveryCheckpoint,
            output,
        };
        let split = split.map(
            |SplitRequest {
                 limits,
                 before_part,
             }| {
                let parts_in = container.journaled();
                let valve = self.valve.clone();
                #[cfg(test)]
                let volume = self.volume.clone();
                let parts = PartFiles::new(path, move |part: &Path| {
                    let output = create_part(part, session, parts_in)?;
                    #[cfg(test)]
                    let output = match &volume {
                        Some(volume) => volume(output),
                        None => output,
                    };
                    // Through the space valve, as the first file.
                    Ok(match &valve {
                        Some(valve) => valve.back(output),
                        None => output,
                    })
                })
                .before_each(before_part);
                RecordingSplit {
                    limits,
                    next: Box::new(parts),
                }
            },
        );
        let started = if self.beside {
            let started = outputs.start_recording_beside(target, split, tracks);
            started.map(|(id, clock)| (Some(id), clock))
        } else {
            let started = outputs.start_recording_of(target, split, tracks);
            started.map(|clock| (None, clock))
        };
        let (beside, clock) = started.map_err(|error| launch_failure(&error))?;
        created.keep();
        // The pipeline may have started before, for a stream: its sound
        // is the one the recording gets.
        let note = program.no_sound();
        if let Some(reason) = note {
            warn!(reason = reason.name(), "recording without sound");
        }
        info!(
            live = outputs.is_streaming(),
            container = container.short_name(),
            "recording started on the program"
        );
        Ok(Box::new(ProgramRecording {
            path: path.to_owned(),
            program: Arc::clone(program),
            outputs: Arc::clone(outputs),
            clock,
            beside,
            note,
        }))
    }
}

/// A recording on the program pipeline.
struct ProgramRecording {
    path: PathBuf,
    /// The program, which says what its canvas does not draw.
    program: Arc<dyn ProgramSide>,
    outputs: Arc<ProgramOutputs>,
    clock: RecordingClock,
    /// Which one it is of those that share the encoder.
    beside: Option<BesideId>,
    /// Why it has no sound.
    note: Option<NoSound>,
}

impl LaunchedRecording for ProgramRecording {
    fn recorded(&self) -> Duration {
        self.clock.recorded()
    }

    fn note(&self) -> Option<String> {
        // A black picture matters more than missing sound, and missing
        // sound more than which encoder runs.
        self.program
            .canvas_note()
            .or_else(|| self.note.map(|reason| reason.sentence().to_owned()))
            .or_else(|| self.program.encoder_note())
            .or_else(|| on_stream_note(&self.outputs))
    }

    /// Why it ended on its own: its file could no longer be written, or
    /// its pipeline ended. Reads a flag and the fan-out's lock, never the
    /// outputs' lock, so the recorder may ask under its own lock while a
    /// stream joins.
    fn ended(&self) -> Option<String> {
        self.clock.ended().map(|end| match end {
            RecordingEnd::Stalled if self.beside.is_some() => STALLED_BESIDE.to_owned(),
            end => end.sentence().to_owned(),
        })
    }

    fn is_paused(&self) -> bool {
        // Not `ProgramOutputs::is_paused`: the status is read under the
        // recorder's lock and must not wait for a stream joining.
        self.clock.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        if self.beside.is_some() {
            return Err(CANNOT_PAUSE.to_owned());
        }
        self.outputs.pause_recording().map_err(|error| match error {
            OutputError::PauseWhileLive => NO_PAUSE_LIVE.to_owned(),
            OutputError::Pause(PauseError::NotStarted) => PAUSE_FAILED.to_owned(),
            other => {
                warn!(error = %other, "the recording did not pause");
                PAUSE_FAILED.to_owned()
            }
        })
    }

    fn resume(&mut self) -> Result<(), String> {
        self.outputs.resume_recording().map_err(|error| {
            warn!(%error, "the recording did not resume");
            RESUME_FAILED.to_owned()
        })
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let stopped = match self.beside {
            Some(id) => self.outputs.stop_recording_beside(id),
            None => self.outputs.stop_recording(),
        };
        let report = stopped.map_err(|error| {
            warn!(%error, "the recording on the program did not stop");
            STOP_FAILED.to_owned()
        })?;
        info!(
            state = ?report.state,
            recorded_ms = report.recorded.as_millis(),
            sent = report.sent,
            audio_sent = report.audio_sent,
            joined_after = report.joined_after,
            dropped_at_capture = report.capture_dropped,
            timestamps_rejected = report.timestamps.rejected(),
            timestamp_gaps = report.timestamps.gaps,
            drift_episodes = report.timestamps.drift_episodes,
            pauses = report.pauses.len(),
            "recording on the program counts"
        );
        let on_disk = fs::metadata(&self.path).ok().map(|metadata| metadata.len());
        Ok(without_an_empty_file(
            recorded_file(self.path, &report, on_disk),
            on_disk,
        ))
    }
}

/// What the Record control shows of a stopped recording on the program:
/// what its timestamp guard kept out of the file (ADR-0100) is lost to it
/// as much as a frame the capture dropped.
pub(super) fn recorded_file(
    path: PathBuf,
    report: &ProgramRecordingReport,
    on_disk: Option<u64>,
) -> RecordedFile {
    let summary = match &report.mux.exit {
        MuxLoopExit::Finished(summary) => Some(*summary),
        MuxLoopExit::Cancelled(summary) => *summary,
        MuxLoopExit::Failed(_) => None,
    };
    let written = summary.map_or(report.mux.packets_written, |summary| summary.samples);
    RecordedFile {
        path,
        recorded: report.recorded,
        bytes: summary.map_or(on_disk.unwrap_or(0), |summary| summary.bytes_written),
        frames: written.min(report.sent),
        dropped: report
            .capture_dropped
            .saturating_add(report.timestamps.rejected()),
        complete: report.state == RecordingState::Stopped,
    }
}
