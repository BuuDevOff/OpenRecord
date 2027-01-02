//! The program pipeline's lost frames slow the previews (TASK.md 4.9,
//! ADR-0106).
//!
//! The previews are for the user's eyes only; Record and Go Live write
//! files and streams. While the running program pipeline loses frames,
//! [`ProgramLoad`] raises the pressure the previews' throttles read, so
//! they draw less often and leave the pipeline its budget: a
//! [`PressureGauge`] over its running totals of frames delivered and lost.
//!
//! Nothing runs on a thread of its own and nothing is read at launch.
//! The totals are read before a preview draws, at most every
//! [`READ_EVERY`], without waiting for the pipeline (a start or a stop
//! holding it reads as no pipeline). Until the program is handed over
//! ([`ProgramLoad::watch`]), and while no pipeline runs, the pressure is
//! normal.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use openrecord_application::ports::compositor::{CompositorError, Scene};
use openrecord_application::ports::program::{PreviewRenderer, RenderOutput, Rendered};
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_compositor::{GaugeConfig, PressureGauge, PreviewPressure, PreviewPressureSignal};
use openrecord_media_core::{MediaClock, VideoFrame};
use openrecord_telemetry::media::video_drops;

/// How often the pipeline's totals are read, at most.
pub(crate) const READ_EVERY: Duration = Duration::from_millis(250);

/// Reads the running pipeline's frames delivered to the encoder and
/// frames lost on the way, both since it started; `None` when none runs.
pub(crate) type Totals = Box<dyn Fn() -> Option<(u64, u64)> + Send + Sync>;

/// The load of the program pipeline, as the previews' throttles read it.
pub(crate) struct ProgramLoad {
    totals: OnceLock<Totals>,
    signal: PreviewPressureSignal,
    gauge: Mutex<Reading>,
}

/// The gauge, and when the totals were last read.
struct Reading {
    gauge: PressureGauge,
    read_at: Option<Duration>,
}

impl ProgramLoad {
    /// A load at normal pressure, reading nothing until
    /// [`watch`](Self::watch) hands it a program.
    pub(crate) fn new() -> Self {
        Self {
            totals: OnceLock::new(),
            signal: PreviewPressureSignal::new(),
            gauge: Mutex::new(Reading {
                gauge: PressureGauge::new(GaugeConfig::DEFAULT),
                read_at: None,
            }),
        }
    }

    /// Read the pipelines `outputs` runs: the frames presented or repeated
    /// to the encoder, and those the capture queue and the canvas lost.
    /// Only the first program handed over is read.
    pub(crate) fn watch(&self, outputs: &Arc<ProgramOutputs>) {
        let outputs = Arc::clone(outputs);
        self.watch_totals(Box::new(move || {
            let (capture, pacing) = outputs.pipeline_counters()?;
            let delivered = pacing.frames_presented.saturating_add(pacing.repeats);
            // Inputs a busy encoder skipped are counted at the stop.
            Some((delivered, video_drops(&capture, &pacing, 0).total()))
        }));
    }

    /// Read `totals`; only the first one handed over is read.
    pub(crate) fn watch_totals(&self, totals: Totals) {
        if self.totals.set(totals).is_err() {
            tracing::debug!("the previews already read a program's load");
        }
    }

    /// Whether a program is read.
    #[cfg(test)]
    pub(crate) fn watching(&self) -> bool {
        self.totals.get().is_some()
    }

    /// The pressure the previews' throttles read.
    pub(crate) fn signal(&self) -> PreviewPressureSignal {
        self.signal.clone()
    }

    /// Read the totals at `now`, unless they were read less than
    /// [`READ_EVERY`] ago, and set the pressure from them.
    fn update(&self, now: Duration) {
        let Some(totals) = self.totals.get() else {
            return;
        };
        let mut reading = self.gauge.lock().unwrap_or_else(PoisonError::into_inner);
        if reading
            .read_at
            .is_some_and(|at| now.saturating_sub(at) < READ_EVERY)
        {
            return;
        }
        reading.read_at = Some(now);
        let level = if let Some((delivered, lost)) = totals() {
            reading.gauge.observe(now, delivered, lost)
        } else {
            // No pipeline: the next one starts from a calm gauge.
            reading.gauge = PressureGauge::new(GaugeConfig::DEFAULT);
            PreviewPressure::Normal
        };
        self.signal.set(level);
    }
}

/// The load of the app's program, read by every preview.
pub(crate) fn program_load() -> &'static Arc<ProgramLoad> {
    static LOAD: OnceLock<Arc<ProgramLoad>> = OnceLock::new();
    LOAD.get_or_init(|| Arc::new(ProgramLoad::new()))
}

/// A preview renderer that brings the pressure of `load` up to date
/// before each draw request, so the throttle inside it reads it.
pub(crate) struct UnderLoad {
    inner: Arc<dyn PreviewRenderer>,
    load: Arc<ProgramLoad>,
    clock: Arc<dyn MediaClock>,
}

impl UnderLoad {
    /// `inner` under the pressure of `load`, read on `clock`.
    pub(crate) fn new(
        inner: Arc<dyn PreviewRenderer>,
        load: Arc<ProgramLoad>,
        clock: Arc<dyn MediaClock>,
    ) -> Self {
        Self { inner, load, clock }
    }

    /// Bring the pressure up to date.
    fn read_load(&self) {
        let nanos = self.clock.now().as_nanos().unwrap_or(0);
        self.load
            .update(Duration::from_nanos(u64::try_from(nanos).unwrap_or(0)));
    }
}

impl UnderLoad {
    /// A frame of either kind ([`RenderOutput`]), drawn the same way.
    fn drawn<R: RenderOutput>(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<R, CompositorError> {
        self.read_load();
        R::draw(&*self.inner, scene, sources, width, height)
    }
}

impl PreviewRenderer for UnderLoad {
    fn paced_at(&self, interval: Duration) {
        self.inner.paced_at(interval);
    }

    fn admits(&self, changed: bool) -> bool {
        self.read_load();
        self.inner.admits(changed)
    }

    fn render(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, CompositorError> {
        self.drawn(scene, sources, width, height)
    }

    fn render_kept(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<Rendered, CompositorError> {
        self.drawn(scene, sources, width, height)
    }

    fn rest(&self) {
        self.inner.rest();
    }
}

#[cfg(test)]
#[path = "pressure_tests.rs"]
mod tests;
