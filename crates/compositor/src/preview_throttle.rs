//! Preview throttling under load (`TASK.md` 4.9, ADR-0106).
//!
//! The program preview is for the user's eyes only: recordings, streams
//! and the program output never depend on it (ADR-0028). When drawing it
//! costs too much of the frame interval, or when the pipeline that does
//! write files is under pressure, the preview should draw less often so
//! that the work that matters keeps its budget.
//!
//! - [`PreviewThrottle`] is the policy, a pure state machine fed with the
//!   time and the measured render times. It draws one request in
//!   `stride`: the stride rises by one when the render's share of the time
//!   between drawn frames stays above [`ThrottleConfig::high_load`], and
//!   falls by one when the render would stay under
//!   [`ThrottleConfig::low_load`] of the shorter spacing for
//!   [`ThrottleConfig::lower_after`]. Past four, which only a fast
//!   preview reaches, it moves by several at once. A [`PreviewPressure`]
//!   set from outside raises the floor of the stride. All of it is counted
//!   in frames of the preview's own rate, which the preview says and may
//!   change ([`PreviewRenderer::paced_at`], ADR-0372).
//! - [`ThrottledPreviewRenderer`] applies it to any [`PreviewRenderer`]:
//!   a request it skips returns the frame drawn last, so the preview keeps
//!   its picture. A changed scene or size is always drawn, so an edit
//!   shows at once. A caller that asks first
//!   ([`PreviewRenderer::admits`]) is told instead, before it filters the
//!   sources, and asks again: the last change of a source is drawn too.
//! - [`PressureGauge`] turns the running totals of a pipeline that writes
//!   files (frames delivered and frames lost, as `lost_frames` in the
//!   telemetry counts them) into a [`PreviewPressure`].
//!
//! A hidden, covered or minimised preview is not drawn at all: the preview
//! stage stops the preview (ADR-0034), so this module handles only the
//! load of a preview that is seen.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_application::ports::compositor::{CompositorError, Scene};
use openrecord_application::ports::program::{PreviewRenderer, RenderOutput, Rendered};
use openrecord_media_core::{MediaClock, VideoFrame};
use tracing::debug;

/// Load of the pipeline outside the preview, set by whoever watches it
/// (the encoder's or the canvas's counters).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum PreviewPressure {
    /// The preview may draw at its full rate.
    #[default]
    Normal,
    /// The pipeline is behind: the preview draws at most every other
    /// request.
    High,
    /// The pipeline is dropping frames: the preview draws one request in
    /// four.
    Critical,
}

impl PreviewPressure {
    fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Normal,
            1 => Self::High,
            _ => Self::Critical,
        }
    }

    fn as_u8(self) -> u8 {
        match self {
            Self::Normal => 0,
            Self::High => 1,
            Self::Critical => 2,
        }
    }
}

/// A [`PreviewPressure`] shared between the code that measures the load
/// and the preview. Clones share the same value.
#[derive(Debug, Clone, Default)]
pub struct PreviewPressureSignal(Arc<AtomicU8>);

impl PreviewPressureSignal {
    /// A signal at [`PreviewPressure::Normal`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the pressure.
    pub fn set(&self, pressure: PreviewPressure) {
        self.0.store(pressure.as_u8(), Ordering::Relaxed);
    }

    /// The pressure now.
    #[must_use]
    pub fn get(&self) -> PreviewPressure {
        PreviewPressure::from_u8(self.0.load(Ordering::Relaxed))
    }
}

/// The stride under [`PreviewPressure::Critical`].
const FEW: u32 = 4;

/// Drawing that takes too long may space the frames at least this far
/// apart, whatever the rate: four frames at 30 a second. Four frames at 240
/// are 17 ms, which would leave a slow renderer drawing all the time.
const LONGEST_SPACING: Duration = Duration::from_millis(133);

/// The longest stride of a preview drawn every `frame_interval`: a quarter
/// of its rate, or [`LONGEST_SPACING`] when that is longer.
fn longest_stride(frame_interval: Duration) -> u32 {
    let nanos = frame_interval.as_nanos().max(1);
    u32::try_from(LONGEST_SPACING.as_nanos().div_ceil(nanos))
        .unwrap_or(u32::MAX)
        .clamp(FEW, 1_000)
}

/// How [`PreviewThrottle`] decides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThrottleConfig {
    /// Time between two requests of the preview: one frame at its rate.
    pub frame_interval: Duration,
    /// Slowest rate drawing that takes too long leads to: one request drawn
    /// in `max_stride`. At least 1.
    pub max_stride: u32,
    /// The stride rises when the smoothed render time exceeds this share
    /// of the time between drawn frames.
    pub high_load: f64,
    /// The stride falls when the smoothed render time would stay under
    /// this share of the time between drawn frames at the next lower
    /// stride.
    pub low_load: f64,
    /// Renders in a row over `high_load` before the stride rises.
    pub raise_after: u32,
    /// How long the render must stay under `low_load` before the stride
    /// falls by one.
    pub lower_after: Duration,
}

impl ThrottleConfig {
    /// The defaults for a preview drawn every `frame_interval`: down to a
    /// quarter of its rate, or to one frame every 133 ms when that is
    /// slower, rising over 75 % of the time between drawn
    /// frames for three renders, falling after two seconds under 50 %.
    #[must_use]
    pub fn for_interval(frame_interval: Duration) -> Self {
        Self {
            frame_interval,
            max_stride: longest_stride(frame_interval),
            high_load: 0.75,
            low_load: 0.5,
            raise_after: 3,
            lower_after: Duration::from_secs(2),
        }
    }
}

/// Counters of a [`PreviewThrottle`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThrottleStats {
    /// Requests seen.
    pub requests: u64,
    /// Requests drawn.
    pub drawn: u64,
    /// Requests answered with the frame drawn last.
    pub skipped: u64,
    /// Times the stride rose.
    pub raised: u64,
    /// Times the stride fell.
    pub lowered: u64,
}

/// The throttling policy (see the module documentation). It has no clock
/// of its own: `now` is the time since any fixed origin on a monotonic
/// clock.
#[derive(Debug, Clone)]
pub struct PreviewThrottle {
    config: ThrottleConfig,
    /// The stride the measured load asks for.
    stride: u32,
    /// Smoothed render time.
    smoothed: Option<Duration>,
    /// What the render before took.
    before: Option<Duration>,
    /// Renders measured.
    renders: u32,
    /// Renders in a row over `high_load`.
    over: u32,
    /// Since when the render stays under `low_load`.
    calm_since: Option<Duration>,
    /// When the last drawn request came.
    last_draw: Option<Duration>,
    stats: ThrottleStats,
}

impl PreviewThrottle {
    /// A throttle at full rate.
    #[must_use]
    pub fn new(config: ThrottleConfig) -> Self {
        Self {
            config: ThrottleConfig {
                max_stride: config.max_stride.max(1),
                ..config
            },
            stride: 1,
            smoothed: None,
            before: None,
            renders: 0,
            over: 0,
            calm_since: None,
            last_draw: None,
            stats: ThrottleStats::default(),
        }
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> ThrottleStats {
        self.stats
    }

    /// The preview is drawn every `frame_interval` from now on: at its full
    /// rate again, its load measured against the new interval.
    pub fn set_interval(&mut self, frame_interval: Duration) {
        if frame_interval == self.config.frame_interval {
            return;
        }
        self.config.frame_interval = frame_interval;
        self.config.max_stride = longest_stride(frame_interval);
        self.stride = 1;
        self.over = 0;
        self.calm_since = None;
    }

    /// The smoothed render time, once a render was measured.
    #[must_use]
    pub fn smoothed_render(&self) -> Option<Duration> {
        self.smoothed
    }

    /// One request drawn in this many under `pressure`: the stride the
    /// load asks for, raised to the floor the pressure sets.
    #[must_use]
    pub fn stride(&self, pressure: PreviewPressure) -> u32 {
        let floor = match pressure {
            PreviewPressure::Normal => 1,
            PreviewPressure::High => 2,
            PreviewPressure::Critical => FEW,
        };
        self.stride.max(floor).min(self.config.max_stride)
    }

    /// A request came at `now`: whether to draw it. `forced` draws it
    /// whatever the stride (a changed scene or size). A drawn request
    /// should be followed by [`record_render`](Self::record_render).
    pub fn admit(&mut self, now: Duration, pressure: PreviewPressure, forced: bool) -> bool {
        self.stats.requests += 1;
        let stride = self.stride(pressure);
        // Requests come one interval apart, give or take the loop's
        // jitter: half an interval of slack keeps one drawn in `stride`.
        let spacing = self
            .config
            .frame_interval
            .saturating_mul(stride)
            .saturating_sub(self.config.frame_interval / 2);
        let due = match self.last_draw {
            None => true,
            Some(last) => stride <= 1 || now.saturating_sub(last) >= spacing,
        };
        if forced || due {
            self.stats.drawn += 1;
            self.last_draw = Some(now);
            true
        } else {
            self.stats.skipped += 1;
            false
        }
    }

    /// A drawn request took `render`, measured at `now`. One that is long
    /// alone is not the load: the first makes the graphics device and its
    /// programs, up to a second (seen on macOS).
    pub fn record_render(&mut self, render: Duration, now: Duration) {
        let sample = self.before.map_or(render, |before| render.min(before));
        self.before = Some(render);
        self.renders = self.renders.saturating_add(1);
        let smoothed = match self.smoothed {
            Some(previous) if self.renders > 2 => (previous.saturating_mul(3) + sample) / 4,
            // The second takes the place of the first.
            _ => sample,
        };
        self.smoothed = Some(smoothed);
        let interval = self.config.frame_interval.as_secs_f64();
        if interval <= 0.0 {
            return;
        }
        let cost = smoothed.as_secs_f64();
        let share = cost / (interval * f64::from(self.stride));
        if share > self.config.high_load {
            self.calm_since = None;
            self.over += 1;
            if self.over >= self.config.raise_after && self.stride < self.config.max_stride {
                // One more up to four; half as many again past them.
                self.stride = (self.stride + (self.stride / 2).max(1)).min(self.config.max_stride);
                self.over = 0;
                self.stats.raised += 1;
                debug!(
                    stride = self.stride,
                    render_us = smoothed.as_micros(),
                    "the program preview draws less often"
                );
            }
            return;
        }
        self.over = 0;
        // One less up to five; a third less past them.
        let lower = self.stride - (self.stride / 3).max(1);
        if lower == 0 || cost / (interval * f64::from(lower)) >= self.config.low_load {
            self.calm_since = None;
            return;
        }
        let since = *self.calm_since.get_or_insert(now);
        if now.saturating_sub(since) >= self.config.lower_after {
            self.stride = lower;
            self.calm_since = Some(now);
            self.stats.lowered += 1;
            debug!(
                stride = self.stride,
                render_us = smoothed.as_micros(),
                "the program preview draws more often"
            );
        }
    }
}

/// The frame drawn last, kept while the throttle may answer with it.
struct LastDrawn {
    scene: Scene,
    width: u32,
    height: u32,
    /// Rows read back or a frame kept where it was drawn, as it was asked.
    rows: Box<dyn std::any::Any + Send>,
}

struct State {
    throttle: PreviewThrottle,
    /// Whether the next request was admitted before it came.
    admitted: bool,
    last: Option<LastDrawn>,
}

/// A [`PreviewRenderer`] that draws one request in the
/// [`PreviewThrottle`]'s stride and answers the others with the frame
/// drawn last (see the module documentation). Render times are measured
/// on `clock`.
pub struct ThrottledPreviewRenderer {
    inner: Arc<dyn PreviewRenderer>,
    clock: Arc<dyn MediaClock>,
    pressure: PreviewPressureSignal,
    state: Mutex<State>,
}

impl fmt::Debug for ThrottledPreviewRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThrottledPreviewRenderer")
            .field("pressure", &self.pressure.get())
            .field("stats", &self.stats())
            .finish_non_exhaustive()
    }
}

fn since_epoch(clock: &dyn MediaClock) -> Duration {
    let nanos = clock.now().as_nanos().unwrap_or(0);
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
}

impl ThrottledPreviewRenderer {
    /// Throttle `inner` with `config`, under the pressure of `pressure`.
    #[must_use]
    pub fn new(
        inner: Arc<dyn PreviewRenderer>,
        config: ThrottleConfig,
        clock: Arc<dyn MediaClock>,
        pressure: PreviewPressureSignal,
    ) -> Self {
        Self {
            inner,
            clock,
            pressure,
            state: Mutex::new(State {
                throttle: PreviewThrottle::new(config),
                admitted: false,
                last: None,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Counters and a frame: still usable after a panic elsewhere.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The throttle's counters.
    #[must_use]
    pub fn stats(&self) -> ThrottleStats {
        self.state().throttle.stats()
    }

    /// The stride now: one request drawn in this many.
    #[must_use]
    pub fn stride(&self) -> u32 {
        self.state().throttle.stride(self.pressure.get())
    }
}

impl ThrottledPreviewRenderer {
    /// A frame of either kind ([`RenderOutput`]), drawn the same way.
    fn drawn<R: RenderOutput>(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<R, CompositorError> {
        let pressure = self.pressure.get();
        let start = since_epoch(self.clock.as_ref());
        let asked = std::mem::take(&mut self.state().admitted);
        if !asked {
            let mut state = self.state();
            let unchanged = state.last.as_ref().is_some_and(|last| {
                last.width == width && last.height == height && last.scene == *scene
            });
            if !state.throttle.admit(start, pressure, !unchanged) {
                if let Some(last) = &state.last {
                    if let Some(rows) = last.rows.downcast_ref::<R>() {
                        return Ok(rows.clone());
                    }
                }
            }
        }
        let rows = R::draw(&*self.inner, scene, sources, width, height)?;
        let end = since_epoch(self.clock.as_ref());
        let mut state = self.state();
        state.throttle.record_render(end.saturating_sub(start), end);
        // Keep the frame only while requests may be skipped: at full rate,
        // and for a caller that asks first, nothing is copied.
        state.last = (!asked && state.throttle.stride(pressure) > 1).then(|| LastDrawn {
            scene: scene.clone(),
            width,
            height,
            rows: Box::new(rows.clone()),
        });
        Ok(rows)
    }
}

impl PreviewRenderer for ThrottledPreviewRenderer {
    fn paced_at(&self, interval: Duration) {
        self.state().throttle.set_interval(interval);
    }

    fn rest(&self) {
        self.inner.rest();
    }

    fn admits(&self, changed: bool) -> bool {
        let now = since_epoch(self.clock.as_ref());
        let mut state = self.state();
        state.admitted = state.throttle.admit(now, self.pressure.get(), changed);
        state.admitted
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
}

/// How [`PressureGauge`] reads the drop counters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeConfig {
    /// The share of lost frames is measured over this window.
    pub window: Duration,
    /// Share of frames lost over the window at or above which the pressure
    /// is [`PreviewPressure::High`].
    pub high: f64,
    /// Share at or above which it is [`PreviewPressure::Critical`].
    pub critical: f64,
    /// How long the share must stay under a level's threshold before the
    /// pressure falls by one level.
    pub calm_after: Duration,
}

impl GaugeConfig {
    /// A two-second window: 1 % lost is High, 5 % Critical, three calm
    /// seconds to fall by one level.
    pub const DEFAULT: Self = Self {
        window: Duration::from_secs(2),
        high: 0.01,
        critical: 0.05,
        calm_after: Duration::from_secs(3),
    };
}

impl Default for GaugeConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Turns a pipeline's running totals of delivered and lost frames into a
/// [`PreviewPressure`]: it rises at once to the level the share of lost
/// frames over the window reaches, and falls one level at a time once the
/// share stayed under that level's threshold for
/// [`GaugeConfig::calm_after`]. Totals that go down (a new pipeline) start
/// the window again. `now` is the time since any fixed origin on a
/// monotonic clock.
#[derive(Debug, Clone)]
pub struct PressureGauge {
    config: GaugeConfig,
    /// `(now, delivered, lost)` readings within the window, oldest first.
    readings: VecDeque<(Duration, u64, u64)>,
    level: PreviewPressure,
    calm_since: Option<Duration>,
}

impl PressureGauge {
    /// A gauge at [`PreviewPressure::Normal`].
    #[must_use]
    pub fn new(config: GaugeConfig) -> Self {
        Self {
            config,
            readings: VecDeque::new(),
            level: PreviewPressure::Normal,
            calm_since: None,
        }
    }

    /// The pressure now.
    #[must_use]
    pub fn level(&self) -> PreviewPressure {
        self.level
    }

    /// Read the totals at `now`: frames delivered to the encoder and
    /// frames lost on the way, both since the pipeline started. Returns
    /// the pressure.
    pub fn observe(&mut self, now: Duration, delivered: u64, lost: u64) -> PreviewPressure {
        if self
            .readings
            .back()
            .is_some_and(|&(_, d, l)| delivered < d || lost < l)
        {
            self.readings.clear();
        }
        self.readings.push_back((now, delivered, lost));
        // Keep one reading at or before the window's start, so the window
        // is covered.
        while self.readings.len() > 2
            && self.readings[1].0 <= now.saturating_sub(self.config.window)
        {
            self.readings.pop_front();
        }
        let &(_, first_delivered, first_lost) = &self.readings[0];
        let lost_now = lost - first_lost;
        let total = (delivered - first_delivered).saturating_add(lost_now);
        #[allow(clippy::cast_precision_loss)] // Frame counts, far below 2^52.
        let share = if total == 0 {
            0.0
        } else {
            lost_now as f64 / total as f64
        };
        let measured = if share >= self.config.critical {
            PreviewPressure::Critical
        } else if share >= self.config.high {
            PreviewPressure::High
        } else {
            PreviewPressure::Normal
        };
        if measured >= self.level {
            self.level = measured;
            self.calm_since = None;
            return self.level;
        }
        let since = *self.calm_since.get_or_insert(now);
        if now.saturating_sub(since) >= self.config.calm_after {
            self.level = match self.level {
                PreviewPressure::Critical => PreviewPressure::High,
                PreviewPressure::High | PreviewPressure::Normal => PreviewPressure::Normal,
            };
            self.calm_since = (self.level > measured).then_some(now);
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU64;

    use openrecord_application::ports::compositor::{Layer, Rect};
    use openrecord_media_core::ManualMediaClock;

    use super::*;

    const INTERVAL: Duration = Duration::from_micros(33_333);

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// Requests every interval, each drawn one taking `render`: the
    /// drawn requests' indices.
    fn run(throttle: &mut PreviewThrottle, from: u64, count: u64, render: Duration) -> Vec<u64> {
        let mut drawn = Vec::new();
        for index in from..from + count {
            let now = INTERVAL.saturating_mul(u32::try_from(index).unwrap());
            if throttle.admit(now, PreviewPressure::Normal, false) {
                throttle.record_render(render, now + render);
                drawn.push(index);
            }
        }
        drawn
    }

    #[test]
    fn a_cheap_preview_draws_every_request() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        let drawn = run(&mut throttle, 0, 300, ms(5));
        assert_eq!(drawn.len(), 300);
        assert_eq!(throttle.stride(PreviewPressure::Normal), 1);
        assert_eq!(throttle.stats().skipped, 0);
    }

    #[test]
    fn a_costly_preview_draws_less_often_and_settles() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        // 30 ms of a 33 ms interval: 90 %. Three renders raise the stride
        // to 2 (45 %), where it stays: one request in two is drawn.
        let first = run(&mut throttle, 0, 3, ms(30));
        assert_eq!(first, vec![0, 1, 2]);
        assert_eq!(throttle.stride(PreviewPressure::Normal), 2);
        let next = run(&mut throttle, 3, 300, ms(30));
        assert_eq!(next.len(), 150);
        assert!(
            next.windows(2).all(|pair| pair[1] - pair[0] == 2),
            "{next:?}"
        );
        assert_eq!(throttle.stride(PreviewPressure::Normal), 2);
        assert_eq!(throttle.stats().raised, 1);
        assert_eq!(throttle.stats().lowered, 0);
    }

    #[test]
    fn the_stride_stops_at_its_ceiling() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        // 200 ms a render: more than four intervals.
        run(&mut throttle, 0, 600, ms(200));
        assert_eq!(throttle.stride(PreviewPressure::Normal), 4);
        assert_eq!(throttle.stats().raised, 3);
    }

    #[test]
    fn one_long_render_alone_slows_nothing() {
        let mut throttle =
            PreviewThrottle::new(ThrottleConfig::for_interval(Duration::from_millis(16)));
        let ms = Duration::from_millis;
        // The first makes the graphics device; another is late later on.
        for (at, render) in [650, 5, 5, 5, 5, 400, 5, 5, 5, 5].into_iter().enumerate() {
            throttle.record_render(ms(render), ms(16) * u32::try_from(at).unwrap());
            assert_eq!(throttle.stride(PreviewPressure::Normal), 1, "render {at}");
        }
        assert_eq!(throttle.smoothed_render(), Some(ms(5)));
    }

    #[test]
    fn the_stride_falls_once_the_load_stays_low() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        run(&mut throttle, 0, 60, ms(30));
        assert_eq!(throttle.stride(PreviewPressure::Normal), 2);
        // The scene got cheap: 5 ms. The smoothed time comes down within
        // a few renders, then two seconds under 50 % lower the stride.
        let drawn = run(&mut throttle, 60, 120, ms(5));
        assert_eq!(throttle.stride(PreviewPressure::Normal), 1);
        assert_eq!(throttle.stats().lowered, 1);
        // Not before two seconds: the smoothed time fell under 50 % of one
        // interval at request 64, and the stride fell at request 126.
        assert!(drawn.contains(&124) && !drawn.contains(&125), "{drawn:?}");
        let tail: Vec<u64> = drawn.into_iter().filter(|index| *index >= 126).collect();
        assert_eq!(tail, (126..180).collect::<Vec<_>>());
    }

    #[test]
    fn a_load_between_the_thresholds_keeps_the_stride() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        run(&mut throttle, 0, 30, ms(30));
        assert_eq!(throttle.stride(PreviewPressure::Normal), 2);
        // 20 ms: 30 % of two intervals (no rise), 60 % of one (no fall).
        run(&mut throttle, 30, 600, ms(20));
        assert_eq!(throttle.stride(PreviewPressure::Normal), 2);
        assert_eq!(throttle.stats().lowered, 0);
    }

    #[test]
    fn pressure_sets_a_floor() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        assert_eq!(throttle.stride(PreviewPressure::Normal), 1);
        assert_eq!(throttle.stride(PreviewPressure::High), 2);
        assert_eq!(throttle.stride(PreviewPressure::Critical), 4);
        let mut drawn = 0;
        for index in 0..120_u32 {
            if throttle.admit(INTERVAL * index, PreviewPressure::Critical, false) {
                drawn += 1;
            }
        }
        assert_eq!(drawn, 30);
    }

    #[test]
    fn forced_requests_are_always_drawn() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        assert!(throttle.admit(ms(0), PreviewPressure::Critical, false));
        assert!(!throttle.admit(INTERVAL, PreviewPressure::Critical, false));
        assert!(throttle.admit(INTERVAL * 2, PreviewPressure::Critical, true));
        // The forced draw restarts the spacing.
        assert!(!throttle.admit(INTERVAL * 4, PreviewPressure::Critical, false));
        assert!(throttle.admit(INTERVAL * 6, PreviewPressure::Critical, false));
    }

    #[test]
    fn jitter_of_requests_keeps_one_in_stride() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(INTERVAL));
        let mut drawn = 0;
        for index in 0..400_u32 {
            // ±8 ms around each tick.
            let jitter = if index % 2 == 0 {
                ms(8)
            } else {
                Duration::ZERO
            };
            let now = (INTERVAL * index + ms(8)).saturating_sub(jitter);
            if throttle.admit(now, PreviewPressure::High, false) {
                drawn += 1;
            }
        }
        assert_eq!(drawn, 200);
    }

    /// Draws a frame filled with its count, advancing the clock by the
    /// render time it is given.
    #[derive(Debug)]
    struct FakeRenderer {
        clock: Arc<ManualMediaClock>,
        cost: Mutex<Duration>,
        calls: AtomicU64,
    }

    impl PreviewRenderer for FakeRenderer {
        fn render(
            &self,
            _scene: &Scene,
            _sources: &[VideoFrame],
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, CompositorError> {
            let call = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
            self.clock
                .advance(*self.cost.lock().unwrap_or_else(PoisonError::into_inner));
            let len = usize::try_from(width * height * 4).unwrap();
            Ok(vec![u8::try_from(call % 256).unwrap(); len])
        }
    }

    struct Rig {
        clock: Arc<ManualMediaClock>,
        fake: Arc<FakeRenderer>,
        pressure: PreviewPressureSignal,
        throttled: ThrottledPreviewRenderer,
    }

    fn rig(cost: Duration) -> Rig {
        let clock = Arc::new(ManualMediaClock::new());
        let fake = Arc::new(FakeRenderer {
            clock: Arc::clone(&clock),
            cost: Mutex::new(cost),
            calls: AtomicU64::new(0),
        });
        let pressure = PreviewPressureSignal::new();
        let throttled = ThrottledPreviewRenderer::new(
            Arc::clone(&fake) as Arc<dyn PreviewRenderer>,
            ThrottleConfig::for_interval(INTERVAL),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
            pressure.clone(),
        );
        Rig {
            clock,
            fake,
            pressure,
            throttled,
        }
    }

    impl Rig {
        /// One request at the next tick; the first byte of the frame.
        fn request(&self, scene: &Scene, tick: u32) -> u8 {
            self.clock
                .set(openrecord_media_core::Timestamp::from_nanos(
                    i64::try_from((INTERVAL * tick).as_nanos()).unwrap(),
                ))
                .unwrap();
            self.throttled.render(scene, &[], 4, 2).unwrap()[0]
        }
    }

    fn scene(background: u8) -> Scene {
        Scene {
            background: [background, 0, 0],
            layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 4.0, 2.0))],
        }
    }

    #[test]
    fn skipped_requests_return_the_frame_drawn_last() {
        let rig = rig(ms(30));
        let scene = scene(1);
        let frames: Vec<u8> = (0..12).map(|tick| rig.request(&scene, tick)).collect();
        // Three renders over budget raise the stride to 2; from then on
        // every other request repeats the frame before it.
        assert_eq!(frames, vec![1, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7]);
        assert_eq!(rig.fake.calls.load(Ordering::Relaxed), 7);
        assert_eq!(rig.throttled.stride(), 2);
        let stats = rig.throttled.stats();
        assert_eq!((stats.drawn, stats.skipped), (7, 5));
    }

    #[test]
    fn a_changed_scene_or_size_is_drawn_at_once() {
        let rig = rig(ms(30));
        let first = scene(1);
        for tick in 0..3 {
            rig.request(&first, tick);
        }
        assert_eq!(rig.throttled.stride(), 2);
        let calls = rig.fake.calls.load(Ordering::Relaxed);
        // Tick 3 would be skipped with the same scene; an edit is drawn.
        rig.request(&scene(2), 3);
        assert_eq!(rig.fake.calls.load(Ordering::Relaxed), calls + 1);
        // A new size is drawn too, at the size asked for.
        let rows = rig.throttled.render(&scene(2), &[], 2, 2).unwrap();
        assert_eq!(rows.len(), 16);
        assert_eq!(rig.fake.calls.load(Ordering::Relaxed), calls + 2);
    }

    #[test]
    fn pressure_from_outside_throttles_a_cheap_preview() {
        let rig = rig(ms(1));
        let scene = scene(1);
        assert_eq!((0..4).map(|tick| rig.request(&scene, tick)).max(), Some(4));
        rig.pressure.set(PreviewPressure::Critical);
        // The frame drawn at full rate was not kept, so the first request
        // under pressure is drawn and kept.
        let frames: Vec<u8> = (4..12).map(|tick| rig.request(&scene, tick)).collect();
        assert_eq!(frames, vec![5, 5, 5, 5, 6, 6, 6, 6]);
        rig.pressure.set(PreviewPressure::Normal);
        let frames: Vec<u8> = (12..15).map(|tick| rig.request(&scene, tick)).collect();
        assert_eq!(frames, vec![7, 8, 9]);
    }

    #[test]
    fn a_caller_that_asks_first_is_refused_until_the_next_frame_is_due() {
        let rig = rig(ms(1));
        rig.pressure.set(PreviewPressure::Critical);
        let scene = scene(1);
        let asks = |tick: u32, changed: bool| {
            rig.clock
                .set(openrecord_media_core::Timestamp::from_nanos(
                    i64::try_from((INTERVAL * tick).as_nanos()).unwrap(),
                ))
                .unwrap();
            let admitted = rig.throttled.admits(changed);
            if admitted {
                rig.throttled.render(&scene, &[], 4, 2).unwrap();
            }
            admitted
        };
        let admitted: Vec<bool> = (0..9).map(|tick| asks(tick, false)).collect();
        let every_fourth: Vec<bool> = (0..9).map(|tick| tick % 4 == 0).collect();
        assert_eq!(admitted, every_fourth);
        // An edit is drawn at once.
        assert!(asks(9, true));
        // Each yes drew one frame, counted once, and none was kept.
        assert_eq!(rig.fake.calls.load(Ordering::Relaxed), 4);
        let stats = rig.throttled.stats();
        assert_eq!((stats.requests, stats.drawn, stats.skipped), (10, 4, 6));
        assert!(rig.throttled.state().last.is_none());
    }

    #[test]
    fn at_full_rate_nothing_is_kept() {
        let rig = rig(ms(1));
        let scene = scene(1);
        for tick in 0..10 {
            rig.request(&scene, tick);
        }
        assert!(rig.throttled.state().last.is_none());
        assert_eq!(rig.throttled.stats().skipped, 0);
        // The render time is measured on the clock the fake advances.
        assert_eq!(
            rig.throttled.state().throttle.smoothed_render(),
            Some(ms(1))
        );
    }

    fn secs(value: f64) -> Duration {
        Duration::from_secs_f64(value)
    }

    /// Feeds 60 frames a second, `lost` of each 100 lost, from `from` to
    /// `to` seconds, read every 100 ms; the levels seen.
    fn feed(
        gauge: &mut PressureGauge,
        totals: &mut (u64, u64),
        from: f64,
        to: f64,
        lost: u64,
    ) -> Vec<PreviewPressure> {
        let mut levels = Vec::new();
        let mut at = from;
        while at < to {
            // Six frames per 100 ms; `lost` per 100 frames on average.
            for _ in 0..6 {
                totals.0 += 1;
                if (totals.0 * lost) % 100 < lost {
                    totals.1 += 1;
                }
            }
            levels.push(gauge.observe(secs(at), totals.0, totals.1));
            at += 0.1;
        }
        levels
    }

    #[test]
    fn the_gauge_follows_the_share_of_lost_frames() {
        let mut gauge = PressureGauge::new(GaugeConfig::DEFAULT);
        let mut totals = (0, 0);
        let calm = feed(&mut gauge, &mut totals, 0.0, 5.0, 0);
        assert!(calm.iter().all(|level| *level == PreviewPressure::Normal));
        // 3 % lost: High within the window.
        feed(&mut gauge, &mut totals, 5.0, 8.0, 3);
        assert_eq!(gauge.level(), PreviewPressure::High);
        // 20 % lost: Critical.
        feed(&mut gauge, &mut totals, 8.0, 10.0, 20);
        assert_eq!(gauge.level(), PreviewPressure::Critical);
        // Nothing lost: the window empties of losses after 2 s, then 3 s
        // of calm per level.
        let levels = feed(&mut gauge, &mut totals, 10.0, 20.0, 0);
        let first_high = levels
            .iter()
            .position(|level| *level == PreviewPressure::High)
            .unwrap();
        let first_normal = levels
            .iter()
            .position(|level| *level == PreviewPressure::Normal)
            .unwrap();
        // Calm from about 12 s (the window), High at about 15 s, Normal
        // at about 18 s.
        assert!((45..=55).contains(&first_high), "{first_high}");
        assert!((75..=85).contains(&first_normal), "{first_normal}");
        assert_eq!(gauge.level(), PreviewPressure::Normal);
    }

    #[test]
    fn a_short_calm_does_not_lower_the_pressure() {
        let mut gauge = PressureGauge::new(GaugeConfig::DEFAULT);
        let mut totals = (0, 0);
        feed(&mut gauge, &mut totals, 0.0, 3.0, 20);
        assert_eq!(gauge.level(), PreviewPressure::Critical);
        // One calm second, then losses again: no fall in between.
        let levels = feed(&mut gauge, &mut totals, 3.0, 4.0, 0);
        assert!(levels
            .iter()
            .all(|level| *level == PreviewPressure::Critical));
        feed(&mut gauge, &mut totals, 4.0, 6.0, 20);
        assert_eq!(gauge.level(), PreviewPressure::Critical);
    }

    #[test]
    fn totals_that_go_down_start_a_new_window() {
        let mut gauge = PressureGauge::new(GaugeConfig::DEFAULT);
        assert_eq!(gauge.observe(secs(0.0), 1_000, 0), PreviewPressure::Normal);
        assert_eq!(gauge.observe(secs(0.5), 1_030, 0), PreviewPressure::Normal);
        // A new pipeline: totals from zero, not a huge negative delta.
        assert_eq!(gauge.observe(secs(1.0), 10, 0), PreviewPressure::Normal);
        assert_eq!(gauge.observe(secs(1.5), 40, 0), PreviewPressure::Normal);
        assert_eq!(gauge.observe(secs(2.0), 60, 10), PreviewPressure::Critical);
    }

    /// The interval of `rate` frames a second.
    fn every(rate: u32) -> Duration {
        Duration::from_secs(1) / rate
    }

    /// One second of requests at `rate`, each drawn one taking `render`,
    /// from `at`: how many were drawn.
    fn second(throttle: &mut PreviewThrottle, rate: u32, at: Duration, render: Duration) -> u32 {
        (0..rate)
            .filter(|&index| {
                let now = at + every(rate) * index;
                let drawn = throttle.admit(now, PreviewPressure::Normal, false);
                if drawn {
                    throttle.record_render(render, now + render);
                }
                drawn
            })
            .count()
            .try_into()
            .unwrap()
    }

    #[test]
    fn the_load_is_measured_against_the_rate_and_the_full_rate_comes_back() {
        for rate in [30, 60, 144, 240] {
            let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(every(rate)));
            // Cheap for this rate: every request is drawn.
            let (cheap, costly) = (every(rate) * 2 / 5, every(rate) * 9 / 10);
            assert_eq!(second(&mut throttle, rate, secs(0.0), cheap), rate);
            // The same share of a frame is too much at every rate.
            second(&mut throttle, rate, secs(1.0), costly);
            let drawn = second(&mut throttle, rate, secs(2.0), costly);
            assert_eq!(drawn, rate / 2, "at {rate}");
            // Back to the full rate once it is cheap again.
            for at in [3.0, 4.0, 5.0] {
                second(&mut throttle, rate, secs(at), cheap);
            }
            assert_eq!(second(&mut throttle, rate, secs(6.0), cheap), rate);
        }
    }

    #[test]
    fn a_lost_frame_costs_the_same_share_of_every_rate() {
        for rate in [30, 60, 144, 240] {
            let throttle = PreviewThrottle::new(ThrottleConfig::for_interval(every(rate)));
            assert_eq!(throttle.stride(PreviewPressure::High), 2, "at {rate}");
            assert_eq!(throttle.stride(PreviewPressure::Critical), 4, "at {rate}");
        }
    }

    #[test]
    fn a_slow_renderer_is_not_kept_busy_at_a_high_rate() {
        // 40 ms a frame, asked 240 times a second: four frames apart it
        // would draw without a pause.
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(every(240)));
        let slow = ms(40);
        for at in 0..10 {
            second(&mut throttle, 240, ms(at * 1_000), slow);
        }
        let drawn = second(&mut throttle, 240, secs(10.0), slow);
        assert!((7..=19).contains(&drawn), "{drawn} a second");
        // And it is back at 240 once drawing is quick again.
        for at in 11..36 {
            second(&mut throttle, 240, ms(at * 1_000), ms(1));
        }
        assert_eq!(second(&mut throttle, 240, secs(36.0), ms(1)), 240);
    }

    #[test]
    fn a_new_rate_starts_at_the_full_rate() {
        let mut throttle = PreviewThrottle::new(ThrottleConfig::for_interval(every(240)));
        second(&mut throttle, 240, secs(0.0), ms(10));
        assert!(throttle.stride(PreviewPressure::Normal) > 1);
        // 10 ms are 30 % of a frame at 30 a second.
        throttle.set_interval(every(30));
        assert_eq!(second(&mut throttle, 30, secs(1.0), ms(10)), 30);
        // The rate it already has changes nothing.
        second(&mut throttle, 30, secs(2.0), ms(40));
        let stride = throttle.stride(PreviewPressure::Normal);
        assert!(stride > 1);
        throttle.set_interval(every(30));
        assert_eq!(throttle.stride(PreviewPressure::Normal), stride);
    }

    #[test]
    fn the_preview_says_how_often_the_renderer_is_asked() {
        let rig = rig(ms(10));
        let scene = scene(1);
        // 10 ms are cheap at 30 a second, and all there is at 100.
        for tick in 0..10 {
            rig.request(&scene, tick);
        }
        assert_eq!(rig.throttled.stride(), 1);
        rig.throttled.paced_at(every(100));
        for tick in 10..14 {
            rig.request(&scene, tick);
        }
        assert_eq!(rig.throttled.stride(), 2);
    }
}
