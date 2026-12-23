//! Where Record runs next to Go Live, decided by the sharing check of
//! ADR-0246 and told to the user (ADR-0262).
//!
//! Each start compares what the recording asks for with the program's
//! stream encode ([`place_recording`]): the program's picture, the
//! container chosen in Settings > Recording, and the recording's own rate,
//! with codec, size and frame rate left to the stream (the app has no
//! recording-only video settings yet).
//!
//! - It shares (H.264, whose rate switches while it runs): the recording
//!   runs on the program. Started while live it reads the running encode's
//!   packets; a stream that joins it later switches that encoder to its
//!   rate. While live, Record says so ([`on_stream_note`]).
//! - It cannot (rav1e, whose rate is fixed): the recording gets the
//!   launcher of a pipeline of its own, and while live Record says it has
//!   an encoder of its own and why ([`OwnEncoderRun`]).
//! - Its container refuses the program's codec, which an encoder of its
//!   own would make too: it goes the program's way, which refuses it by
//!   name before anything opens.
//!
//! The notes are read under the recorder's lock, so whether a stream runs
//! is read without waiting ([`ProgramOutputs::stream_health`]).

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::encoding::RateControlMode;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingContainer, RecordingLauncher,
};
use openrecord_application::services::encoder_profiles::{
    mismatch_words, place_recording, RecordingPlacement, RecordingVideo, VideoProfile,
    ON_STREAM_ENCODER,
};
use openrecord_application::services::program_output::{ProgramOutputs, ProgramRate};
use tracing::info;

use super::super::plan::VideoPath;
use super::{ProgramRecorder, ProgramSide};

/// The name the program's picture goes by in the profiles compared.
pub const PROGRAM_PICTURE: &str = "program";

/// The name of any other canvas's picture there.
const OTHER_PICTURE: &str = "other canvas";

/// What decides whether a recording shares the program's encode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramEncode {
    /// The profile the program encodes at while live.
    pub stream: VideoProfile,
    /// The rate a recording asks for.
    pub recording_rate: RateControlMode,
    /// Whether the encoder switches its rate while it runs (ADR-0090).
    pub switches_rate: bool,
}

impl ProgramEncode {
    /// The encode of a program on `path`: the H.264 encoders switch their
    /// rate while they run, rav1e does not.
    #[must_use]
    pub fn of_path(path: VideoPath) -> Self {
        let (backend, config) = path.encoder(ProgramRate::Stream { max_kbps: None });
        Self {
            stream: VideoProfile::new(PROGRAM_PICTURE, backend, &config),
            recording_rate: path.rate_control(ProgramRate::Recording),
            switches_rate: path.switches_rate(),
        }
    }
}

impl ProgramRecorder {
    /// Where a recording into `container` runs: of the program's picture
    /// when `program_picture` holds, of another canvas otherwise.
    pub(crate) fn placement(
        &self,
        container: RecordingContainer,
        program_picture: bool,
    ) -> RecordingPlacement {
        let encode = self.program.encode();
        let recording = RecordingVideo {
            source: if program_picture {
                PROGRAM_PICTURE
            } else {
                OTHER_PICTURE
            }
            .to_owned(),
            container: container.container(),
            codec: None,
            size: None,
            frame_rate: None,
            rate_control: encode.recording_rate,
        };
        place_recording(&encode.stream, &recording, encode.switches_rate)
    }

    /// The recording `launch` starts with the launcher of a pipeline of
    /// its own when `placement` gives it an encoder of its own, its note
    /// saying why while live; `None` when it runs on the program.
    pub(super) fn launch_own(
        &self,
        placement: &RecordingPlacement,
        launch: impl FnOnce(&dyn RecordingLauncher) -> Result<Box<dyn LaunchedRecording>, LaunchError>,
    ) -> Option<Result<Box<dyn LaunchedRecording>, LaunchError>> {
        let RecordingPlacement::OwnEncoder(reasons) = placement else {
            return None;
        };
        let words: Vec<&str> = reasons.iter().map(mismatch_words).collect();
        info!(
            reasons = ?words,
            live = is_live(&self.outputs),
            "the recording gets an encoder of its own"
        );
        let note = placement.live_note()?;
        Some(launch(self.own.as_ref()).map(|run| {
            Box::new(OwnEncoderRun {
                run,
                program: Arc::clone(&self.program),
                outputs: Arc::clone(&self.outputs),
                note,
            }) as Box<dyn LaunchedRecording>
        }))
    }
}

/// Whether a stream runs on `outputs`, read without waiting for a start
/// or a stop that holds them.
pub(super) fn is_live(outputs: &ProgramOutputs) -> bool {
    outputs.stream_health().is_some()
}

/// What a recording on the program says while live: that the file gets
/// the streamed packets.
pub(super) fn on_stream_note(outputs: &ProgramOutputs) -> Option<String> {
    is_live(outputs).then(|| ON_STREAM_ENCODER.to_owned())
}

/// A recording on a pipeline of its own, which says so while live.
pub(super) struct OwnEncoderRun {
    run: Box<dyn LaunchedRecording>,
    /// The program, whose encoder may replace one that did not open.
    program: Arc<dyn ProgramSide>,
    outputs: Arc<ProgramOutputs>,
    /// Why it has an encoder of its own.
    note: String,
}

impl LaunchedRecording for OwnEncoderRun {
    fn recorded(&self) -> Duration {
        self.run.recorded()
    }

    /// Its own note first (no sound, a black picture), then that another
    /// encoder did not open, then, while live, why it does not share the
    /// stream's encoder.
    fn note(&self) -> Option<String> {
        self.run
            .note()
            .or_else(|| self.program.encoder_note())
            .or_else(|| is_live(&self.outputs).then(|| self.note.clone()))
    }

    fn is_paused(&self) -> bool {
        self.run.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.run.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.run.resume()
    }

    fn ended(&self) -> Option<String> {
        self.run.ended()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        self.run.stop()
    }
}
