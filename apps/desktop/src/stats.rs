//! The media figures of the Stats panel (`TASK.md` 13.1e.3, ADR-0240,
//! ADR-0267): one [`MediaMetrics`] for the whole run, fed by the real
//! producers, and the reader the panel samples.
//!
//! - The program canvas records its frame time and capture to output
//!   into it as it delivers frames (`recording::system`), and the
//!   Production preview the time from capture to each frame published
//!   (`previews_on`). Each is a fixed-size atomic update.
//! - Every program pipeline that stops hands its report to it once,
//!   whatever output stopped it, through the outputs' hook: its encode
//!   latency, and the frames it lost by stage. A recording on a pipeline
//!   of its own (rav1e) adds its report as it stops (`recording::launch`).
//! - At each sample, about once a second and only while the panel is
//!   drawn, the reader reads the audio engine's underruns, the stream
//!   destinations' bytes sent and frames dropped, and the frames the
//!   running pipelines have lost so far and their encode latency so far
//!   (ADR-0263), the program's and those of the canvases beside it
//!   (ADR-0276). None of these reads waits for an engine or a pipeline
//!   starting or stopping, and none starts anything.
//! - A recording that runs on a pipeline of its own is read with them
//!   ([`own_recordings`], ADR-0349), what its encoder did included
//!   (ADR-0435).
//!
//! The transport bar's meters are completed here too (ADR-0162): the
//! frames the running pipelines have lost so far join the free space the
//! recorder's watch reads.
//!
//! Nothing here samples at launch: wiring only hands closures over.
//! Process CPU, memory and GPU stay with the resource monitor (ADR-0015),
//! which only the Performance panel samples while it is shown.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::capture::VideoCaptureMetricsSnapshot;
use openrecord_application::ports::resources::{
    DroppedFrames, FrameDrops, OutputMeters, OutputSnapshot,
};
use openrecord_application::ports::streaming::StreamStatusPort;
use openrecord_application::services::canvas_loop::PacingStats;
use openrecord_application::services::encode_loop::{EncodeProgress, LatencyHistogram};
use openrecord_application::services::multi_canvas::CanvasOutputs;
use openrecord_application::services::program_output::{
    PipelineNow, PipelineReport, PipelineReports, ProgramOutputs,
};
use openrecord_telemetry::media::video_drops;
use openrecord_telemetry::{MediaMeterReader, MediaMetrics};
use openrecord_ui::UiServices;

use crate::sound::AppAudio;

mod own_recordings;

pub use own_recordings::{own_recordings, OwnRecordings};

/// The media figures of the whole run. Every producer records into this
/// one, so the panel reads one set of figures.
pub fn media_metrics() -> &'static Arc<MediaMetrics> {
    static METRICS: OnceLock<Arc<MediaMetrics>> = OnceLock::new();
    METRICS.get_or_init(|| Arc::new(MediaMetrics::new()))
}

/// Hand the Stats panel the figures of [`media_metrics`], read with the
/// audio engine of `audio`, the destinations of `services`' stream status,
/// the pipeline of `outputs` and those of the canvases `beside` it, and
/// hand the reports of the pipelines they stop to them; the previews draw
/// less often while the pipeline of `outputs` loses frames. The transport bar's
/// meters count the frames all of them lose. Call it once the stream
/// status and the output meters are the real ones.
pub fn with_media_meters(
    services: &mut UiServices,
    audio: &Arc<AppAudio>,
    outputs: &Arc<ProgramOutputs>,
    beside: Option<Arc<dyn CanvasOutputs>>,
) {
    with_meters_of(
        services,
        audio,
        outputs,
        beside,
        Arc::clone(own_recordings()),
    );
}

/// [`with_media_meters`], reading the recordings of `own`.
pub(crate) fn with_meters_of(
    services: &mut UiServices,
    audio: &Arc<AppAudio>,
    outputs: &Arc<ProgramOutputs>,
    beside: Option<Arc<dyn CanvasOutputs>>,
    own: Arc<OwnRecordings>,
) {
    let metrics = Arc::clone(media_metrics());
    feed_stopped_pipelines(outputs, beside.as_deref(), &metrics);
    // The same pipeline's lost frames slow the previews (ADR-0106).
    crate::preview::pressure::program_load().watch(outputs);
    let pipelines = Pipelines {
        program: Arc::clone(outputs),
        beside,
        own,
    };
    services.media_meters = Arc::new(meter_reader(
        metrics,
        audio,
        Arc::clone(&services.stream_status),
        &pipelines,
    ));
    services.output_meters = Arc::new(ProgramMeters {
        recorder: Arc::clone(&services.output_meters),
        pipelines,
    });
}

/// The transport bar's meters (ADR-0162): what `recorder` reads, with the
/// frames the running pipelines have lost so far.
struct ProgramMeters {
    recorder: Arc<dyn OutputMeters>,
    pipelines: Pipelines,
}

impl OutputMeters for ProgramMeters {
    fn sample(&self) -> OutputSnapshot {
        let read = self.recorder.sample();
        OutputSnapshot {
            dropped: read.dropped.or_else(|| self.pipelines.dropped()),
            ..read
        }
    }
}

/// Every pipeline the panel's figures cover.
#[derive(Clone)]
pub(crate) struct Pipelines {
    program: Arc<ProgramOutputs>,
    /// The canvases beside the program, when this build composes them.
    beside: Option<Arc<dyn CanvasOutputs>>,
    /// The recordings on a pipeline of their own.
    own: Arc<OwnRecordings>,
}

impl Pipelines {
    /// The pipeline of `program`, those of the canvases `beside` it and
    /// the recordings on a pipeline of their own.
    pub(crate) fn new(
        program: Arc<ProgramOutputs>,
        beside: Option<Arc<dyn CanvasOutputs>>,
    ) -> Self {
        Self {
            program,
            beside,
            own: Arc::clone(own_recordings()),
        }
    }

    /// What every pipeline does now, the program's first, then the
    /// recordings on their own (ADR-0368); `None` while one is starting or
    /// stopping. Never waits.
    pub(crate) fn now(&self) -> Option<Vec<PipelineNow>> {
        let mut all = self
            .all()
            .iter()
            .map(|outputs| outputs.pipeline_now())
            .collect::<Option<Vec<_>>>()?;
        all.extend(self.own.videos().into_iter().map(|video| PipelineNow {
            recording: true,
            video: Some(video),
            ..PipelineNow::default()
        }));
        Some(all)
    }

    /// The outputs made so far, the program's first. Makes none.
    fn all(&self) -> Vec<Arc<ProgramOutputs>> {
        let beside = self.beside.iter().flat_map(|canvases| canvases.beside());
        std::iter::once(Arc::clone(&self.program))
            .chain(beside)
            .collect()
    }

    /// What the encoder of every pipeline that runs did so far, the
    /// program's first, then the recordings on their own (ADR-0369,
    /// ADR-0435). Never waits.
    pub(crate) fn progress(&self) -> Vec<EncodeProgress> {
        self.all()
            .iter()
            .filter_map(|outputs| outputs.pipeline_encode_progress())
            .chain(self.own.progress())
            .collect()
    }

    /// Whether a recording runs on a pipeline of its own.
    pub(crate) fn any_own(&self) -> bool {
        !self.own.videos().is_empty()
    }

    /// The counters so far of every pipeline that runs.
    pub(crate) fn counters(&self) -> Vec<(VideoCaptureMetricsSnapshot, PacingStats)> {
        let mut running = self.own.counters();
        running.extend(
            self.all()
                .iter()
                .filter_map(|outputs| outputs.pipeline_counters()),
        );
        running
    }

    /// The frames the running pipelines have lost so far, by stage;
    /// `None` when none runs.
    fn drops(&self) -> Option<FrameDrops> {
        self.counters()
            .into_iter()
            // Inputs a busy encoder skipped are counted at the stop.
            .map(|(capture, pacing)| video_drops(&capture, &pacing, 0))
            .reduce(|sum, more| FrameDrops {
                capture: sum.capture.saturating_add(more.capture),
                canvas: sum.canvas.saturating_add(more.canvas),
                encoder: sum.encoder.saturating_add(more.encoder),
                network: sum.network.saturating_add(more.network),
            })
    }

    /// The frames the running pipelines have handled and lost so far;
    /// `None` when none runs.
    fn dropped(&self) -> Option<DroppedFrames> {
        self.counters()
            .into_iter()
            .map(|(capture, pacing)| {
                // Inputs a busy encoder skipped are counted at the stop.
                let lost = video_drops(&capture, &pacing, 0).total();
                DroppedFrames {
                    lost,
                    frames: pacing
                        .frames_presented
                        .saturating_add(pacing.repeats)
                        .saturating_add(lost),
                }
            })
            .reduce(|sum, more| DroppedFrames {
                lost: sum.lost.saturating_add(more.lost),
                frames: sum.frames.saturating_add(more.frames),
            })
    }

    /// The running pipelines' encode latency so far, together; `None`
    /// when none runs.
    fn encode_latency(&self) -> Option<LatencyHistogram> {
        self.all()
            .iter()
            .filter_map(|outputs| outputs.pipeline_encode_latency())
            .chain(self.own.progress().into_iter().map(|done| done.latency))
            .reduce(|mut sum, more| {
                sum.merge(&more);
                sum
            })
    }
}

/// Pictures the previews drew and the window did not show, and frames
/// shown from the card that were read back after all, since the
/// application started: `(0, 0)` where no preview is shown from the card.
pub(crate) fn preview_counts() -> (u64, u64) {
    #[cfg(windows)]
    {
        (
            openrecord_compositor::presents_not_taken(),
            openrecord_compositor::late_reads(),
        )
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

/// What the previews counted, on one line, as a pipeline stops: a
/// benchmark reads from it that a preview shown from the card (ADR-0474)
/// showed every picture it drew.
fn log_preview_counts() {
    let (presents_not_taken, late_reads) = preview_counts();
    tracing::info!(presents_not_taken, late_reads, "preview counts");
}

/// Add the report of every pipeline `outputs` and the canvases `beside`
/// stop to `metrics`, once.
fn feed_stopped_pipelines(
    outputs: &ProgramOutputs,
    beside: Option<&dyn CanvasOutputs>,
    metrics: &Arc<MediaMetrics>,
) {
    let metrics = Arc::clone(metrics);
    let hook: Arc<PipelineReports> = Arc::new(move |report: &PipelineReport| {
        metrics.observe_pipeline(report);
        log_preview_counts();
    });
    let hooked = outputs.on_pipeline_stopped(Arc::clone(&hook))
        & beside.is_none_or(|canvases| canvases.on_pipelines_stopped(hook));
    if !hooked {
        tracing::warn!(
            "the program pipelines already report elsewhere; the Stats panel misses them"
        );
    }
}

/// The reader of `metrics` that first reads, at each sample, the
/// underruns of `audio`'s engine (nothing while it starts, never
/// waiting), what the destinations `streams` reports sent and dropped,
/// and the frames lost and the encode latency so far of the running
/// `pipelines`.
fn meter_reader(
    metrics: Arc<MediaMetrics>,
    audio: &Arc<AppAudio>,
    streams: Arc<dyn StreamStatusPort>,
    pipelines: &Pipelines,
) -> MediaMeterReader {
    let audio = Arc::clone(audio);
    let (losing, encoding) = (pipelines.clone(), pipelines.clone());
    MediaMeterReader::new(metrics)
        .with_audio(Arc::new(move || {
            let engine = audio.engine(Duration::ZERO).ok()?;
            Some(AudioEnginePort::metrics(&*engine))
        }))
        .with_streams(Arc::new(move || streams.statuses()))
        .with_live_video(Arc::new(move || losing.drops()))
        .with_live_encode(Arc::new(move || encoding.encode_latency()))
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
