//! What every launch does, whatever records the picture (ADR-0027,
//! ADR-0074): create the file and its journal, take the recording's
//! audio from the application's engine, open the video side and start
//! the pipeline; without the audio when it cannot have any, saying why.
//!
//! A launch writes the container the recorder asks for (ADR-0123): the
//! plan's container, the file and the journal header follow it, and a
//! container that does not take the picture's or the sound's codec is
//! refused by name before any file is created.
//!
//! A launch can split the recording into parts (ADR-0176): the later
//! files are named after the first by `PartFiles`, each made with its
//! journal by [`create_part`] and written through the same space valve.
//!
//! The video side is a [`VideoSide`]: the Windows display capture with
//! NVENC or rav1e in the app, a paced synthetic source in tests.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_application::ports::capture::VideoCapturePort;
use openrecord_application::ports::compositor::FrameConverter;
use openrecord_application::ports::encoding::EncodingPort;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordedTracks, RecordingChoice,
    RecordingContainer, RecordingLauncher, SplitRequest, ONLY_FRAGMENTED_MP4, ONLY_PC_CANVAS,
};
use openrecord_application::services::program_canvas::ProgramCanvas;
use openrecord_application::services::recorder_space::SpaceValve;
use openrecord_application::services::recording::{
    PartFiles, Recording, RecordingError, RecordingOutput, RecordingPlan, RecordingReport,
    SplitPlan,
};
#[cfg(test)]
use openrecord_application::services::recording_audio::AudioRecordingReport;
use openrecord_application::services::recording_audio::RecordingAudio;
use openrecord_media_core::MediaClock;
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_container, journal_path_for, JournalHeader,
};
use tracing::{error, info, warn};

use super::plan::{
    container_refusal, create_failure, failed_stage, lost_frames, recorded_file, start_failure,
    PAUSE_FAILED, RESUME_FAILED, STOP_FAILED, WRONG_EXTENSION,
};
use crate::sound::{AppAudio, NoSound};
use crate::stats::{own_recordings, OwnRecordings};

/// How long a launch waits for the audio engine still starting.
pub(super) const AUDIO_WAIT: Duration = Duration::from_secs(5);

/// Whether `path`, or the journal next to it, already exists: the name is
/// taken. `create_output` decides for good; this only spares a launch on
/// a taken name the wait for an engine still starting, since the
/// recorder tries up to 99 names in turn.
pub(super) fn name_taken(path: &Path) -> bool {
    path.exists() || journal_path_for(path).exists()
}

/// What one launch records the picture with.
pub struct VideoParts {
    /// The recording plan: source, capture, encoder and container.
    pub plan: RecordingPlan,
    /// Captures the plan's source.
    pub capture: Box<dyn VideoCapturePort>,
    /// Opens the plan's video encoder.
    pub encoding: Box<dyn EncodingPort>,
    /// Draws captured frames on the encoder's canvas.
    pub converter: Box<dyn FrameConverter>,
    /// The scene canvas captured, which says what it does not draw;
    /// `None` when a display is recorded.
    pub canvas: Option<Arc<ProgramCanvas>>,
}

/// The picture half of a launcher.
pub trait VideoSide: Send + Sync {
    /// What a recording will capture, or why nothing can be recorded.
    ///
    /// # Errors
    ///
    /// Why nothing can be recorded, in one sentence for the user.
    fn setup(&self) -> Result<String, String>;

    /// Short name of the video path, for logs.
    fn name(&self) -> &'static str;

    /// Open the capture, the encoder and the canvas of recording
    /// `session`, stamped on `clock`.
    ///
    /// # Errors
    ///
    /// A sentence for the user.
    fn open(&self, clock: &Arc<dyn MediaClock>, session: u64) -> Result<VideoParts, LaunchError>;
}

/// Files a launch created, removed again unless the launch succeeds and
/// its recording holds something.
#[derive(Debug, Default)]
pub(super) struct Created(Vec<PathBuf>);

impl Created {
    /// Keep the files: the recording owns them now.
    pub(super) fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for Created {
    fn drop(&mut self) {
        for path in &self.0 {
            if let Err(error) = fs::remove_file(path) {
                warn!(%error, "a file with nothing recorded could not be removed");
            }
        }
    }
}

/// `file` as its recording left it, `on_disk` bytes long. One stopped
/// before its first picture holds nothing, not even a header: the empty
/// file and its journal are removed, and it is not a complete recording.
pub(super) fn without_an_empty_file(mut file: RecordedFile, on_disk: Option<u64>) -> RecordedFile {
    if on_disk != Some(0) || file.bytes > 0 || file.frames > 0 {
        return file;
    }
    info!("nothing was recorded: the empty file is removed");
    // Removed as those of a failed launch are.
    drop(Created(vec![
        file.path.clone(),
        journal_path_for(&file.path),
    ]));
    file.complete = false;
    file
}

/// Create a fragmented MP4 recording and its journal next to it, as
/// [`create_output_in`] does. `path` must end in `.mp4`: a launcher that
/// writes fragmented MP4 only never writes it under another extension.
pub(super) fn create_output(
    path: &Path,
    session: u64,
    created: &mut Created,
) -> Result<RecordingOutput, LaunchError> {
    if !has_extension(path, RecordingContainer::FragmentedMp4) {
        warn!("a fragmented MP4 recording was asked under another extension");
        return Err(LaunchError::Failed(ONLY_FRAGMENTED_MP4.into()));
    }
    create_output_in(path, session, Container::FMp4, created)
}

/// Whether `path` ends in the extension of `container`, case aside.
fn has_extension(path: &Path, container: RecordingContainer) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(container.extension()))
}

/// Create the recording and its journal next to it, the journal header
/// naming `container`. The recording file has a second handle, so its
/// syncs run beside the writes (ADR-0051).
pub(super) fn create_output_in(
    path: &Path,
    session: u64,
    container: Container,
    created: &mut Created,
) -> Result<RecordingOutput, LaunchError> {
    let file = create_recording_file(path).map_err(|error| create_failure(&error))?;
    created.0.push(path.to_owned());
    let media = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let header = JournalHeader {
        session,
        media,
        container: journal_container(container).into(),
    };
    // A journal left under this name makes the name taken, as the file.
    let journal = create_journal_file(path, &header).map_err(|error| create_failure(&error))?;
    created.0.push(journal_path_for(path));
    Ok(RecordingOutput {
        sink: Box::new(file),
        journal: Some(Box::new(journal)),
    })
}

/// Create part `path` of a split recording (ADR-0176) with its journal,
/// for `PartFiles`: a taken name is `AlreadyExists`, so the next name is
/// tried; a part whose journal cannot be made is removed again.
pub(super) fn create_part(
    path: &Path,
    session: u64,
    container: Container,
) -> io::Result<RecordingOutput> {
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

/// What an attempt started: the recording, and the scene canvas it
/// records when it records one.
type Started = (Recording, Option<Arc<ProgramCanvas>>);

/// Why one attempt did not start.
enum Attempt {
    /// Before the pipeline: the file, the canvas or the source.
    Launch(LaunchError),
    /// The pipeline refused to start.
    Pipeline(RecordingError),
}

/// A launcher of the video side `V`, with sound from the application's
/// audio engine.
pub struct AvLauncher<V> {
    video: V,
    /// `None`: recordings never have sound and say nothing about it.
    sound: Option<Arc<AppAudio>>,
    clock: Arc<dyn MediaClock>,
    /// Identifier of the last recording, for its plan and journal.
    sessions: AtomicU64,
    /// The space watch's valve: each recording's file and journal write
    /// on through the emergency reserve's room when the volume is full
    /// (ADR-0084). `None`: a full write ends the recording.
    valve: Option<SpaceValve>,
    /// Where the frames each recording loses are read while it runs.
    counted: Arc<OwnRecordings>,
    /// Tests: where the audio report of each stopped recording goes.
    #[cfg(test)]
    audio_reports: Option<std::sync::mpsc::Sender<AudioRecordingReport>>,
    /// Tests: the volume each recording's file and journal are written
    /// on, around the files the launch created.
    #[cfg(test)]
    volume: Option<TestVolume>,
}

/// Tests: puts a recording's output on a volume of the test's own.
#[cfg(test)]
pub type TestVolume = Box<dyn Fn(RecordingOutput) -> RecordingOutput + Send + Sync>;

impl<V> std::fmt::Debug for AvLauncher<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AvLauncher")
            .field("sound", &self.sound.is_some())
            .finish_non_exhaustive()
    }
}

impl<V: VideoSide> AvLauncher<V> {
    /// Record with `video`, stamped on `clock`, and with the audio of
    /// `sound`, whose engine must run on the same clock.
    #[must_use]
    pub fn new(video: V, sound: Option<Arc<AppAudio>>, clock: Arc<dyn MediaClock>) -> Self {
        Self {
            video,
            sound,
            clock,
            sessions: AtomicU64::new(0),
            valve: None,
            counted: Arc::clone(own_recordings()),
            #[cfg(test)]
            audio_reports: None,
            #[cfg(test)]
            volume: None,
        }
    }

    /// Pass the file and the journal of each recording through `valve`,
    /// the one the space watch holds the reserve with
    /// (`SpaceWatchedRecorder::with_valve`, ADR-0084).
    #[must_use]
    pub fn with_valve(mut self, valve: SpaceValve) -> Self {
        self.valve = Some(valve);
        self
    }

    /// Tests: count the frames lost in `counted`, not with every other
    /// recording of the process.
    #[cfg(all(test, windows))]
    #[must_use]
    pub fn counted_in(mut self, counted: Arc<OwnRecordings>) -> Self {
        self.counted = counted;
        self
    }

    /// Tests: write each recording's file and journal on `volume`.
    #[cfg(test)]
    #[must_use]
    pub fn with_volume(mut self, volume: TestVolume) -> Self {
        self.volume = Some(volume);
        self
    }

    /// Tests: send the audio report of each stopped recording to
    /// `reports`.
    #[cfg(all(test, windows))]
    #[must_use]
    pub fn with_audio_reports(
        mut self,
        reports: std::sync::mpsc::Sender<AudioRecordingReport>,
    ) -> Self {
        self.audio_reports = Some(reports);
        self
    }

    /// Start recording `session` into `path` in `container` with `audio`,
    /// split into parts by `split` when there is one. A container that
    /// does not take the picture's codec or a track's is refused by name
    /// before the file is created: never by dropping the sound.
    fn attempt(
        &self,
        path: &Path,
        session: u64,
        container: RecordingContainer,
        audio: Option<RecordingAudio>,
        split: Option<&SplitRequest>,
    ) -> Result<Started, Attempt> {
        let mut parts = self
            .video
            .open(&self.clock, session)
            .map_err(Attempt::Launch)?;
        let audio_codecs: Vec<_> = audio
            .iter()
            .flat_map(|audio| audio.plan.tracks.iter())
            .map(|track| track.encoder.codec)
            .collect();
        if let Err(refused) = container.check(parts.plan.encoder.codec, &audio_codecs) {
            error!(%refused, "the recording container does not take the codecs");
            return Err(Attempt::Launch(LaunchError::Failed(container_refusal(
                &refused,
            ))));
        }
        parts.plan.container = container.container();
        let canvas = parts.canvas.take();
        let mut created = Created::default();
        let output = create_output_in(path, session, container.journaled(), &mut created)
            .map_err(Attempt::Launch)?;
        #[cfg(test)]
        let output = match &self.volume {
            Some(volume) => volume(output),
            None => output,
        };
        let output = match &self.valve {
            Some(valve) => valve.back(output),
            None => output,
        };
        let started = match split {
            None => block_on(Recording::start_with_audio(
                parts.plan,
                audio,
                Arc::clone(&self.clock),
                parts.capture.as_ref(),
                parts.encoding.as_ref(),
                parts.converter,
                &super::stamp::stamped_muxer(),
                output,
            )),
            Some(split) => block_on(Recording::start_split(
                parts.plan,
                audio,
                self.split_plan(path, session, container, split),
                Arc::clone(&self.clock),
                parts.capture.as_ref(),
                parts.encoding.as_ref(),
                parts.converter,
                output,
            )),
        };
        let recording = started.map_err(Attempt::Pipeline)?;
        created.keep();
        Ok((recording, canvas))
    }

    /// How recording `session`, whose first file is `path`, moves on to
    /// its later parts: named after `path`, each made with its journal in
    /// `container` and written through the space valve, `split`'s hook
    /// told of each name first.
    fn split_plan(
        &self,
        path: &Path,
        session: u64,
        container: RecordingContainer,
        split: &SplitRequest,
    ) -> SplitPlan {
        let valve = self.valve.clone();
        let parts_in = container.journaled();
        let parts = PartFiles::new(path, move |part: &Path| {
            let output = create_part(part, session, parts_in)?;
            Ok(match &valve {
                Some(valve) => valve.back(output),
                None => output,
            })
        })
        .before_each(split.before_part.clone());
        SplitPlan {
            limits: split.limits,
            next: Box::new(parts),
            muxing: Arc::new(super::stamp::stamped_muxer()),
        }
    }

    /// [`RecordingLauncher::launch_in`], split by `split` when there is
    /// one, with the recorded audio tracks `tracks` keeps (ADR-0191).
    fn launch_with(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<&SplitRequest>,
        tracks: &RecordedTracks,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if !has_extension(path, container) {
            warn!(
                container = container.short_name(),
                "a recording was asked under another extension"
            );
            return Err(LaunchError::Failed(WRONG_EXTENSION.into()));
        }
        if name_taken(path) {
            return Err(LaunchError::FileExists);
        }
        let session = self.sessions.fetch_add(1, Ordering::Relaxed) + 1;
        let (audio, mut note) = match self
            .sound
            .as_ref()
            .map(|sound| sound.recording_audio(AUDIO_WAIT))
        {
            None => (None, None),
            Some(Ok(mut audio)) => {
                tracks.filter_plan(&mut audio.plan);
                // No track chosen: the picture alone, as asked.
                (
                    Some(audio).filter(|audio| !audio.plan.tracks.is_empty()),
                    None,
                )
            }
            Some(Err(reason)) => {
                warn!(reason = reason.name(), "recording without sound");
                (None, Some(reason))
            }
        };
        let tracks = audio.as_ref().map_or(0, |audio| audio.plan.tracks.len());
        let (recording, canvas) = match self.attempt(path, session, container, audio, split) {
            Ok(started) => started,
            Err(Attempt::Launch(error)) => return Err(error),
            Err(Attempt::Pipeline(error)) if tracks == 0 => {
                log_start_failure(&error, false);
                return Err(LaunchError::Failed(start_failure(&error).into()));
            }
            // The picture matters more than the sound: once more without
            // the tracks. A failure of the video fails again and is
            // reported as such.
            Err(Attempt::Pipeline(error)) => {
                log_start_failure(&error, true);
                note = Some(NoSound::TracksFailed);
                match self.attempt(path, session, container, None, split) {
                    Ok(started) => started,
                    Err(Attempt::Launch(error)) => return Err(error),
                    Err(Attempt::Pipeline(error)) => {
                        log_start_failure(&error, false);
                        return Err(LaunchError::Failed(start_failure(&error).into()));
                    }
                }
            }
        };
        self.counted.add(recording.meter());
        let tracks = if note.is_some() { 0 } else { tracks };
        info!(
            video = self.video.name(),
            container = container.short_name(),
            audio_tracks = tracks,
            split = split.is_some(),
            "recording started"
        );
        Ok(Box::new(LiveRecording {
            path: path.to_owned(),
            video: self.video.name(),
            note,
            canvas,
            recording,
            #[cfg(test)]
            audio_reports: self.audio_reports.clone(),
        }))
    }
}

/// Log why a pipeline did not start. Encoder errors name the driver's
/// status, which helps; the others may name a display or a device, so
/// only the stage is logged.
fn log_start_failure(error: &RecordingError, sound: bool) {
    let stage = failed_stage(error);
    let status = match error {
        RecordingError::Encoder(encoder) => encoder.to_string(),
        _ => String::new(),
    };
    if error.is_expected() {
        warn!(stage, sound, error = %status, "the recording could not start");
    } else {
        error!(stage, sound, error = %status, "the recording could not start");
    }
}

impl<V: VideoSide> RecordingLauncher for AvLauncher<V> {
    fn setup(&self) -> Result<String, String> {
        self.video.setup()
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_with(path, container, None, &RecordedTracks::All)
    }

    /// Its pipeline splits a recording at a keyframe (ADR-0176).
    fn splits(&self) -> bool {
        true
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_with(path, container, Some(&split), &RecordedTracks::All)
    }

    /// Its own picture, the PC canvas, with the chosen tracks of the
    /// routing (ADR-0191): the others are left out of its plan.
    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        if !choice.is_own_picture() {
            return Err(LaunchError::Failed(ONLY_PC_CANVAS.into()));
        }
        self.launch_with(path, container, split.as_ref(), &choice.tracks)
    }
}

/// A recording an [`AvLauncher`] started.
#[derive(Debug)]
struct LiveRecording {
    path: PathBuf,
    video: &'static str,
    /// Why it has no sound.
    note: Option<NoSound>,
    /// The scene canvas it records, if it records one.
    canvas: Option<Arc<ProgramCanvas>>,
    recording: Recording,
    #[cfg(test)]
    audio_reports: Option<std::sync::mpsc::Sender<AudioRecordingReport>>,
}

impl LaunchedRecording for LiveRecording {
    fn recorded(&self) -> Duration {
        self.recording.recorded().unwrap_or_default()
    }

    fn note(&self) -> Option<String> {
        // A black picture matters more than missing sound.
        self.canvas
            .as_deref()
            .and_then(super::system::picture_note)
            .or_else(|| self.note.map(|reason| reason.sentence().to_owned()))
    }

    fn is_paused(&self) -> bool {
        self.recording.state() == openrecord_domain::recording::RecordingState::Paused
    }

    fn pause(&mut self) -> Result<(), String> {
        self.recording.pause().map_err(|error| {
            warn!(%error, "the recording did not pause");
            PAUSE_FAILED.to_owned()
        })
    }

    fn resume(&mut self) -> Result<(), String> {
        self.recording.resume().map_err(|error| {
            warn!(%error, "the recording did not resume");
            RESUME_FAILED.to_owned()
        })
    }

    /// Its file could no longer be written, or its capture or encoder
    /// ended: the recorder stops it at once with its file kept (TASK.md
    /// 7.7).
    fn ended(&self) -> Option<String> {
        self.recording.ended().map(|end| end.sentence().to_owned())
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let Self {
            path,
            video,
            recording,
            #[cfg(test)]
            audio_reports,
            ..
        } = *self;
        let report = recording.stop().map_err(|error| {
            warn!(%error, "the recording pipeline did not stop");
            STOP_FAILED.to_owned()
        })?;
        log_counts(video, &report);
        // This pipeline of its own, for the Stats panel (ADR-0267).
        crate::stats::media_metrics().observe_recording(&report);
        #[cfg(test)]
        if let (Some(reports), Some(audio)) = (audio_reports, &report.audio) {
            let _ = reports.send(audio.clone());
        }
        let on_disk = fs::metadata(&path).ok().map(|metadata| metadata.len());
        Ok(without_an_empty_file(
            recorded_file(path, &report, on_disk),
            on_disk,
        ))
    }
}

/// The pipeline's counters, for diagnosing a recording that lost frames
/// or audio.
fn log_counts(video: &'static str, report: &RecordingReport) {
    let pacing = report.canvas.pacing;
    let latency = report.encode.feed_to_packet;
    let micros = |at: Option<Duration>| at.map_or(0, |at| at.as_micros());
    // The frame time of the Stats panel, over every frame the program
    // canvas composed since the application started: a benchmark reads it
    // here, one recording to a launch.
    let frame = crate::stats::media_metrics().snapshot().render_latency;
    // Pictures the previews did not show since the application started.
    let (presents_not_taken, preview_late_reads) = crate::stats::preview_counts();
    info!(
        path = video,
        state = ?report.state,
        recorded_ms = report.recorded.as_millis(),
        captured = report.capture.frames_delivered,
        dropped_at_capture = report.capture.frames_dropped,
        presented = pacing.frames_presented,
        repeated = pacing.repeats,
        superseded = pacing.frames_superseded,
        late = pacing.frames_late,
        late_same_slot = pacing.frames_late_same_slot,
        slots_skipped = pacing.slots_skipped,
        encoded = report.encode.frames_encoded,
        skipped_busy = report.encode.frames_skipped_busy,
        over_budget = report.encode.frames_over_budget,
        encode_p50_us = micros(latency.quantile(500)),
        encode_p99_us = micros(latency.quantile(990)),
        encode_max_us = micros(latency.max()),
        frame_p95_us = micros(frame.p95),
        frame_p99_us = micros(frame.p99),
        presents_not_taken,
        preview_late_reads,
        lost = lost_frames(report),
        "recording pipeline counts"
    );
    if let Some(audio) = &report.audio {
        for (index, track) in audio.tracks.iter().enumerate() {
            info!(
                track = index + 1,
                forwarded = track.gate.samples_forwarded,
                packets = track.packets,
                reached_end = track.gate.reached_end,
                dropped_waiting = track.gate.blocks_dropped_waiting,
                forwarded_early = track.gate.blocks_forwarded_early,
                "recording audio track counts"
            );
        }
    }
}
