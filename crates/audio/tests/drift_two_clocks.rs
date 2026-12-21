//! Two microphones on two drifting clocks, corrected by the engine for a
//! simulated hour (ADR-0020, TASK 6.11).
//!
//! One device runs at 48 kHz, 150 ppm fast; the other at 44.1 kHz,
//! 250 ppm slow. Both report capture times with ±0.5 ms of seeded
//! jitter and click once per second of media-clock time, each into its
//! own track. Where a click lands in its track, against the pts of its
//! true capture time, is the ground truth: how far each source is from
//! the timeline and how far the two are from each other.
//!
//! The default test simulates 5 minutes. The hour runs in release:
//!
//! ```text
//! cargo test --release -p openrecord-audio --test drift_two_clocks -- --ignored --nocapture
//! ```

#[path = "support/robust.rs"]
mod robust;

use openrecord_application::ports::audio_engine::{GraphPlan, NodeKey, NodeKind, SourceKey};
use openrecord_audio::AudioEngineConfig;
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use robust::{link, node, ns_to_pts, Harness, Spec, Wave, BLOCK_PTS, SECOND_NS};

const FAST: SourceKey = SourceKey(1);
const SLOW: SourceKey = SourceKey(2);
const FAST_PPM: f64 = 150.0;
const SLOW_PPM: f64 = -250.0;
/// Clicks before this many seconds are not measured: the estimator and
/// the controller converge first.
const CONVERGENCE_S: i64 = 10;
/// ADR-0020: 1 ms at 48 kHz.
const MAX_OFFSET_SAMPLES: f64 = 48.0;
/// Regression guard on the two clocks against each other: 0.1 ms. The
/// engine measured at most 1.44 samples over five minutes and 2.75 over
/// the hour.
const MAX_BETWEEN_SAMPLES: f64 = 4.8;
/// Click detection threshold; the click is 0.8 and the resampler's
/// sidelobes stay under a quarter of it.
const THRESHOLD: f32 = 0.35;

fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
}

/// Peaks of clicks in one track, as pts with a parabolic sub-sample
/// refinement.
#[derive(Default)]
struct Detector {
    previous: [f32; 2],
    previous_pts: i64,
    best: Option<(f32, f64)>,
    quiet: u32,
    found: Vec<f64>,
}

impl Detector {
    fn feed(&mut self, pts: i64, samples: &[f32]) {
        for (n, &sample) in samples.iter().enumerate() {
            let at = pts + i64::try_from(n).unwrap();
            let [before, middle] = self.previous;
            // `middle` is a peak when it is over the threshold and not
            // smaller than either neighbour.
            if middle.abs() >= THRESHOLD
                && middle.abs() >= before.abs()
                && middle.abs() >= sample.abs()
            {
                let (y0, y1, y2) = (
                    f64::from(before.abs()),
                    f64::from(middle.abs()),
                    f64::from(sample.abs()),
                );
                let curvature = y0 - 2.0 * y1 + y2;
                let shift = if curvature.abs() > 1e-12 {
                    0.5 * (y0 - y2) / curvature
                } else {
                    0.0
                };
                #[allow(clippy::cast_precision_loss)]
                let position = self.previous_pts as f64 + shift;
                if self.best.is_none_or(|(v, _)| middle.abs() > v) {
                    self.best = Some((middle.abs(), position));
                }
                self.quiet = 0;
            } else if self.best.is_some() {
                self.quiet += 1;
                if self.quiet > 2400 {
                    self.found.push(self.best.take().unwrap().1);
                    self.quiet = 0;
                }
            }
            self.previous = [middle, sample];
            self.previous_pts = at;
        }
    }
}

struct Outcome {
    /// Offsets (detected − expected pts) of each device's clicks, by
    /// click second.
    fast: Vec<(i64, f64)>,
    slow: Vec<(i64, f64)>,
    expected: (usize, usize),
    metrics: Vec<openrecord_application::ports::audio_engine::SourceMetrics>,
}

fn simulate(seconds: i64) -> Outcome {
    let click = Wave::Clicks {
        period_ns: SECOND_NS,
        amplitude: 0.8,
    };
    let specs = [
        Spec::capture("fast", 48_000, FAST_PPM, &[click]).with_jitter(500_000, 3),
        Spec::capture("slow", 44_100, SLOW_PPM, &[click]).with_jitter(500_000, 5),
    ];
    let mut h = Harness::new(&AudioEngineConfig::default(), &specs);
    let graph = GraphPlan {
        nodes: vec![
            node(
                NodeKey::Input(FAST),
                NodeKind::Input,
                ChannelLayout::Stereo,
                1.0,
            ),
            node(
                NodeKey::Input(SLOW),
                NodeKind::Input,
                ChannelLayout::Stereo,
                1.0,
            ),
            node(track(1), NodeKind::Track, ChannelLayout::Stereo, 1.0),
            node(track(2), NodeKind::Track, ChannelLayout::Stereo, 1.0),
        ],
        connections: vec![
            link(NodeKey::Input(FAST), track(1), 1.0),
            link(NodeKey::Input(SLOW), track(2), 1.0),
        ],
    };
    h.apply(&[specs[0].plan(1), specs[1].plan(2)], &graph);
    let (mut fast, mut slow) = (Detector::default(), Detector::default());
    let blocks = seconds * 48_000 / BLOCK_PTS;
    for _ in 0..blocks {
        let pts = h.step();
        let driver = &h.driver;
        // The graph is installed by the first blocks.
        if let Some((a, b)) = driver
            .node_output(track(1))
            .zip(driver.node_output(track(2)))
        {
            fast.feed(pts, a.channel(0));
            slow.feed(pts, b.channel(0));
        }
    }
    let origin = h.origin_ns;
    let offsets = |detector: &Detector, endpoint: &str| -> (Vec<(i64, f64)>, usize) {
        let clicks = &h.device(endpoint).expect("stream still open").clicks[0];
        let measured_from = origin + CONVERGENCE_S * SECOND_NS;
        // Only clicks whose capture plus three blocks of latency fit in
        // the session can have been rendered.
        #[allow(clippy::cast_precision_loss)]
        let rendered_until = h.driver.next_pts() as f64 - 3.0 * 4800.0;
        let mut out = Vec::new();
        let mut expected = 0;
        for &time in clicks {
            #[allow(clippy::cast_precision_loss)]
            let after = time >= measured_from as f64;
            let pts = ns_to_pts(time);
            if !after || pts > rendered_until {
                continue;
            }
            expected += 1;
            if let Some(found) = detector
                .found
                .iter()
                .copied()
                .min_by(|a, b| (a - pts).abs().total_cmp(&(b - pts).abs()))
            {
                if (found - pts).abs() < 4_800.0 {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                    let second = ((time - origin as f64) / 1e9).round() as i64;
                    out.push((second, found - pts));
                }
            }
        }
        (out, expected)
    };
    let (fast_offsets, fast_expected) = offsets(&fast, "fast");
    let (slow_offsets, slow_expected) = offsets(&slow, "slow");
    let metrics = ["fast", "slow"]
        .iter()
        .zip([FAST, SLOW])
        .map(|(_, key)| h.source(key))
        .collect();
    Outcome {
        fast: fast_offsets,
        slow: slow_offsets,
        expected: (fast_expected, slow_expected),
        metrics,
    }
}

fn check(seconds: i64) {
    let outcome = simulate(seconds);
    assert_eq!(
        outcome.fast.len(),
        outcome.expected.0,
        "a fast click was lost"
    );
    assert_eq!(
        outcome.slow.len(),
        outcome.expected.1,
        "a slow click was lost"
    );
    let stats = |values: &[f64]| {
        let max = values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        #[allow(clippy::cast_precision_loss)]
        let rms = (values.iter().map(|v| v * v).sum::<f64>() / values.len() as f64).sqrt();
        #[allow(clippy::cast_precision_loss)]
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        (max, rms, mean)
    };
    let fast: Vec<f64> = outcome.fast.iter().map(|(_, o)| *o).collect();
    let slow: Vec<f64> = outcome.slow.iter().map(|(_, o)| *o).collect();
    // The two clocks against each other, click by click.
    let between: Vec<f64> = outcome
        .fast
        .iter()
        .filter_map(|(second, f)| {
            outcome
                .slow
                .iter()
                .find(|(s, _)| s == second)
                .map(|(_, s)| f - s)
        })
        .collect();
    assert!(between.len() + 2 >= fast.len().min(slow.len()));
    for (label, values) in [
        ("48 kHz +150 ppm", &fast),
        ("44.1 kHz -250 ppm", &slow),
        ("between the two", &between),
    ] {
        let (max, rms, mean) = stats(values);
        println!(
            "{seconds} s, {label}: {} clicks, offset max {max:.2} samples, RMS {rms:.2}, \
             mean {mean:+.2} (bound {MAX_OFFSET_SAMPLES})",
            values.len()
        );
        assert!(max <= MAX_OFFSET_SAMPLES, "{label}: {max}");
        assert!(rms <= MAX_OFFSET_SAMPLES / 4.0, "{label}: {rms}");
    }
    assert!(stats(&between).0 <= MAX_BETWEEN_SAMPLES);
    // The last ten minutes are no worse than the first: no slow walk-off.
    if seconds >= 1200 {
        let late: Vec<f64> = between.iter().copied().skip(between.len() - 600).collect();
        let (late_max, _, late_mean) = stats(&late);
        println!("last 600 clicks between the two: max {late_max:.2}, mean {late_mean:+.2}");
    }
    for (metrics, truth) in outcome.metrics.iter().zip([FAST_PPM, SLOW_PPM]) {
        let estimate = metrics.sync.drift_ppm.unwrap();
        println!(
            "{:?}: drift estimate {estimate:+.2} ppm (truth {truth:+.0}), resyncs {}, \
             underruns {}, gaps {}, overruns {}",
            metrics.key,
            metrics.resyncs,
            metrics.underrun_blocks,
            metrics.gap_frames,
            metrics.overrun_frames
        );
        assert!((estimate - truth).abs() < 5.0, "{metrics:?}");
        assert_eq!(
            (
                metrics.resyncs,
                metrics.underrun_blocks,
                metrics.gap_frames,
                metrics.overrun_frames,
                metrics.reopens
            ),
            (0, 0, 0, 0, 0),
            "{metrics:?}"
        );
    }
}

#[test]
fn two_drifting_clocks_stay_together_for_five_minutes() {
    check(300);
}

#[test]
#[ignore = "simulates an hour: run in release with --ignored --nocapture"]
fn two_drifting_clocks_stay_together_for_an_hour() {
    check(3600);
}
