//! The media figures of the Stats panel (`TASK.md` 13.1e.3, ADR-0240,
//! ADR-0267): one [`MediaMetrics`] for the whole run, fed by the real
//! producers, and the reader the panel samples.
//!
//! - The program canvas records its frame time and capture to output
//!   into it as it delivers frames (`recording::windows`), and the
//!   Production preview the time from capture to each frame published
//!   (`with_program_preview`). Each is a fixed-size atomic update.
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
//!
//! Nothing here samples at launch: wiring only hands closures over.
//! Process CPU, memory and GPU stay with the resource monitor (ADR-0015),
//! which only the Performance panel samples while it is shown.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::resources::FrameDrops;
use openrecord_application::ports::streaming::StreamStatusPort;
use openrecord_application::services::encode_loop::LatencyHistogram;
use openrecord_application::services::multi_canvas::CanvasOutputs;
use openrecord_application::services::program_output::{
    PipelineReport, PipelineReports, ProgramOutputs,
};
use openrecord_telemetry::media::video_drops;
use openrecord_telemetry::{MediaMeterReader, MediaMetrics};
use openrecord_ui::UiServices;

use crate::sound::AppAudio;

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
/// less often while the pipeline of `outputs` loses frames. Call it once
/// the stream status is the real one.
pub fn with_media_meters(
    services: &mut UiServices,
    audio: &Arc<AppAudio>,
    outputs: &Arc<ProgramOutputs>,
    beside: Option<Arc<dyn CanvasOutputs>>,
) {
    let metrics = Arc::clone(media_metrics());
    feed_stopped_pipelines(outputs, beside.as_deref(), &metrics);
    // The same pipeline's lost frames slow the previews (ADR-0106).
    crate::preview::pressure::program_load().watch(outputs);
    services.media_meters = Arc::new(meter_reader(
        metrics,
        audio,
        Arc::clone(&services.stream_status),
        &Pipelines {
            program: Arc::clone(outputs),
            beside,
        },
    ));
}

/// Every pipeline the panel's figures cover.
#[derive(Clone)]
struct Pipelines {
    program: Arc<ProgramOutputs>,
    /// The canvases beside the program, when this build composes them.
    beside: Option<Arc<dyn CanvasOutputs>>,
}

impl Pipelines {
    /// The outputs made so far, the program's first. Makes none.
    fn all(&self) -> Vec<Arc<ProgramOutputs>> {
        let beside = self.beside.iter().flat_map(|canvases| canvases.beside());
        std::iter::once(Arc::clone(&self.program))
            .chain(beside)
            .collect()
    }

    /// The frames the running pipelines have lost so far, by stage;
    /// `None` when none runs.
    fn drops(&self) -> Option<FrameDrops> {
        self.all()
            .iter()
            .filter_map(|outputs| outputs.pipeline_counters())
            // Inputs a busy encoder skipped are counted at the stop.
            .map(|(capture, pacing)| video_drops(&capture, &pacing, 0))
            .reduce(|sum, more| FrameDrops {
                capture: sum.capture.saturating_add(more.capture),
                canvas: sum.canvas.saturating_add(more.canvas),
                encoder: sum.encoder.saturating_add(more.encoder),
                network: sum.network.saturating_add(more.network),
            })
    }

    /// The running pipelines' encode latency so far, together; `None`
    /// when none runs.
    fn encode_latency(&self) -> Option<LatencyHistogram> {
        self.all()
            .iter()
            .filter_map(|outputs| outputs.pipeline_encode_latency())
            .reduce(|mut sum, more| {
                sum.merge(&more);
                sum
            })
    }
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
