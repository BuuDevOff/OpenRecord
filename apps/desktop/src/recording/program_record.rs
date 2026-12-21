//! Record on the program pipeline Go Live streams from (ADR-0090): one
//! capture and one encoder for both, on NVENC, whose rate switches while
//! it runs. With rav1e, which cannot switch, Record keeps the pipeline
//! of its own that [`super::launch::AvLauncher`] opens.
//!
//! The file is the same as with a pipeline of its own: fragmented MP4
//! with its recovery journal, every fragment synced, the recorded audio
//! tracks after the video. A pause cuts the same span out of every track;
//! it is not offered while live, since the stream needs every frame.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingLauncher,
};
use openrecord_application::services::mux_loop::{MuxLoopExit, SyncPolicy};
use openrecord_application::services::pause::PauseError;
use openrecord_application::services::program_output::{
    OutputError, ProgramLauncher, ProgramOutputs, ProgramRecordingReport, RecordingClock,
    RecordingTarget,
};
use openrecord_domain::recording::RecordingState;
use tracing::{info, warn};

use super::launch::{create_output, name_taken, Created};
use super::plan::{start_failure, PAUSE_FAILED, RESUME_FAILED, STOP_FAILED};
use super::windows::WindowsProgram;
use crate::sound::NoSound;

/// Why a recording on the program did not start, when nothing more
/// precise applies.
pub const START_FAILED: &str = "The recording could not start.";

/// Why a recording is not paused while live.
pub const NO_PAUSE_LIVE: &str = "Pause is not available while live.";

/// The Record launcher: on the program pipeline when it runs NVENC,
/// on a pipeline of its own otherwise.
pub struct ProgramRecorder {
    program: Arc<WindowsProgram>,
    outputs: Arc<ProgramOutputs>,
    /// The launcher of a pipeline of its own, for rav1e.
    own: Arc<dyn RecordingLauncher>,
    /// Identifier of the last recording, for its journal.
    sessions: AtomicU64,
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
    pub fn new(
        program: Arc<WindowsProgram>,
        outputs: Arc<ProgramOutputs>,
        own: Arc<dyn RecordingLauncher>,
    ) -> Self {
        Self {
            program,
            outputs,
            own,
            sessions: AtomicU64::new(0),
        }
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
            warn!(error = %other, "the recording could not start on the program");
            LaunchError::Failed(START_FAILED.into())
        }
    }
}

impl RecordingLauncher for ProgramRecorder {
    fn setup(&self) -> Result<String, String> {
        if self.program.records() {
            self.program.setup()
        } else {
            self.own.setup()
        }
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if !self.program.records() {
            return self.own.launch(path);
        }
        if name_taken(path) {
            return Err(LaunchError::FileExists);
        }
        let session = self.sessions.fetch_add(1, Ordering::Relaxed) + 1;
        let mut created = Created::default();
        let output = create_output(path, session, &mut created)?;
        let clock = self
            .outputs
            .start_recording(RecordingTarget {
                container: Container::FMp4,
                sync_policy: SyncPolicy::EveryCheckpoint,
                output,
            })
            .map_err(|error| launch_failure(&error))?;
        created.keep();
        // The pipeline may have started before, for a stream: its sound
        // is the one the recording gets.
        let note = self.program.no_sound();
        if let Some(reason) = note {
            warn!(reason = reason.name(), "recording without sound");
        }
        info!(
            live = self.outputs.is_streaming(),
            "recording started on the program"
        );
        Ok(Box::new(ProgramRecording {
            path: path.to_owned(),
            program: Arc::clone(&self.program),
            outputs: Arc::clone(&self.outputs),
            clock,
            note,
        }))
    }
}

/// A recording on the program pipeline.
struct ProgramRecording {
    path: PathBuf,
    /// The program, which says what its canvas does not draw.
    program: Arc<WindowsProgram>,
    outputs: Arc<ProgramOutputs>,
    clock: RecordingClock,
    /// Why it has no sound.
    note: Option<NoSound>,
}

impl LaunchedRecording for ProgramRecording {
    fn recorded(&self) -> Duration {
        self.clock.recorded()
    }

    fn note(&self) -> Option<String> {
        // A black picture matters more than missing sound.
        self.program
            .canvas_note()
            .or_else(|| self.note.map(|reason| reason.sentence().to_owned()))
    }

    fn is_paused(&self) -> bool {
        // Not `ProgramOutputs::is_paused`: the status is read under the
        // recorder's lock and must not wait for a stream joining.
        self.clock.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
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
        let report = self.outputs.stop_recording().map_err(|error| {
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
            pauses = report.pauses.len(),
            "recording on the program counts"
        );
        let on_disk = fs::metadata(&self.path).ok().map(|metadata| metadata.len());
        Ok(recorded_file(self.path, &report, on_disk))
    }
}

/// What the Record control shows of a stopped recording on the program.
fn recorded_file(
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
        dropped: report.capture_dropped,
        complete: report.state == RecordingState::Stopped,
    }
}
