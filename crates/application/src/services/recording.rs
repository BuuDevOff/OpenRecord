//! Recording use case: capture → convert → encode → mux into a file
//! (ADR-0011).
//!
//! Two pipeline threads run per recording: the encode loop (converting
//! each captured frame onto the canvas, then encoding it) and the mux loop.
//! The capture backend owns its own producer. The domain
//! [`RecordingSession`] tracks the lifecycle and the recorded duration.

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
use crate::ports::compositor::FrameConverter;
use crate::ports::encoding::{BackendId, EncoderError, EncodingPort, VideoEncoderConfig};
use crate::ports::muxing::{
    Container, MuxError, MuxSink, MuxingPort, TrackConfig, VideoTrackConfig,
};
use crate::services::encode_loop::{
    spawn_encode_loop, ConvertingVideoSession, EncodeLoopExit, EncodeLoopReport,
};
use crate::services::mux_loop::{spawn_mux_loop, MuxLoopExit, MuxLoopReport};

/// Timescale of recorded video tracks: the customary 90 kHz, which
/// represents capture timestamps to about 11 µs.
pub const RECORDING_TIMESCALE: u32 = 90_000;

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
    /// the converter's canvas.
    pub encoder: VideoEncoderConfig,
    /// Container to write.
    pub container: Container,
    /// Capacity of the queue between the encoder and the muxer.
    pub packet_queue_capacity: usize,
    /// How long [`Recording::stop`] waits for the pipeline to drain before
    /// cancelling it.
    pub drain_timeout: Duration,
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
    encode: JoinHandle<EncodeLoopReport>,
    mux: JoinHandle<MuxLoopReport>,
    canceller: Canceller,
    drain_timeout: Duration,
}

impl Recording {
    /// Open every stage of `plan`, start the pipeline threads, then start
    /// capturing. Frames are converted by `converter` onto its canvas and
    /// the container is written into `sink`.
    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        plan: RecordingPlan,
        clock: Arc<dyn MediaClock>,
        capture_port: &dyn VideoCapturePort,
        encoding_port: &dyn EncodingPort,
        converter: Box<dyn FrameConverter>,
        muxing_port: &dyn MuxingPort,
        sink: MuxSink,
    ) -> Result<Self, RecordingError> {
        let canvas = converter.canvas();
        let encoder = &plan.encoder;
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
        if plan.packet_queue_capacity == 0 {
            return Err(RecordingError::InvalidPlan(
                "packet queue capacity must be at least 1".into(),
            ));
        }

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
        let writer = muxing_port.open(plan.container, vec![TrackConfig::Video(track)], sink)?;
        let VideoCaptureOpenResult {
            session: mut capture,
            frames,
            events,
        } = capture_port
            .open(&plan.source, plan.capture.clone())
            .await?;

        let (packets_tx, packets_rx) = bounded(plan.packet_queue_capacity);
        let (canceller, token) = cancellation_pair();
        let encode = spawn_encode_loop(
            "openrecord-encode",
            ConvertingVideoSession::new(converter, encoder),
            frames,
            packets_tx,
            token.clone(),
        )
        .map_err(|error| RecordingError::Thread(error.to_string()))?;
        let mux = spawn_mux_loop("openrecord-mux", writer, 0, packets_rx, token)
            .map_err(|error| RecordingError::Thread(error.to_string()))?;

        if let Err(error) = capture.start() {
            canceller.cancel();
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
        // encoder drains the queue, flushes, and the drain cascades down.
        let stopped = self.capture.stop();
        let capture = self.capture.metrics();
        drop(self.capture);

        let deadline = Instant::now() + self.drain_timeout;
        while !(self.encode.is_finished() && self.mux.is_finished()) {
            if Instant::now() >= deadline {
                warn!("recording pipeline did not drain in time, cancelling");
                self.canceller.cancel();
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let encode = self
            .encode
            .join()
            .map_err(|_| RecordingError::Thread("encode thread panicked".into()))?;
        let mux = self
            .mux
            .join()
            .map_err(|_| RecordingError::Thread("mux thread panicked".into()))?;

        let healthy = stopped.is_ok()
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
            encode,
            mux,
        })
    }
}
