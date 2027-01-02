//! Recording use case: capture → canvas → encode → mux into a file
//! (ADR-0011, ADR-0012).
//!
//! Three pipeline threads run per recording: the canvas loop (pacing
//! captured frames onto a constant-rate grid and converting them onto the
//! canvas), the encode loop and the mux loop. The capture backend owns its
//! own producer. The domain [`RecordingSession`] tracks the lifecycle and
//! the recorded duration.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::{RecordingCommand, RecordingSession, RecordingState};
use openrecord_domain::DomainError;
use openrecord_media_core::{FrameStorage, MediaClock};
use thiserror::Error;
use tracing::{error, info};

use crate::cancellation::{cancellation_pair, CancellationToken, Canceller};
use crate::ports::capture::{
    open_with_consent, CaptureError, CaptureEvent, VideoCaptureConfig, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use crate::ports::compositor::{CanvasFormat, FrameConverter};
use crate::ports::encoding::{
    BackendId, EncodedPacket, EncoderError, EncodingPort, VideoEncoder, VideoEncoderConfig,
};
use crate::ports::muxing::{
    check_codecs, Codec, Container, MuxError, MuxSink, MuxingPort, TrackConfig, TrackIndex,
    VideoTrackConfig,
};
use crate::ports::performance_reports::EncodedVideo;
use crate::ports::recovery::RecoveryJournal;
use crate::services::canvas_loop::{
    CanvasLoop, CanvasLoopExit, CanvasLoopReport, PacingConfig, PacingMeter, PacingMode,
};
use crate::services::encode_loop::{
    spawn_encode_loop_metered, EncodeLoopExit, EncodeLoopOptions, EncodeLoopReport, EncodeMeter,
};
use crate::services::multitrack_mux::spawn_multitrack_mux_loop;
use crate::services::mux_loop::timestamp_guard::TimestampGuard;
use crate::services::mux_loop::{
    spawn_mux_loop, Durability, MuxLoopExit, MuxLoopReport, SyncPolicy,
};
use crate::services::pause::{PauseError, PauseTimeline, PausedSession, PausedSpan};
use crate::services::recording_audio::{
    timeline, AudioRecordingPlan, AudioRecordingReport, AudioRuntime, OpenedAudio, OriginProbe,
    RecordingAudio,
};

mod ended;
mod live_meter;
mod split;

pub use live_meter::RecordingMeter;
pub(crate) use split::{spawn_split_mux_loop, KeyframeSignal, SplitSetup};
pub use split::{
    NextRecordingFile, PartFiles, RecordedFile, SplitLimits, SplitLog, SplitPlan,
    SplitRecordingReport, SplitWriter, MAX_HELD_AUDIO,
};

/// Timescale of recorded video tracks: the customary 90 kHz, which
/// represents capture timestamps to about 11 µs.
pub const RECORDING_TIMESCALE: u32 = 90_000;

/// Capacity of the queue between the canvas and the encoder. Small: the
/// canvas sends new frames blocking and offers repeats only when there is
/// room, so frames are dropped at the capture queue, not here.
pub const CANVAS_QUEUE_CAPACITY: usize = 4;

/// Grace period before an idle canvas slot repeats the last frame, for
/// live sources whose timestamps are on the recording's media clock
/// (ADR-0012). Covers the delivery latency of a capture backend.
pub const DEFAULT_REPEAT_AFTER: Duration = Duration::from_millis(50);

/// Everything needed to start a recording.
#[derive(Debug, Clone)]
pub struct RecordingPlan {
    /// Session identifier.
    pub id: RecordingSessionId,
    /// User-facing title.
    pub title: String,
    /// Source to capture.
    pub source: VideoCaptureSourceDescriptor,
    /// Capture settings.
    pub capture: VideoCaptureConfig,
    /// Encoder backend to use.
    pub encoder_backend: BackendId,
    /// Encoder settings; size, pixel format and color space must match
    /// the converter's canvas. Its frame rate is the canvas rate.
    pub encoder: VideoEncoderConfig,
    /// When the source goes quiet, repeat the last frame once a canvas slot
    /// has been over for this long, so the encoder and the muxer keep
    /// moving and a crash loses a bounded amount of video (ADR-0012).
    /// Requires capture timestamps on the recording's media clock; use
    /// [`DEFAULT_REPEAT_AFTER`] for live sources.
    ///
    /// `None` never repeats and never looks at the clock, for sources whose
    /// timestamps are not on it (files, tests): an idle source leaves gaps,
    /// and its newest frame waits for the next frame or for stop.
    pub repeat_after: Option<Duration>,
    /// Container to write.
    pub container: Container,
    /// When written fragments are pushed to stable storage (ADR-0013).
    pub sync_policy: SyncPolicy,
    /// Capacity of the queue between the encoder and the muxer.
    pub packet_queue_capacity: usize,
    /// How long [`Recording::stop`] waits for the pipeline to drain before
    /// cancelling it.
    pub drain_timeout: Duration,
}

impl RecordingPlan {
    /// Check that the plan is consistent with the converter's `canvas`.
    fn validate(&self, canvas: &CanvasFormat) -> Result<(), RecordingError> {
        let encoder = &self.encoder;
        if (canvas.width, canvas.height) != (encoder.width, encoder.height)
            || canvas.pixel_format != encoder.input_pixel_format
            || canvas.color_space != encoder.color_space
        {
            return Err(RecordingError::InvalidPlan(format!(
                "canvas {}x{} {:?} does not match encoder input {}x{} {:?}",
                canvas.width,
                canvas.height,
                canvas.pixel_format,
                encoder.width,
                encoder.height,
                encoder.input_pixel_format
            )));
        }
        if self.packet_queue_capacity == 0 {
            return Err(RecordingError::InvalidPlan(
                "packet queue capacity must be at least 1".into(),
            ));
        }
        if !encoder.frame_rate.is_valid() {
            return Err(RecordingError::InvalidPlan(
                "the canvas frame rate is not valid".into(),
            ));
        }
        Ok(())
    }
}

/// Refuse a container whose file a crash leaves unreadable: a recording
/// must keep what it wrote before a crash (ADR-0013, ADR-0070).
fn check_crash_safe(plan: &RecordingPlan) -> Result<(), RecordingError> {
    if plan.container.survives_a_crash() {
        return Ok(());
    }
    Err(RecordingError::InvalidPlan(format!(
        "a recording cannot be written as {}: such a file is unreadable until it is \
         finished, so a crash would lose all of it; record to fragmented MP4 or \
         Matroska (MKV) instead",
        plan.container
    )))
}

/// Check that the plan's container takes its video codec and the codec
/// of every audio track (ADR-0070), before anything is opened.
fn check_container(
    plan: &RecordingPlan,
    audio: Option<&AudioRecordingPlan>,
) -> Result<(), RecordingError> {
    let audio_codecs = audio
        .into_iter()
        .flat_map(|audio| audio.tracks.iter())
        .map(|track| Codec::Audio(track.encoder.codec));
    check_codecs(
        plan.container,
        std::iter::once(Codec::Video(plan.encoder.codec)).chain(audio_codecs),
    )
    .map_err(|refused| RecordingError::InvalidPlan(refused.to_string()))
}

/// Where a recording is written.
pub struct RecordingOutput {
    /// The container's byte sink, usually a new file.
    pub sink: MuxSink,
    /// Where checkpoints are recorded for recovery, usually a journal file
    /// next to the recording (ADR-0013).
    pub journal: Option<Box<dyn RecoveryJournal>>,
}

impl std::fmt::Debug for RecordingOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecordingOutput")
            .field("journal", &self.journal)
            .finish_non_exhaustive()
    }
}

/// Errors of the recording use case.
#[derive(Debug, Error)]
pub enum RecordingError {
    /// The plan is inconsistent.
    #[error("invalid recording plan: {0}")]
    InvalidPlan(String),
    /// The lifecycle refused the command.
    #[error(transparent)]
    Lifecycle(#[from] DomainError),
    /// Capture failed.
    #[error("capture: {0}")]
    Capture(#[from] CaptureError),
    /// The encoder could not be opened.
    #[error("encoder: {0}")]
    Encoder(#[from] EncoderError),
    /// The container could not be opened.
    #[error("muxer: {0}")]
    Mux(#[from] MuxError),
    /// A pipeline thread could not be started or panicked.
    #[error("pipeline thread: {0}")]
    Thread(String),
    /// The audio side could not be set up (ADR-0022).
    #[error("audio: {0}")]
    Audio(String),
    /// A pause or a resume was refused (TASK.md 8.1b).
    #[error("pause: {0}")]
    Pause(#[from] PauseError),
}

impl RecordingError {
    /// Whether the computer or the user explains it: a window closed, a
    /// screen unplugged, a permission not given, a card without this
    /// encoder, a disk that refused. Nothing to repair in the program, so
    /// it is a warning of the log and no error (ADR-0417).
    #[must_use]
    pub fn is_expected(&self) -> bool {
        matches!(
            self,
            Self::Capture(
                CaptureError::PermissionDenied(_)
                    | CaptureError::WindowRefused
                    | CaptureError::DeviceLost { .. }
                    | CaptureError::SourceClosed
            ) | Self::Encoder(
                EncoderError::UnsupportedConfig(_)
                    | EncoderError::DeviceLost
                    | EncoderError::EncoderBusy
            ) | Self::Mux(MuxError::Io(_))
        )
    }
}

/// What a finished recording did.
#[derive(Debug)]
pub struct RecordingReport {
    /// Final lifecycle state: `Stopped`, or `Failed`.
    pub state: RecordingState,
    /// Time recorded, pauses excluded, on the media clock.
    pub recorded: Duration,
    /// Capture counters (frames delivered and dropped at the source).
    pub capture: VideoCaptureMetricsSnapshot,
    /// Capture lifecycle events not read through [`Recording::events`],
    /// such as a lost source.
    pub events: Vec<CaptureEvent>,
    /// What the canvas loop did: frames presented, repeated, superseded.
    pub canvas: CanvasLoopReport,
    /// What the encode loop did.
    pub encode: EncodeLoopReport,
    /// What the mux loop did.
    pub mux: MuxLoopReport,
    /// What the audio tracks did; `None` for a recording without audio.
    pub audio: Option<AudioRecordingReport>,
    /// The spans cut out by pauses, oldest first.
    pub pauses: Vec<PausedSpan>,
}

/// `CPU` or `GPU (<backend>)`, for error messages.
fn describe_storage(storage: FrameStorage) -> String {
    match storage {
        FrameStorage::Cpu => "CPU".into(),
        FrameStorage::Gpu { backend } => format!("GPU ({backend})"),
    }
}

/// A running recording.
#[derive(Debug)]
pub struct Recording {
    session: RecordingSession,
    clock: Arc<dyn MediaClock>,
    capture: live_meter::MeteredCapture,
    events: Receiver<CaptureEvent>,
    canvas: ended::StageThread<CanvasLoopReport>,
    encode: ended::StageThread<EncodeLoopReport>,
    mux: ended::StageThread<MuxLoopReport>,
    audio: Option<AudioRuntime>,
    /// The spans the recording was paused for.
    pause: Arc<PauseTimeline>,
    canceller: Canceller,
    drain_timeout: Duration,
    /// The files of a split recording so far; `None` when not split.
    split: Option<Arc<std::sync::Mutex<SplitLog>>>,
}

impl Recording {
    /// Open every stage of `plan`, start the pipeline threads, then start
    /// capturing. Frames are converted by `converter` onto its canvas and
    /// the container is written into `output`.
    ///
    /// Fails with [`RecordingError::InvalidPlan`], before the container or
    /// the capture is opened, when the converter's output storage is not
    /// the encoder's input storage (a GPU converter with a CPU encoder, or
    /// the reverse), and before the encoder is opened when the plan's
    /// container is classic MP4 or MOV, which a crash leaves unreadable,
    /// or does not take its video or audio codecs (ADR-0070). Fragmented
    /// MP4, Matroska and WebM are recovered after a crash up to their
    /// last complete fragment or cluster.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        plan: RecordingPlan,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
        muxing_port: &dyn MuxingPort,
        output: RecordingOutput,
    ) -> Result<Self, RecordingError> {
        Self::start_with_audio(
            plan,
            None,
            clock,
            capture_port,
            encoding_port,
            converter,
            muxing_port,
            output,
        )
        .await
    }

    /// [`Recording::start`] with audio tracks (ADR-0022): each track of
    /// `audio` reads its engine tap, is trimmed to the video's first and
    /// last frame by the gate thread, encoded through the shared encoder
    /// hub and written next to the video track. The engine must stamp
    /// its blocks on `clock`.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_with_audio(
        plan: RecordingPlan,
        audio: Option<RecordingAudio>,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
        muxing_port: &dyn MuxingPort,
        output: RecordingOutput,
    ) -> Result<Self, RecordingError> {
        Self::start_inner(
            plan,
            audio,
            None,
            clock,
            capture_port,
            encoding_port,
            converter,
            muxing_port,
            output,
        )
        .await
    }

    /// [`Recording::start_with_audio`] into consecutive files (TASK.md
    /// 8.1f): `output` takes the first file, and once a file reaches one
    /// of `split`'s limits the recording goes on, at the next video
    /// keyframe, in the file `split.next` gives. Every file is opened
    /// through `split.muxing` with the same tracks and plays on its own;
    /// no frame or audio packet is lost or written twice between files.
    ///
    /// Fails with [`RecordingError::InvalidPlan`] when no limit is set or
    /// a limit is zero, before anything is opened.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_split(
        plan: RecordingPlan,
        audio: Option<RecordingAudio>,
        split: SplitPlan,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
        output: RecordingOutput,
    ) -> Result<Self, RecordingError> {
        split
            .limits
            .validate()
            .map_err(RecordingError::InvalidPlan)?;
        let muxing = Arc::clone(&split.muxing);
        Self::start_inner(
            plan,
            audio,
            Some(split),
            clock,
            capture_port,
            encoding_port,
            converter,
            &*muxing,
            output,
        )
        .await
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    async fn start_inner(
        plan: RecordingPlan,
        audio: Option<RecordingAudio>,
        split: Option<SplitPlan>,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
        muxing_port: &dyn MuxingPort,
        output: RecordingOutput,
    ) -> Result<Self, RecordingError> {
        plan.validate(&converter.canvas())?;
        if let Some(audio) = &audio {
            audio.plan.validate().map_err(RecordingError::InvalidPlan)?;
        }
        check_crash_safe(&plan)?;
        check_container(&plan, audio.as_ref().map(|audio| &audio.plan))?;

        let mut session = RecordingSession::new(plan.id, plan.title.clone());
        session.apply(RecordingCommand::Start, clock.now())?;

        crate::services::breadcrumbs::leave(
            crate::services::breadcrumbs::Breadcrumb::opening_encoder(
                plan.encoder_backend.as_str(),
            ),
        );
        let encoder = encoding_port
            .open_video_encoder(&plan.encoder_backend, plan.encoder.clone())
            .await?;
        // A GPU converter can only feed an encoder that reads the same
        // textures, and a CPU converter only a CPU encoder (ADR-0017).
        let (produced, accepted) = (converter.output_storage(), encoder.input_storage());
        if produced != accepted {
            return Err(RecordingError::InvalidPlan(format!(
                "the converter produces {} frames but the encoder takes {} frames",
                describe_storage(produced),
                describe_storage(accepted)
            )));
        }
        let track = VideoTrackConfig {
            codec: plan.encoder.codec,
            width: plan.encoder.width,
            height: plan.encoder.height,
            frame_rate: plan.encoder.frame_rate,
            timescale: RECORDING_TIMESCALE,
            codec_config: encoder.codec_config(),
            color_space: plan.encoder.color_space,
        };
        // A split recording asks its encoder for a keyframe where each
        // file starts.
        let signal = Arc::new(split::KeyframeSignal::default());
        let encoder: Box<dyn VideoEncoder + Send> = match &split {
            Some(split) => Box::new(split::SplitKeyframes::new(
                encoder,
                Arc::clone(&signal),
                split.limits.max_duration,
            )),
            None => encoder,
        };
        let mut tracks = vec![TrackConfig::Video(track)];
        let mut audio_side = None;
        if let Some(audio) = &audio {
            let opened = OpenedAudio::open(
                &format!("recording-{}", plan.id.get()),
                audio,
                audio.plan.tracks.len(),
            )
            .await?;
            for (index, (codec_config, delay)) in opened.codec_configs().iter().enumerate() {
                tracks.push(TrackConfig::Audio(audio.plan.container_track(
                    index,
                    codec_config.clone(),
                    *delay,
                )));
            }
            audio_side = Some(opened);
        }
        let RecordingOutput { sink, journal } = output;
        let split_tracks = split.is_some().then(|| tracks.clone());
        let writer = muxing_port.open(plan.container, tracks, sink)?;
        let VideoCaptureOpenResult {
            session: mut capture,
            frames,
            events,
        } = open_with_consent(capture_port, &plan.source, plan.capture.clone()).await?;

        let thread_error = |error: std::io::Error| RecordingError::Thread(error.to_string());
        let (canvas_tx, canvas_rx) = bounded(CANVAS_QUEUE_CAPACITY);
        let (packets_tx, packets_rx) = bounded(plan.packet_queue_capacity);
        let (canceller, token) = cancellation_pair();
        let pacing = Arc::new(PacingMeter::new());
        let canvas = CanvasLoop {
            converter,
            pacing: PacingConfig {
                rate: plan.encoder.frame_rate,
                repeat_after: plan.repeat_after,
                mode: PacingMode::for_latency(plan.encoder.latency),
            },
            clock: Arc::clone(&clock),
            input: frames,
            output: canvas_tx,
            cancel: token.clone(),
        }
        .spawn_metered("openrecord-canvas", Arc::clone(&pacing))
        .map_err(thread_error)?;
        let durability = Durability {
            policy: plan.sync_policy,
            journal,
        };
        // One frame of the canvas is the time each frame may take to encode.
        let encode_options = EncodeLoopOptions {
            frame_budget: plan.encoder.frame_rate.frame_duration(),
        };
        // A pause cuts its frames out before the encoder and the origin
        // probe, and the same span out of the audio before the gate.
        let pause = Arc::new(PauseTimeline::new(plan.encoder.frame_rate));
        let log = Arc::new(std::sync::Mutex::new(SplitLog::default()));
        let setup = split
            .zip(split_tracks)
            .map(|(split, tracks)| split::SplitSetup {
                plan: split,
                container: plan.container,
                tracks,
                policy: plan.sync_policy,
                signal,
                log: Arc::clone(&log),
            });
        let split_log = setup.as_ref().map(|_| log);
        let spawn_mux = |inputs: Vec<(TrackIndex, Receiver<EncodedPacket>)>,
                         token: CancellationToken| match setup {
            Some(setup) => split::spawn_split_mux_loop(
                "openrecord-mux",
                setup,
                writer,
                durability,
                inputs,
                token,
                TimestampGuard::default(),
            ),
            None if inputs.len() == 1 => {
                let (track, packets) = inputs.into_iter().next().expect("one input");
                spawn_mux_loop("openrecord-mux", writer, track, packets, durability, token)
            }
            None => spawn_multitrack_mux_loop("openrecord-mux", writer, inputs, durability, token),
        };
        let encode_meter = Arc::new(EncodeMeter::new());
        let (encode, mux, audio_runtime) = if let Some(opened) = audio_side {
            let (events_tx, events_rx) = timeline();
            let probe = OriginProbe::new(encoder, plan.encoder.frame_rate, events_tx);
            let encode = spawn_encode_loop_metered(
                "openrecord-encode",
                PausedSession::new(probe, Arc::clone(&pause)),
                canvas_rx,
                packets_tx,
                token.clone(),
                encode_options,
                Arc::clone(&encode_meter),
            )
            .map_err(thread_error)?;
            let (runtime, audio_packets) = opened
                .spawn(
                    events_rx,
                    Some(Arc::clone(&pause)),
                    Box::new(|| true),
                    token.clone(),
                )
                .map_err(thread_error)?;
            let mut inputs = vec![(0, packets_rx)];
            inputs.extend(
                audio_packets
                    .packets
                    .into_iter()
                    .enumerate()
                    .map(|(index, packets)| (index + 1, packets)),
            );
            let mux = spawn_mux(inputs, token).map_err(thread_error)?;
            (encode, mux, Some(runtime))
        } else {
            let encode = spawn_encode_loop_metered(
                "openrecord-encode",
                PausedSession::new(encoder, Arc::clone(&pause)),
                canvas_rx,
                packets_tx,
                token.clone(),
                encode_options,
                Arc::clone(&encode_meter),
            )
            .map_err(thread_error)?;
            let mux = spawn_mux(vec![(0, packets_rx)], token).map_err(thread_error)?;
            (encode, mux, None)
        };

        if let Err(error) = capture.start() {
            canceller.cancel();
            let _ = canvas.join();
            let _ = encode.join();
            let _ = mux.join();
            if let Some(audio) = audio_runtime {
                let _ = audio.finish();
            }
            return Err(error.into());
        }
        session.apply(RecordingCommand::Started, clock.now())?;
        info!(title = %plan.title, source = %plan.source.id, "recording started");
        Ok(Self {
            session,
            clock,
            capture: live_meter::MeteredCapture::new(
                capture,
                pacing,
                encode_meter,
                EncodedVideo::of(&plan.encoder_backend, &plan.encoder),
            ),
            events,
            canvas: ended::StageThread::new(canvas),
            encode: ended::StageThread::new(encode),
            mux: ended::StageThread::new(mux),
            audio: audio_runtime,
            pause,
            canceller,
            drain_timeout: plan.drain_timeout,
            split: split_log,
        })
    }

    /// Current lifecycle state.
    #[must_use]
    pub fn state(&self) -> RecordingState {
        self.session.state()
    }

    /// Capture lifecycle events as they happen (bounded, best effort).
    #[must_use]
    pub fn events(&self) -> &Receiver<CaptureEvent> {
        &self.events
    }

    /// Reads the frames lost and what was encoded so far, for as long as
    /// the recording runs.
    #[must_use]
    pub fn meter(&self) -> RecordingMeter {
        self.capture.meter()
    }

    /// Time recorded so far, pauses excluded.
    pub fn recorded(&self) -> Result<Duration, DomainError> {
        self.session.recorded_duration(self.clock.now())
    }

    /// Pause: from the next frame of the canvas on, nothing is written
    /// until [`Self::resume`], and the file plays on from there without
    /// a gap. The capture and the encoder keep running.
    ///
    /// # Errors
    ///
    /// When not recording, or before the first frame reached the encoder
    /// ([`PauseError::NotStarted`]).
    pub fn pause(&mut self) -> Result<(), RecordingError> {
        let now = self.clock.now();
        match self.session.state() {
            RecordingState::Recording => {}
            RecordingState::Paused => return Err(PauseError::Paused.into()),
            _ => return Err(PauseError::NotStarted.into()),
        }
        self.pause.pause(now)?;
        self.session.apply(RecordingCommand::Pause, now)?;
        info!("recording paused");
        Ok(())
    }

    /// Resume a paused recording from the next frame of the canvas.
    ///
    /// # Errors
    ///
    /// When not paused.
    pub fn resume(&mut self) -> Result<(), RecordingError> {
        let now = self.clock.now();
        if self.session.state() != RecordingState::Paused {
            return Err(PauseError::NotPaused.into());
        }
        self.pause.resume(now)?;
        self.session.apply(RecordingCommand::Resume, now)?;
        info!("recording resumed");
        Ok(())
    }

    /// The files of a split recording closed so far; `None` when the
    /// recording is not split.
    #[must_use]
    pub fn split_log(&self) -> Option<SplitLog> {
        self.split.as_ref().map(|log| split::lock(log).clone())
    }

    /// [`Self::stop`], with every file of a split recording. A recording
    /// that is not split reports no file.
    ///
    /// # Errors
    ///
    /// As [`Self::stop`].
    pub fn stop_split(self) -> Result<SplitRecordingReport, RecordingError> {
        let log = self.split.clone();
        let report = self.stop()?;
        let SplitLog {
            files,
            open_failures,
        } = log.map_or_else(SplitLog::default, |log| split::lock(&log).clone());
        Ok(SplitRecordingReport {
            report,
            files,
            open_failures,
        })
    }

    /// Stop capturing, let the pipeline drain (flush the encoder, finish
    /// the container) and report. If the pipeline does not drain within
    /// the plan's drain timeout, it is cancelled; complete fragments stay
    /// readable.
    ///
    /// Blocks for up to the drain timeout: call it off the UI thread. A
    /// recording that captured no frame finishes as `Stopped` with an empty
    /// container (no bytes written).
    pub fn stop(mut self) -> Result<RecordingReport, RecordingError> {
        self.session
            .apply(RecordingCommand::Stop, self.clock.now())?;
        // Stopping closes the frame stream (capture port contract): the
        // canvas presents what is pending, the encoder flushes, and the
        // drain cascades down to the muxer.
        let (stopped, capture) = self.capture.close();

        let deadline = Instant::now() + self.drain_timeout;
        let audio_finished =
            |audio: &Option<AudioRuntime>| audio.as_ref().is_none_or(AudioRuntime::is_finished);
        while !(self.canvas.is_finished()
            && self.encode.is_finished()
            && self.mux.is_finished()
            && audio_finished(&self.audio))
        {
            if Instant::now() >= deadline {
                error!("recording pipeline did not drain in time, cancelling");
                self.canceller.cancel();
                break;
            }
            // Often: the Stop waits for this loop (ADR-0479).
            std::thread::sleep(Duration::from_millis(1));
        }
        let canvas = self
            .canvas
            .join()
            .map_err(|_| RecordingError::Thread("canvas thread panicked".into()))?;
        let encode = self
            .encode
            .join()
            .map_err(|_| RecordingError::Thread("encode thread panicked".into()))?;
        let mux = self
            .mux
            .join()
            .map_err(|_| RecordingError::Thread("mux thread panicked".into()))?;
        let audio = self.audio.map(AudioRuntime::finish).transpose()?;
        let audio_healthy = audio.as_ref().is_none_or(AudioRecordingReport::healthy);

        let healthy = stopped.is_ok()
            && matches!(canvas.exit, CanvasLoopExit::InputClosed)
            && matches!(encode.exit, EncodeLoopExit::InputClosed)
            && matches!(mux.exit, MuxLoopExit::Finished(_))
            && audio_healthy;
        let command = if healthy {
            RecordingCommand::Finalized
        } else {
            RecordingCommand::Fail
        };
        let now = self.clock.now();
        self.session.apply(command, now)?;
        let recorded = self.session.recorded_duration(now)?;
        info!(state = ?self.session.state(), ?recorded, "recording stopped");
        Ok(RecordingReport {
            state: self.session.state(),
            recorded,
            capture,
            events: self.events.try_iter().collect(),
            canvas,
            encode,
            mux,
            audio,
            pauses: self.pause.spans(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use crossbeam_channel::Sender;
    use futures::executor::block_on;
    use openrecord_domain::recording::RecordingState;
    use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, PixelFormat, VideoFrame};

    use super::*;
    use crate::errors::ApplicationError;
    use crate::ports::capture::{
        CaptureSourceId, CapturedVideoFrame, PermissionKind, PermissionState, VideoCaptureSession,
        VideoSourceKind,
    };
    use crate::ports::compositor::CompositorError;
    use crate::ports::encoding::{
        AudioEncoder, AudioEncoderConfig, BackendDescriptor, EncodedPacket, GopConfig, LatencyMode,
        QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    };
    use crate::ports::muxing::{Checkpoint, ContainerWriter, MuxSummary, TrackIndex};

    const GPU: FrameStorage = FrameStorage::Gpu { backend: "test" };
    const CANVAS: CanvasFormat = CanvasFormat {
        width: 16,
        height: 16,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };

    /// A converter that only declares its storage; no frame reaches it.
    #[derive(Debug)]
    struct StubConverter(FrameStorage);

    impl FrameConverter for StubConverter {
        fn canvas(&self) -> CanvasFormat {
            CANVAS
        }

        fn convert(&mut self, _frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
            Err(CompositorError::Unsupported("stub".into()))
        }

        fn output_storage(&self) -> FrameStorage {
            self.0
        }
    }

    #[derive(Debug)]
    struct StubEncoder {
        config: VideoEncoderConfig,
        storage: FrameStorage,
    }

    impl VideoEncoder for StubEncoder {
        fn feed(&mut self, _frame: &VideoFrame) -> Result<(), EncoderError> {
            Ok(())
        }

        fn drain(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            Ok(())
        }

        fn flush(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            Ok(())
        }

        fn request_keyframe(&mut self) {}

        fn config(&self) -> &VideoEncoderConfig {
            &self.config
        }

        fn input_storage(&self) -> FrameStorage {
            self.storage
        }
    }

    /// Opens [`StubEncoder`]s that take frames from `storage`, or from the
    /// default storage when `None`, and counts the video encoders opened.
    #[derive(Debug)]
    struct StubEncoding {
        storage: Option<FrameStorage>,
        opened: AtomicUsize,
    }

    impl StubEncoding {
        fn new(storage: Option<FrameStorage>) -> Self {
            Self {
                storage,
                opened: AtomicUsize::new(0),
            }
        }
    }

    /// An encoder that keeps the trait's default storage.
    #[derive(Debug)]
    struct DefaultStorageEncoder(VideoEncoderConfig);

    impl VideoEncoder for DefaultStorageEncoder {
        fn feed(&mut self, _frame: &VideoFrame) -> Result<(), EncoderError> {
            Ok(())
        }

        fn drain(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            Ok(())
        }

        fn flush(&mut self, _out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
            Ok(())
        }

        fn request_keyframe(&mut self) {}

        fn config(&self) -> &VideoEncoderConfig {
            &self.0
        }
    }

    #[async_trait]
    impl EncodingPort for StubEncoding {
        async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
            Ok(Vec::new())
        }

        async fn open_video_encoder(
            &self,
            _backend: &BackendId,
            config: VideoEncoderConfig,
        ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
            self.opened.fetch_add(1, Ordering::SeqCst);
            Ok(match self.storage {
                Some(storage) => Box::new(StubEncoder { config, storage }),
                None => Box::new(DefaultStorageEncoder(config)),
            })
        }

        async fn open_audio_encoder(
            &self,
            _backend: &BackendId,
            _config: AudioEncoderConfig,
        ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
            Err(EncoderError::UnsupportedConfig("no audio".into()))
        }
    }

    #[derive(Debug, Default)]
    struct StubWriter;

    impl ContainerWriter for StubWriter {
        fn write_packet(
            &mut self,
            _track: TrackIndex,
            _packet: &EncodedPacket,
        ) -> Result<(), MuxError> {
            Ok(())
        }

        fn finish(&mut self) -> Result<MuxSummary, MuxError> {
            Ok(MuxSummary::default())
        }

        fn checkpoint(&self) -> Checkpoint {
            Checkpoint::default()
        }

        fn sync(&mut self) -> Result<(), MuxError> {
            Ok(())
        }
    }

    #[derive(Debug, Default)]
    struct StubMuxing {
        opened: AtomicUsize,
    }

    impl MuxingPort for StubMuxing {
        fn supported_containers(&self) -> Vec<Container> {
            vec![Container::FMp4]
        }

        fn open(
            &self,
            _container: Container,
            _tracks: Vec<TrackConfig>,
            _sink: crate::ports::muxing::MuxSink,
        ) -> Result<Box<dyn ContainerWriter>, MuxError> {
            self.opened.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(StubWriter))
        }
    }

    /// A source that never sends a frame; its stream closes on stop.
    #[derive(Debug)]
    struct SilentSession {
        descriptor: VideoCaptureSourceDescriptor,
        frames: Option<Sender<CapturedVideoFrame>>,
    }

    impl VideoCaptureSession for SilentSession {
        fn start(&mut self) -> Result<(), CaptureError> {
            Ok(())
        }

        fn stop(&mut self) -> Result<(), CaptureError> {
            self.frames.take();
            Ok(())
        }

        fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
            &self.descriptor
        }

        fn metrics(&self) -> VideoCaptureMetricsSnapshot {
            VideoCaptureMetricsSnapshot::default()
        }
    }

    #[derive(Debug, Default)]
    struct SilentCapture {
        opened: AtomicUsize,
        /// The system refuses screen capture.
        denied: bool,
    }

    #[async_trait]
    impl VideoCapturePort for SilentCapture {
        async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
            Ok(vec![source()])
        }

        async fn permission_state(
            &self,
            _kind: PermissionKind,
        ) -> Result<PermissionState, ApplicationError> {
            Ok(if self.denied {
                PermissionState::Denied
            } else {
                PermissionState::Granted
            })
        }

        async fn open(
            &self,
            source: &VideoCaptureSourceDescriptor,
            config: VideoCaptureConfig,
        ) -> Result<VideoCaptureOpenResult, CaptureError> {
            self.opened.fetch_add(1, Ordering::SeqCst);
            let (frames_tx, frames) = bounded(config.frame_queue_capacity);
            let (_events_tx, events) = bounded(config.event_queue_capacity);
            Ok(VideoCaptureOpenResult {
                session: Box::new(SilentSession {
                    descriptor: source.clone(),
                    frames: Some(frames_tx),
                }),
                frames,
                events,
            })
        }
    }

    fn source() -> VideoCaptureSourceDescriptor {
        VideoCaptureSourceDescriptor {
            id: CaptureSourceId::new("test:silent"),
            kind: VideoSourceKind::SyntheticTest,
            display_name: "silent".into(),
            native_resolution: Some((16, 16)),
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        }
    }

    fn plan() -> RecordingPlan {
        RecordingPlan {
            id: RecordingSessionId::from_raw(1),
            title: "storage".into(),
            source: source(),
            capture: VideoCaptureConfig::default(),
            encoder_backend: BackendId::new("test"),
            encoder: VideoEncoderConfig {
                codec: VideoCodec::H264,
                input_pixel_format: CANVAS.pixel_format,
                width: CANVAS.width,
                height: CANVAS.height,
                frame_rate: FrameRate::FPS_30,
                color_space: CANVAS.color_space,
                rate_control: RateControlMode::ConstantQuantization { qp: 30 },
                gop: GopConfig::streaming_default(30),
                preset: QualityPreset::Balanced,
                latency: LatencyMode::ZeroLatency,
            },
            repeat_after: None,
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            packet_queue_capacity: 4,
            drain_timeout: Duration::from_secs(5),
        }
    }

    struct Outcome {
        result: Result<Recording, RecordingError>,
        capture_opened: usize,
        encoder_opened: usize,
        muxer_opened: usize,
    }

    fn start(converter: FrameStorage, encoder: Option<FrameStorage>) -> Outcome {
        start_plan(plan(), converter, encoder)
    }

    fn start_plan(
        plan: RecordingPlan,
        converter: FrameStorage,
        encoder: Option<FrameStorage>,
    ) -> Outcome {
        start_with(plan, None, converter, encoder)
    }

    /// Start through [`Recording::start`], or through
    /// [`Recording::start_with_audio`] when `audio` is given.
    fn start_with(
        plan: RecordingPlan,
        audio: Option<RecordingAudio>,
        converter: FrameStorage,
        encoder: Option<FrameStorage>,
    ) -> Outcome {
        let capture = SilentCapture::default();
        let encoding = StubEncoding::new(encoder);
        let muxing = StubMuxing::default();
        let clock = Arc::new(ManualMediaClock::new());
        let converter = Box::new(StubConverter(converter));
        let output = RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        };
        let result = block_on(async {
            match audio {
                None => {
                    Recording::start(plan, clock, &capture, &encoding, converter, &muxing, output)
                        .await
                }
                Some(audio) => {
                    Recording::start_with_audio(
                        plan,
                        Some(audio),
                        clock,
                        &capture,
                        &encoding,
                        converter,
                        &muxing,
                        output,
                    )
                    .await
                }
            }
        });
        Outcome {
            result,
            capture_opened: capture.opened.load(Ordering::SeqCst),
            encoder_opened: encoding.opened.load(Ordering::SeqCst),
            muxer_opened: muxing.opened.load(Ordering::SeqCst),
        }
    }

    #[test]
    fn a_failure_of_the_computer_is_expected_and_one_of_the_program_is_not() {
        let refused = std::io::Error::from(std::io::ErrorKind::StorageFull);
        for error in [
            RecordingError::Capture(CaptureError::SourceClosed),
            RecordingError::Encoder(EncoderError::UnsupportedConfig("HEVC".into())),
            RecordingError::Mux(MuxError::Io(refused)),
        ] {
            assert!(error.is_expected(), "{error}");
        }
        for error in [
            RecordingError::InvalidPlan("no track".into()),
            RecordingError::Thread("panicked".into()),
            RecordingError::Encoder(EncoderError::InitializationFailed("status 8".into())),
            RecordingError::Mux(MuxError::InvalidState("closed".into())),
        ] {
            assert!(!error.is_expected(), "{error}");
        }
    }

    #[test]
    fn a_display_the_system_refuses_is_never_opened() {
        let mut display = plan();
        display.source.kind = VideoSourceKind::Display;
        let capture = SilentCapture {
            denied: true,
            ..SilentCapture::default()
        };
        let result = block_on(Recording::start(
            display,
            Arc::new(ManualMediaClock::new()),
            &capture,
            &StubEncoding::new(None),
            Box::new(StubConverter(FrameStorage::Cpu)),
            &StubMuxing::default(),
            RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        ));
        assert!(
            matches!(
                result,
                Err(RecordingError::Capture(CaptureError::PermissionDenied(
                    PermissionKind::ScreenCapture
                )))
            ),
            "{result:?}"
        );
        assert_eq!(capture.opened.load(Ordering::SeqCst), 0);
    }

    fn invalid_plan_message(outcome: Outcome) -> String {
        assert_eq!(outcome.capture_opened, 0, "capture opened for a bad plan");
        assert_eq!(outcome.muxer_opened, 0, "container opened for a bad plan");
        match outcome.result {
            Err(RecordingError::InvalidPlan(message)) => message,
            other => panic!("expected InvalidPlan, got {other:?}"),
        }
    }

    #[test]
    fn a_gpu_converter_cannot_feed_a_cpu_encoder() {
        let message = invalid_plan_message(start(GPU, Some(FrameStorage::Cpu)));
        assert_eq!(
            message,
            "the converter produces GPU (test) frames but the encoder takes CPU frames"
        );
    }

    #[test]
    fn a_cpu_converter_cannot_feed_a_gpu_encoder() {
        let message = invalid_plan_message(start(FrameStorage::Cpu, Some(GPU)));
        assert_eq!(
            message,
            "the converter produces CPU frames but the encoder takes GPU (test) frames"
        );
    }

    #[test]
    fn gpu_textures_of_another_backend_are_refused() {
        let other = FrameStorage::Gpu { backend: "other" };
        let message = invalid_plan_message(start(GPU, Some(other)));
        assert!(message.contains("GPU (test)") && message.contains("GPU (other)"));
    }

    #[test]
    fn an_encoder_with_the_default_storage_takes_cpu_frames_only() {
        invalid_plan_message(start(GPU, None));

        let outcome = start(FrameStorage::Cpu, None);
        let report = outcome.result.expect("CPU to default").stop().unwrap();
        assert_eq!(report.state, RecordingState::Stopped);
    }

    #[test]
    fn a_container_that_does_not_take_the_video_codec_is_refused_first() {
        let mut webm = plan();
        webm.container = Container::WebM;
        // The storages do not match either: refused on the container, the
        // encoder was never opened to find that out.
        let outcome = start_plan(webm, GPU, Some(FrameStorage::Cpu));
        assert_eq!(outcome.encoder_opened, 0, "encoder opened for a bad plan");
        let message = invalid_plan_message(outcome);
        assert_eq!(
            message,
            "H.264 in WebM: WebM holds AV1, VP8 or VP9 video, not H.264: \
             write Matroska (.mkv) instead"
        );

        let mut mkv = plan();
        mkv.container = Container::Mkv;
        let outcome = start_plan(mkv, GPU, Some(GPU));
        assert_eq!(outcome.muxer_opened, 1, "H.264 goes into Matroska");
        outcome.result.expect("H.264 in MKV").stop().unwrap();
    }

    #[test]
    fn classic_mp4_and_mov_are_refused_and_matroska_starts() {
        for container in [Container::Mp4, Container::Mov] {
            let mut classic = plan();
            classic.container = container;
            let outcome = start_plan(classic, GPU, Some(GPU));
            assert_eq!(outcome.encoder_opened, 0, "encoder opened for {container}");
            let message = invalid_plan_message(outcome);
            println!("{container}: refused: {message}");
            assert_eq!(
                message,
                format!(
                    "a recording cannot be written as {}: such a file is unreadable until it \
                     is finished, so a crash would lose all of it; record to fragmented MP4 \
                     or Matroska (MKV) instead",
                    container.name()
                )
            );
        }
        for container in [Container::FMp4, Container::Mkv] {
            let mut recoverable = plan();
            recoverable.container = container;
            let outcome = start_plan(recoverable, GPU, Some(GPU));
            assert_eq!(outcome.muxer_opened, 1, "{container} opened");
            let report = outcome.result.expect("starts").stop().unwrap();
            println!("{container}: started and stopped {:?}", report.state);
            assert_eq!(report.state, RecordingState::Stopped);
        }
        assert!(Container::WebM.survives_a_crash());
        let refused: Vec<Container> = Container::ALL
            .into_iter()
            .filter(|container| !container.survives_a_crash())
            .collect();
        assert_eq!(refused, [Container::Mp4, Container::Mov]);
    }

    #[test]
    fn the_container_must_take_every_audio_track() {
        use crate::ports::audio_engine::TapId;
        use crate::ports::encoding::AudioCodec;
        use crate::services::recording_audio::AudioTrackPlan;

        let audio = |codecs: &[AudioCodec]| {
            let tracks = codecs
                .iter()
                .map(|&codec| AudioTrackPlan {
                    tap: TapId::Master,
                    name: "track".into(),
                    language: *b"und",
                    default: false,
                    encoder: AudioEncoderConfig {
                        codec,
                        sample_rate: 48_000,
                        channels: 2,
                        bitrate_kbps: 160,
                    },
                    frame_samples: 1024,
                })
                .collect();
            AudioRecordingPlan::new(BackendId::new("test"), tracks)
        };
        let with = |container, codecs: &[AudioCodec]| {
            let mut plan = plan();
            plan.container = container;
            check_container(&plan, Some(&audio(codecs))).map_err(|error| error.to_string())
        };
        assert!(with(Container::FMp4, &[AudioCodec::Aac, AudioCodec::Aac]).is_ok());
        assert!(with(Container::Mkv, &[AudioCodec::Aac, AudioCodec::Opus]).is_ok());
        assert!(with(Container::Mkv, &[AudioCodec::Flac, AudioCodec::Pcm]).is_ok());
        assert_eq!(
            with(Container::FMp4, &[AudioCodec::Aac, AudioCodec::Flac]),
            Err("invalid recording plan: FLAC in fragmented MP4: \
                 the MP4 and QuickTime writers do not write FLAC: write Matroska (.mkv) instead"
                .into())
        );
        assert!(with(Container::FMp4, &[AudioCodec::Aac, AudioCodec::Opus]).is_ok());
        let opus = with(Container::Mov, &[AudioCodec::Opus]).unwrap_err();
        assert!(opus.contains("Opus in QuickTime"), "{opus}");

        let mut av1 = plan();
        av1.container = Container::WebM;
        av1.encoder.codec = VideoCodec::Av1;
        assert!(check_container(&av1, None).is_ok());
        assert!(check_container(&av1, Some(&audio(&[AudioCodec::Opus]))).is_ok());
        let aac = check_container(&av1, Some(&audio(&[AudioCodec::Aac])))
            .unwrap_err()
            .to_string();
        assert!(aac.contains("AAC in WebM"), "{aac}");
    }

    #[test]
    fn start_with_audio_refuses_an_audio_track_the_container_does_not_take() {
        use crate::ports::audio_engine::TapId;
        use crate::ports::encoding::AudioCodec;
        use crate::services::audio_encode_hub::AudioEncodeHub;
        use crate::services::audio_routing::tests::RecordingEngine;
        use crate::services::recording_audio::AudioTrackPlan;

        let audio = |codecs: &[AudioCodec]| {
            let tracks = codecs
                .iter()
                .map(|&codec| AudioTrackPlan {
                    tap: TapId::Master,
                    name: format!("{codec:?}"),
                    language: *b"und",
                    default: false,
                    encoder: AudioEncoderConfig {
                        codec,
                        sample_rate: 48_000,
                        channels: 2,
                        bitrate_kbps: 160,
                    },
                    frame_samples: 1024,
                })
                .collect();
            RecordingAudio {
                plan: AudioRecordingPlan::new(BackendId::new("test"), tracks),
                engine: Arc::new(RecordingEngine::default()),
                hub: Arc::new(AudioEncodeHub::new(Arc::new(StubEncoding::new(None)))),
            }
        };
        let mkv = || {
            let mut plan = plan();
            plan.container = Container::Mkv;
            plan
        };

        let refused = start_with(
            plan(),
            Some(audio(&[AudioCodec::Aac, AudioCodec::Flac])),
            GPU,
            Some(GPU),
        );
        assert_eq!(refused.encoder_opened, 0, "encoder opened for a bad plan");
        assert_eq!(
            invalid_plan_message(refused),
            "FLAC in fragmented MP4: the MP4 and QuickTime writers do not write FLAC: \
             write Matroska (.mkv) instead"
        );

        // Control: codecs Matroska takes pass the check and fail later, on
        // the stand-in audio side, after the video encoder opened.
        let taken = start_with(
            mkv(),
            Some(audio(&[AudioCodec::Aac, AudioCodec::Opus])),
            GPU,
            Some(GPU),
        );
        assert_eq!(taken.encoder_opened, 1);
        assert!(
            !matches!(taken.result, Err(RecordingError::InvalidPlan(_)) | Ok(_)),
            "the stand-in audio side cannot start: {:?}",
            taken.result.as_ref().map(|_| ())
        );
    }

    #[test]
    fn matching_gpu_storage_starts_and_stops_cleanly() {
        let outcome = start(GPU, Some(GPU));
        assert_eq!(outcome.capture_opened, 1);
        assert_eq!(outcome.muxer_opened, 1);
        let report = outcome.result.expect("matching storage").stop().unwrap();
        assert_eq!(report.state, RecordingState::Stopped);
    }
}
