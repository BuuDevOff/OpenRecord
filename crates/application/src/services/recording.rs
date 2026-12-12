//! Recording use case: capture → canvas → encode → mux into a file
//! (ADR-0011, ADR-0012).
//!
//! Three pipeline threads run per recording: the canvas loop (pacing
//! captured frames onto a constant-rate grid and converting them onto the
//! canvas), the encode loop and the mux loop. The capture backend owns its
//! own producer. The domain [`RecordingSession`] tracks the lifecycle and
//! the recorded duration.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver};
use openrecord_domain::ids::RecordingSessionId;
use openrecord_domain::recording::{RecordingCommand, RecordingSession, RecordingState};
use openrecord_domain::DomainError;
use openrecord_media_core::MediaClock;
use thiserror::Error;
use tracing::{info, warn};

use crate::cancellation::{cancellation_pair, Canceller};
use crate::ports::capture::{
    CaptureError, CaptureEvent, VideoCaptureConfig, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor,
};
use crate::ports::compositor::{CanvasFormat, FrameConverter};
use crate::ports::encoding::{BackendId, EncoderError, EncodingPort, VideoEncoderConfig};
use crate::ports::muxing::{
    Container, MuxError, MuxSink, MuxingPort, TrackConfig, VideoTrackConfig,
};
use crate::ports::recovery::RecoveryJournal;
use crate::services::canvas_loop::{CanvasLoop, CanvasLoopExit, CanvasLoopReport, PacingConfig};
use crate::services::encode_loop::{spawn_encode_loop, EncodeLoopExit, EncodeLoopReport};
use crate::services::mux_loop::{
    spawn_mux_loop, Durability, MuxLoopExit, MuxLoopReport, SyncPolicy,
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
}

/// A running recording.
#[derive(Debug)]
pub struct Recording {
    session: RecordingSession,
    clock: Arc<dyn MediaClock>,
    capture: Box<dyn VideoCaptureSession>,
    events: Receiver<CaptureEvent>,
    canvas: JoinHandle<CanvasLoopReport>,
    encode: JoinHandle<EncodeLoopReport>,
    mux: JoinHandle<MuxLoopReport>,
    canceller: Canceller,
    drain_timeout: Duration,
}

impl Recording {
    /// Open every stage of `plan`, start the pipeline threads, then start
    /// capturing. Frames are converted by `converter` onto its canvas and
    /// the container is written into `output`.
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
        plan.validate(&converter.canvas())?;

        let mut session = RecordingSession::new(plan.id, plan.title.clone());
        session.apply(RecordingCommand::Start, clock.now())?;

        let encoder = encoding_port
            .open_video_encoder(&plan.encoder_backend, plan.encoder.clone())
            .await?;
        let track = VideoTrackConfig {
            codec: plan.encoder.codec,
            width: plan.encoder.width,
            height: plan.encoder.height,
            frame_rate: plan.encoder.frame_rate,
            timescale: RECORDING_TIMESCALE,
            codec_config: encoder.codec_config(),
            color_space: plan.encoder.color_space,
        };
        let RecordingOutput { sink, journal } = output;
        let writer = muxing_port.open(plan.container, vec![TrackConfig::Video(track)], sink)?;
        let VideoCaptureOpenResult {
            session: mut capture,
            frames,
            events,
        } = capture_port
            .open(&plan.source, plan.capture.clone())
            .await?;

        let thread_error = |error: std::io::Error| RecordingError::Thread(error.to_string());
        let (canvas_tx, canvas_rx) = bounded(CANVAS_QUEUE_CAPACITY);
        let (packets_tx, packets_rx) = bounded(plan.packet_queue_capacity);
        let (canceller, token) = cancellation_pair();
        let canvas = CanvasLoop {
            converter,
            pacing: PacingConfig {
                rate: plan.encoder.frame_rate,
                repeat_after: plan.repeat_after,
            },
            clock: Arc::clone(&clock),
            input: frames,
            output: canvas_tx,
            cancel: token.clone(),
        }
        .spawn("openrecord-canvas")
        .map_err(thread_error)?;
        let encode = spawn_encode_loop(
            "openrecord-encode",
            encoder,
            canvas_rx,
            packets_tx,
            token.clone(),
        )
        .map_err(thread_error)?;
        let durability = Durability {
            policy: plan.sync_policy,
            journal,
        };
        let mux = spawn_mux_loop("openrecord-mux", writer, 0, packets_rx, durability, token)
            .map_err(thread_error)?;

        if let Err(error) = capture.start() {
            canceller.cancel();
            let _ = canvas.join();
            let _ = encode.join();
            let _ = mux.join();
            return Err(error.into());
        }
        session.apply(RecordingCommand::Started, clock.now())?;
        info!(title = %plan.title, source = %plan.source.id, "recording started");
        Ok(Self {
            session,
            clock,
            capture,
            events,
            canvas,
            encode,
            mux,
            canceller,
            drain_timeout: plan.drain_timeout,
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

    /// Time recorded so far, pauses excluded.
    pub fn recorded(&self) -> Result<Duration, DomainError> {
        self.session.recorded_duration(self.clock.now())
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
        let stopped = self.capture.stop();
        let capture = self.capture.metrics();
        drop(self.capture);

        let deadline = Instant::now() + self.drain_timeout;
        while !(self.canvas.is_finished() && self.encode.is_finished() && self.mux.is_finished()) {
            if Instant::now() >= deadline {
                warn!("recording pipeline did not drain in time, cancelling");
                self.canceller.cancel();
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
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

        let healthy = stopped.is_ok()
            && matches!(canvas.exit, CanvasLoopExit::InputClosed)
            && matches!(encode.exit, EncodeLoopExit::InputClosed)
            && matches!(mux.exit, MuxLoopExit::Finished(_));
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
        })
    }
}
