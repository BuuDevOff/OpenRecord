//! Timings of the program preview's renders (ADR-0030).
//!
//! [`TimedPreviewRenderer`] wraps any [`PreviewRenderer`] and measures,
//! for every render:
//!
//! - how long the wrapped renderer took;
//! - when the render draws a captured frame newer than the last one drawn,
//!   how old that frame was when the render started (capture, read back,
//!   queue and the preview's pacing) and when its pixels were ready.
//!
//! Captured frames carry their capture time on the media clock, so the
//! decorator must read the same clock as the capture port. Colours and
//! still images are stamped at the clock's epoch and never count as
//! captured frames.
//!
//! A summary is logged at debug level every few seconds. It holds counts
//! and durations only: no source, display, window or file is named.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use openrecord_application::ports::compositor::{CompositorError, Scene};
use openrecord_application::ports::program::{PreviewRenderer, RenderOutput, Rendered};
use openrecord_media_core::{MediaClock, VideoFrame};
use tracing::debug;

/// How often the summary is logged, at most.
pub const SUMMARY_PERIOD: Duration = Duration::from_secs(5);

/// The age of the newest captured frame a render drew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureAge {
    /// Capture time of the frame, in media-clock nanoseconds.
    pub pts_nanos: i64,
    /// Its age when the render started.
    pub at_start: Duration,
    /// Its age when the render's pixels were ready.
    pub at_end: Duration,
}

/// One successful render, as measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderTiming {
    /// Successful renders since the decorator was made, this one included.
    /// A preview that publishes every frame it draws numbers its frames
    /// the same way.
    pub rendered: u64,
    /// Wall time of the wrapped render.
    pub render: Duration,
    /// Set when the render drew a captured frame newer than any drawn
    /// before.
    pub capture: Option<CaptureAge>,
}

/// Called after every successful render, on the rendering thread.
type Observer = Box<dyn Fn(&RenderTiming) + Send + Sync>;

/// Samples of the current summary period.
struct Period {
    started: Instant,
    renders: Vec<Duration>,
    at_start: Vec<Duration>,
    at_end: Vec<Duration>,
    failed: u64,
}

impl Period {
    fn new(started: Instant) -> Self {
        Self {
            started,
            renders: Vec::new(),
            at_start: Vec::new(),
            at_end: Vec::new(),
            failed: 0,
        }
    }
}

struct State {
    rendered: u64,
    /// Capture time of the newest captured frame drawn so far.
    newest: Option<i64>,
    period: Period,
}

/// A [`PreviewRenderer`] that measures the renderer it wraps.
pub struct TimedPreviewRenderer {
    inner: Arc<dyn PreviewRenderer>,
    clock: Arc<dyn MediaClock>,
    observer: Option<Observer>,
    summary_period: Duration,
    state: Mutex<State>,
}

impl fmt::Debug for TimedPreviewRenderer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TimedPreviewRenderer")
            .field("clock", &self.clock)
            .field("observer", &self.observer.is_some())
            .field("summary_period", &self.summary_period)
            .finish_non_exhaustive()
    }
}

impl TimedPreviewRenderer {
    /// Measure `inner`; captured frames are aged on `clock`, which must be
    /// the capture port's clock.
    #[must_use]
    pub fn new(inner: Arc<dyn PreviewRenderer>, clock: Arc<dyn MediaClock>) -> Self {
        Self {
            inner,
            clock,
            observer: None,
            summary_period: SUMMARY_PERIOD,
            state: Mutex::new(State {
                rendered: 0,
                newest: None,
                period: Period::new(Instant::now()),
            }),
        }
    }

    /// Also hand every measurement to `observer`, on the rendering thread.
    #[must_use]
    pub fn with_observer(
        mut self,
        observer: impl Fn(&RenderTiming) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Box::new(observer));
        self
    }

    /// Log the summary every `period` instead of [`SUMMARY_PERIOD`].
    #[must_use]
    pub fn with_summary_period(mut self, period: Duration) -> Self {
        self.summary_period = period;
        self
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Media-clock nanoseconds now.
    fn now(&self) -> Option<i64> {
        self.clock.now().as_nanos().ok()
    }
}

impl TimedPreviewRenderer {
    /// A frame of either kind ([`RenderOutput`]), drawn the same way.
    fn drawn<R: RenderOutput>(
        &self,
        scene: &Scene,
        sources: &[VideoFrame],
        width: u32,
        height: u32,
    ) -> Result<R, CompositorError> {
        let newest = newest_capture(sources);
        let start = self.now();
        let started = Instant::now();
        let result = R::draw(&*self.inner, scene, sources, width, height);
        let render = started.elapsed();
        let end = self.now();

        let mut state = self.state();
        if result.is_err() {
            state.period.failed += 1;
        } else {
            state.rendered += 1;
            let capture = match (newest, start, end) {
                (Some(pts), Some(start), Some(end)) if state.newest < Some(pts) => {
                    state.newest = Some(pts);
                    Some(CaptureAge {
                        pts_nanos: pts,
                        at_start: age(start, pts),
                        at_end: age(end, pts),
                    })
                }
                _ => None,
            };
            let timing = RenderTiming {
                rendered: state.rendered,
                render,
                capture,
            };
            state.period.renders.push(render);
            if let Some(capture) = capture {
                state.period.at_start.push(capture.at_start);
                state.period.at_end.push(capture.at_end);
            }
            if let Some(observer) = &self.observer {
                observer(&timing);
            }
        }
        if state.period.started.elapsed() >= self.summary_period {
            let period = std::mem::replace(&mut state.period, Period::new(Instant::now()));
            drop(state);
            log_summary(&period, width, height);
        }
        result
    }
}

impl PreviewRenderer for TimedPreviewRenderer {
    fn rest(&self) {
        self.inner.rest();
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

/// Capture time of the newest captured frame among `sources`: frames
/// stamped after the clock's epoch.
fn newest_capture(sources: &[VideoFrame]) -> Option<i64> {
    sources
        .iter()
        .filter_map(|frame| frame.pts().as_nanos().ok())
        .filter(|nanos| *nanos > 0)
        .max()
}

/// `now - pts`, never negative.
fn age(now: i64, pts: i64) -> Duration {
    Duration::from_nanos(u64::try_from(now.saturating_sub(pts)).unwrap_or(0))
}

/// Mean, 95th percentile (nearest rank) and maximum, in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Summary {
    /// Samples.
    pub count: usize,
    /// Mean.
    pub mean_us: u64,
    /// 95th percentile, nearest rank.
    pub p95_us: u64,
    /// Maximum.
    pub max_us: u64,
}

impl Summary {
    /// The summary of `samples` (zero when there are none).
    #[must_use]
    pub fn of(samples: &[Duration]) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let mut sorted = samples.to_vec();
        sorted.sort_unstable();
        let micros = |value: Duration| u64::try_from(value.as_micros()).unwrap_or(u64::MAX);
        let total: Duration = sorted.iter().sum();
        let count = sorted.len();
        // Nearest rank: the smallest sample with at least 95 % at or below.
        let rank = (count * 95).div_ceil(100).max(1);
        Self {
            count,
            mean_us: micros(total / u32::try_from(count).unwrap_or(u32::MAX)),
            p95_us: micros(sorted[rank - 1]),
            max_us: micros(sorted[count - 1]),
        }
    }
}

fn log_summary(period: &Period, width: u32, height: u32) {
    if period.renders.is_empty() && period.failed == 0 {
        return;
    }
    let render = Summary::of(&period.renders);
    let at_start = Summary::of(&period.at_start);
    let at_end = Summary::of(&period.at_end);
    debug!(
        width,
        height,
        seconds = period.started.elapsed().as_secs_f32(),
        renders = render.count,
        failed = period.failed,
        render_mean_us = render.mean_us,
        render_p95_us = render.p95_us,
        render_max_us = render.max_us,
        captured_frames = at_start.count,
        capture_to_render_start_mean_us = at_start.mean_us,
        capture_to_render_start_p95_us = at_start.p95_us,
        capture_to_pixels_mean_us = at_end.mean_us,
        capture_to_pixels_p95_us = at_end.p95_us,
        capture_to_pixels_max_us = at_end.max_us,
        "program preview timings"
    );
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

    use super::*;

    /// A clock the test moves by hand.
    #[derive(Debug, Default)]
    struct Manual(AtomicI64);

    impl MediaClock for Manual {
        fn now(&self) -> Timestamp {
            Timestamp::from_nanos(self.0.load(Ordering::SeqCst))
        }
    }

    /// Advances the clock by 3 ms per render; fails on a 0-wide canvas.
    struct Slow(Arc<Manual>);

    impl PreviewRenderer for Slow {
        fn render(
            &self,
            _scene: &Scene,
            _sources: &[VideoFrame],
            width: u32,
            height: u32,
        ) -> Result<Vec<u8>, CompositorError> {
            if width == 0 {
                return Err(CompositorError::Unsupported("empty".into()));
            }
            self.0 .0.fetch_add(3_000_000, Ordering::SeqCst);
            Ok(vec![0; (width * height * 4) as usize])
        }
    }

    fn frame(pts_nanos: i64) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0; 4].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(pts_nanos),
        }
    }

    fn scene() -> Scene {
        Scene {
            background: [0, 0, 0],
            layers: Vec::new(),
        }
    }

    #[test]
    fn captured_frames_are_aged_once_and_stills_never() {
        let clock = Arc::new(Manual::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let timed = TimedPreviewRenderer::new(
            Arc::new(Slow(Arc::clone(&clock))),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .with_observer(move |timing| sink.lock().unwrap().push(*timing));

        // A colour (stamped at the epoch) and a frame captured at 10 ms,
        // drawn at 15 ms: 5 ms old at the start, 8 ms at the end.
        clock.0.store(15_000_000, Ordering::SeqCst);
        let sources = [frame(0), frame(10_000_000)];
        timed.render(&scene(), &sources, 2, 2).unwrap();
        // The same frame again (a scene edit): not aged a second time.
        timed.render(&scene(), &sources, 2, 2).unwrap();
        // Only stills: never aged.
        timed.render(&scene(), &[frame(0)], 2, 2).unwrap();
        // A failed render is not numbered.
        assert!(timed.render(&scene(), &sources, 0, 2).is_err());
        // A newer frame.
        timed
            .render(&scene(), &[frame(0), frame(20_000_000)], 2, 2)
            .unwrap();

        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4);
        assert_eq!(
            seen[0].capture,
            Some(CaptureAge {
                pts_nanos: 10_000_000,
                at_start: Duration::from_millis(5),
                at_end: Duration::from_millis(8),
            })
        );
        assert_eq!(seen[1].capture, None);
        assert_eq!(seen[2].capture, None);
        assert_eq!(seen[3].rendered, 4);
        let newer = seen[3].capture.unwrap();
        assert_eq!(newer.pts_nanos, 20_000_000);
        // Rendered at 24 ms (after three renders of 3 ms from 15 ms).
        assert_eq!(newer.at_start, Duration::from_millis(4));
        assert_eq!(newer.at_end, Duration::from_millis(7));
    }

    #[test]
    fn a_frame_stamped_after_now_is_not_negative() {
        assert_eq!(age(5, 9), Duration::ZERO);
        assert_eq!(age(9, 5), Duration::from_nanos(4));
    }

    #[test]
    fn summaries_use_the_nearest_rank() {
        let samples: Vec<Duration> = (1..=20).map(Duration::from_millis).collect();
        let summary = Summary::of(&samples);
        assert_eq!(summary.count, 20);
        assert_eq!(summary.mean_us, 10_500);
        assert_eq!(summary.p95_us, 19_000);
        assert_eq!(summary.max_us, 20_000);
        assert_eq!(Summary::of(&[]), Summary::default());
        assert_eq!(Summary::of(&[Duration::from_micros(7)]).p95_us, 7);
    }
}
