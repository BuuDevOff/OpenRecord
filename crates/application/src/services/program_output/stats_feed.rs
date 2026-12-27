//! What the Stats panel reads of the program pipeline (ADR-0240,
//! ADR-0267): the report of every pipeline that stops, handed once to a
//! hook the composition root sets, and the running pipeline's capture
//! and pacing counters, read without waiting.
//!
//! Every stop of a [`ProgramPipeline`] made by [`ProgramOutputs`] goes
//! through [`StoppedPipelines::stop`]: a recording's stop, a stream's, a
//! start that failed and stopped the pipeline it started, and a pipeline
//! that ended on its own and is replaced. Each report reaches the hook
//! once, whether or not a recording's report carries it as well, so the
//! hook is the one place that adds a pipeline's figures.

use std::sync::{Arc, OnceLock, TryLockError};

use openrecord_domain::recording::RecordingState;

use super::{PipelineReport, ProgramOutputs, ProgramPipeline};
use crate::ports::capture::VideoCaptureMetricsSnapshot;
use crate::ports::performance_reports::EncodedVideo;
use crate::services::canvas_loop::PacingStats;
use crate::services::encode_loop::{EncodeProgress, LatencyHistogram};

/// Takes the report of a stopped pipeline. Called on the thread that
/// stops it, while the outputs are held: it must not call back into the
/// [`ProgramOutputs`], and should only add the figures up.
pub type PipelineReports = dyn Fn(&PipelineReport) + Send + Sync;

/// Where the reports of stopped pipelines go.
#[derive(Default)]
pub(super) struct StoppedPipelines {
    hook: OnceLock<Arc<PipelineReports>>,
}

impl StoppedPipelines {
    /// Stop `pipeline` (blocks while it drains) and hand its report to
    /// the hook, when one is set.
    pub(super) fn stop(&self, pipeline: ProgramPipeline) -> PipelineReport {
        let report = pipeline.stop();
        if let Some(hook) = self.hook.get() {
            hook(&report);
        }
        report
    }
}

/// What the program pipeline does now, read in one go (ADR-0368).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineNow {
    /// A recording is attached.
    pub recording: bool,
    /// A stream is attached.
    pub streaming: bool,
    /// The recording is paused.
    pub paused: bool,
    /// What the running pipeline encodes; `None` when none runs.
    pub video: Option<EncodedVideo>,
}

impl ProgramOutputs {
    /// What the pipeline does now; `None` while a start, a stop or a rate
    /// switch holds the outputs. Never waits and never starts a pipeline.
    #[must_use]
    pub fn pipeline_now(&self) -> Option<PipelineNow> {
        let outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        Some(PipelineNow {
            recording: outputs.recording.is_some(),
            streaming: outputs.stream.is_some(),
            paused: outputs
                .recording
                .as_ref()
                .is_some_and(|recording| recording.session.state() == RecordingState::Paused),
            video: outputs
                .pipeline
                .as_ref()
                .filter(|pipeline| pipeline.is_running())
                .map(|pipeline| pipeline.encoded.clone()),
        })
    }

    /// Hand the report of every pipeline that stops from now on to
    /// `hook`, once each (ADR-0267). Only the first hook is kept: returns
    /// whether this one was.
    pub fn on_pipeline_stopped(&self, hook: Arc<PipelineReports>) -> bool {
        self.stopped.hook.set(hook).is_ok()
    }

    /// The running pipeline's capture counters and its canvas pacer's
    /// counters so far, for the frames it lost by stage (ADR-0240);
    /// `None` when none runs, or while a start, a stop or a rate switch
    /// holds the outputs. Never waits and never starts a pipeline.
    #[must_use]
    pub fn pipeline_counters(&self) -> Option<(VideoCaptureMetricsSnapshot, PacingStats)> {
        let outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        outputs
            .pipeline
            .as_ref()
            .filter(|pipeline| pipeline.is_running())
            .map(|pipeline| (pipeline.capture_metrics(), pipeline.pacing_metrics()))
    }

    /// The running pipeline's encode latency so far (ADR-0263), for the
    /// Stats panel to add to that of the stopped ones; `None` when none
    /// runs, or while a start, a stop or a rate switch holds the outputs,
    /// so a stopping pipeline is never counted twice. Never waits.
    #[must_use]
    pub fn pipeline_encode_latency(&self) -> Option<LatencyHistogram> {
        let outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        outputs
            .pipeline
            .as_ref()
            .filter(|pipeline| pipeline.is_running())
            .map(ProgramPipeline::encode_latency)
    }

    /// Everything the running pipeline's encoder did so far (ADR-0369);
    /// `None` as for [`Self::pipeline_encode_latency`]. Never waits.
    #[must_use]
    pub fn pipeline_encode_progress(&self) -> Option<EncodeProgress> {
        let outputs = match self.outputs.try_lock() {
            Ok(outputs) => outputs,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        outputs
            .pipeline
            .as_ref()
            .filter(|pipeline| pipeline.is_running())
            .map(ProgramPipeline::encode_progress)
    }
}
