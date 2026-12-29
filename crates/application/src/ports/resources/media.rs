//! Render latency, frame drops by stage, encode latency, audio underruns
//! and upload throughput (`TASK.md` 13.1e, ADR-0240).
//!
//! Two sides. The pipeline records into a [`RenderMetrics`] as frames go
//! through it: a fixed-size update for each frame, never an allocation
//! or a lock. The Stats panel reads a [`MediaMeters`] about once a
//! second. The adapter behind both (the telemetry crate's media metrics)
//! keeps numbers only: no source, destination, device or window.
//!
//! Like [`ResourceSnapshot`](super::ResourceSnapshot), a figure nobody
//! measured stays empty and the UI shows a dash.

use std::time::Duration;

/// p50, p95, p99 and maximum of a latency histogram; `None` without
/// samples.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LatencyFigures {
    /// Samples recorded.
    pub count: u64,
    /// Median.
    pub p50: Option<Duration>,
    /// 95th percentile.
    pub p95: Option<Duration>,
    /// 99th percentile.
    pub p99: Option<Duration>,
    /// The largest sample.
    pub max: Option<Duration>,
}

/// Video frames lost since the app started, by the stage that lost them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct FrameDrops {
    /// Dropped before the canvas: the capture's frame queue was full,
    /// or, for the program, the program canvas could not deliver or
    /// compose a frame.
    pub capture: u64,
    /// Lost by the canvas pacer: late for a slot already presented, or
    /// slots left empty.
    pub canvas: u64,
    /// Skipped because the encoder was still busy with the previous one.
    pub encoder: u64,
    /// Dropped by the stream destinations under congestion.
    pub network: u64,
}

impl FrameDrops {
    /// Every stage together.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.capture
            .saturating_add(self.canvas)
            .saturating_add(self.encoder)
            .saturating_add(self.network)
    }
}

/// One reading of the media figures.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MediaSnapshot {
    /// Frame time: how long the program canvas took to lay out and
    /// compose a frame.
    pub frame_time: LatencyFigures,
    /// From a captured frame's capture to the first composed program
    /// frame that shows it.
    pub capture_to_output: LatencyFigures,
    /// From a captured frame's capture to the preview frame that shows
    /// it on screen.
    pub capture_to_preview: LatencyFigures,
    /// Video encode time, from the frame given to the encoder to its
    /// packet (ADR-0050).
    pub encode: LatencyFigures,
    /// Video frames lost, by stage.
    pub drops: FrameDrops,
    /// Blocks an audio source had too little data for (filled with
    /// silence), over every source.
    pub audio_underruns: u64,
    /// Bytes per second sent to every stream destination over the last
    /// few seconds; `None` until measured.
    pub upload_bytes_per_second: Option<f64>,
}

/// Reads the media figures. Called about once a second on a background
/// thread; it must never wait on a start or a stop.
pub trait MediaMeters: Send + Sync {
    /// The figures now.
    fn sample(&self) -> MediaSnapshot;
}

/// Media figures nobody measures: every one is a dash.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMediaMeters;

impl MediaMeters for NoMediaMeters {
    fn sample(&self) -> MediaSnapshot {
        MediaSnapshot::default()
    }
}

/// Where the render path records its timings, once per frame. Every
/// call is a fixed-size update: no allocation, no lock, no wait.
pub trait RenderMetrics: Send + Sync {
    /// The program canvas laid out and composed a frame in `took`.
    fn frame_composed(&self, took: Duration);

    /// A captured frame reached a composed program frame `since_capture`
    /// after it was captured. Recorded once per captured frame, at the
    /// first composed frame that shows it.
    fn capture_composed(&self, since_capture: Duration);

    /// A captured frame reached the screen in the preview
    /// `since_capture` after it was captured.
    fn capture_presented(&self, since_capture: Duration);

    /// A captured frame has, in the program, a time `late` nanoseconds
    /// after its capture (negative: before): the picture's place on the
    /// timeline the sound follows too (ADR-0437). Recorded with
    /// [`capture_composed`](Self::capture_composed).
    fn picture_placed(&self, late: i64) {
        let _ = late;
    }
}

/// Render timings nobody keeps.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRenderMetrics;

impl RenderMetrics for NoRenderMetrics {
    fn frame_composed(&self, _took: Duration) {}

    fn capture_composed(&self, _since_capture: Duration) {}

    fn capture_presented(&self, _since_capture: Duration) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_figures_nobody_measures_are_empty() {
        let snapshot = NoMediaMeters.sample();
        assert_eq!(snapshot, MediaSnapshot::default());
        assert_eq!(snapshot.frame_time.p99, None);
        assert_eq!(snapshot.upload_bytes_per_second, None);
        assert_eq!(snapshot.drops.total(), 0);
    }

    #[test]
    fn drops_by_stage_add_up_and_saturate() {
        let drops = FrameDrops {
            capture: 1,
            canvas: 2,
            encoder: 3,
            network: 4,
        };
        assert_eq!(drops.total(), 10);
        let full = FrameDrops {
            capture: u64::MAX,
            ..drops
        };
        assert_eq!(full.total(), u64::MAX);
    }

    #[test]
    fn render_timings_nobody_keeps_are_ignored() {
        let sink = NoRenderMetrics;
        sink.frame_composed(Duration::from_millis(3));
        sink.capture_composed(Duration::from_millis(20));
        sink.capture_presented(Duration::from_millis(40));
    }
}
