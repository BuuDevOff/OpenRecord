//! Tests of the performance statistics: what a session is, what its
//! report holds, and that nothing is read or sent without the consent.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};

use openrecord_application::ports::encoding::{BackendId, VideoCodec};
use openrecord_application::ports::fault_reports::NotReceived;
use openrecord_application::ports::telemetry_consent::InMemoryTelemetryConsent;
use openrecord_application::services::encode_loop::LatencyHistogram;
use openrecord_media_core::FrameRate;
use openrecord_telemetry::MediaMetrics;

use super::*;

/// Figures the test sets.
#[derive(Default)]
struct Fake {
    activity: Option<Activity>,
    encoded: LatencyHistogram,
    bytes_sent: u64,
    drops: FrameDrops,
    cpu: f64,
    looks: Arc<AtomicUsize>,
    rested: usize,
}

impl Readings for Fake {
    fn activity(&mut self) -> Activity {
        self.looks.fetch_add(1, Ordering::SeqCst);
        self.activity.clone().unwrap_or(Activity::Idle)
    }

    fn gauges(&mut self) -> Vec<(Gauge, f64)> {
        vec![(Gauge::Cpu, self.cpu), (Gauge::Gpu, f64::NAN)]
    }

    fn totals(&mut self) -> Totals {
        Totals {
            timings: RunTimings {
                bytes_sent: self.bytes_sent,
                ..MediaMetrics::new().timings_with(&self.encoded)
            },
            drops: self.drops,
            audio_gaps: 0,
        }
    }

    fn destinations(&mut self) -> usize {
        2
    }

    fn machine(&mut self) -> Machine {
        Machine {
            threads: Some(8),
            ..Machine::default()
        }
    }

    fn rest(&mut self) {
        self.rested += 1;
    }
}

fn recorded(height: u32) -> Running {
    Running {
        video: EncodedVideo {
            backend: BackendId::new("hardware.nvenc"),
            codec: VideoCodec::H264,
            width: 1920,
            height,
            frame_rate: FrameRate { num: 60, den: 1 },
            bitrate_kbps: Some(6000),
        },
        encodes: 1,
        recording: true,
        streaming: false,
        paused: false,
    }
}

/// `watch` looking `times` more, one period apart from `now` on.
fn looks(
    watch: &mut Watch,
    fake: &mut Fake,
    now: &mut Instant,
    times: usize,
) -> Vec<PerformanceReport> {
    (0..times)
        .filter_map(|_| {
            *now += SAMPLE_PERIOD;
            watch.look(fake, *now)
        })
        .collect()
}

#[test]
fn a_recording_is_told_once_when_it_ends_with_what_it_did_alone() {
    let (mut watch, mut fake, mut now) = (Watch::default(), Fake::default(), Instant::now());
    // Before it: not its own.
    fake.encoded.record(Duration::from_millis(100));
    fake.drops.canvas = 5;
    fake.activity = Some(Activity::Running(recorded(1080)));
    assert_eq!(looks(&mut watch, &mut fake, &mut now, 1), []);
    for step in 1..=20 {
        fake.cpu = f64::from(step);
        fake.encoded.record(Duration::from_millis(3));
        assert_eq!(looks(&mut watch, &mut fake, &mut now, 1), []);
    }
    fake.drops.canvas = 7;
    // A stop holds the outputs: nothing is concluded from it.
    fake.activity = Some(Activity::Unknown);
    assert_eq!(looks(&mut watch, &mut fake, &mut now, 1), []);
    fake.activity = Some(Activity::Idle);
    let reports = looks(&mut watch, &mut fake, &mut now, 3);
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!((report.samples, report.lasted), (20, SAMPLE_PERIOD * 20));
    assert_eq!(
        report.gauges,
        [(
            Gauge::Cpu,
            Spread {
                average: 10.5,
                p95: 19.0,
                peak: 20.0
            }
        )],
        "a figure that is no number is not told"
    );
    assert_eq!(report.frames, Some(20));
    assert_eq!(report.timings.len(), 1, "what was not timed is absent");
    assert_eq!(report.timings[0].1.p99, Some(Duration::from_millis(3)));
    assert_eq!((report.drops.canvas, report.destinations), (2, 0));
    assert!(report.recording && !report.streaming);
    assert_eq!(report.machine.threads, Some(8));
    assert_eq!(fake.rested, 3);
}

#[test]
fn a_short_recording_a_pause_and_a_sleep_are_not_measured() {
    let (mut watch, mut fake, mut now) = (Watch::default(), Fake::default(), Instant::now());
    fake.activity = Some(Activity::Running(recorded(1080)));
    looks(&mut watch, &mut fake, &mut now, 4);
    // Paused for a minute.
    fake.activity = Some(Activity::Running(Running {
        paused: true,
        ..recorded(1080)
    }));
    looks(&mut watch, &mut fake, &mut now, 12);
    // Asleep for an hour.
    fake.activity = Some(Activity::Running(recorded(1080)));
    now += Duration::from_secs(3600);
    looks(&mut watch, &mut fake, &mut now, 1);
    fake.activity = Some(Activity::Idle);
    assert_eq!(looks(&mut watch, &mut fake, &mut now, 1), []);
}

#[test]
fn other_settings_and_too_long_a_time_start_another_session() {
    let (mut watch, mut fake, mut now) = (Watch::default(), Fake::default(), Instant::now());
    fake.activity = Some(Activity::Running(recorded(1080)));
    looks(&mut watch, &mut fake, &mut now, 8);
    fake.activity = Some(Activity::Running(Running {
        streaming: true,
        encodes: 2,
        ..recorded(1440)
    }));
    let first = looks(&mut watch, &mut fake, &mut now, 1);
    assert_eq!(first[0].video.height, 1080);
    fake.bytes_sent += 3_750_000;
    looks(&mut watch, &mut fake, &mut now, 8);
    fake.activity = Some(Activity::Idle);
    let second = looks(&mut watch, &mut fake, &mut now, 1).remove(0);
    assert_eq!((second.video.height, second.encodes), (1440, 2));
    assert!(second.streaming);
    assert_eq!(second.destinations, 2);
    let upload = second.gauges.iter().find(|(g, _)| *g == Gauge::Upload);
    assert_eq!(upload.unwrap().1.peak, 6000.0);

    fake.activity = Some(Activity::Running(recorded(1080)));
    let a_day = 24 * 3600 / 5;
    assert_eq!(looks(&mut watch, &mut fake, &mut now, a_day).len(), 1);
}

/// Hands every report to the test.
struct Told(Sender<PerformanceReport>);

impl PerformanceReports for Told {
    fn send(&self, report: &PerformanceReport) -> Result<(), NotReceived> {
        let _ = self.0.send(report.clone());
        Err(NotReceived::Later)
    }
}

#[test]
fn nothing_is_read_before_a_yes_nor_after_a_no() {
    let kept = Arc::new(InMemoryTelemetryConsent::default());
    let statistics = Statistics::new(Arc::clone(&kept) as _);
    let read = Arc::new(AtomicUsize::new(0));
    let fake = Fake {
        activity: Some(Activity::Running(recorded(1080))),
        looks: Arc::clone(&read),
        ..Fake::default()
    };
    let (told, reports) = channel();
    let period = Duration::from_millis(2);
    let measuring = start(&statistics, fake, Told(told), period);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(read.load(Ordering::SeqCst), 0, "off until a yes");

    statistics.save_consent(TelemetryConsent::On).unwrap();
    assert_eq!(kept.consent().unwrap(), TelemetryConsent::On);
    let limit = Instant::now() + Duration::from_secs(20);
    while read.load(Ordering::SeqCst) < 3 {
        assert!(Instant::now() < limit, "it looks once allowed");
        std::thread::sleep(period);
    }

    statistics.save_consent(TelemetryConsent::Off).unwrap();
    std::thread::sleep(Duration::from_millis(60));
    let after = read.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(read.load(Ordering::SeqCst), after, "a no stops it");
    // The thread ends with what was returned, and lets the reports go.
    drop(measuring);
    assert!(reports.recv_timeout(Duration::from_secs(20)).is_err());
}

/// A store that cannot save.
struct Refusing;

impl TelemetryConsentStore for Refusing {
    fn consent(&self) -> Result<TelemetryConsent, ApplicationError> {
        Ok(TelemetryConsent::On)
    }

    fn save_consent(&self, _: TelemetryConsent) -> Result<(), ApplicationError> {
        Err(ApplicationError::Adapter("the disk is full".into()))
    }
}

#[test]
fn a_no_holds_even_when_it_cannot_be_saved() {
    let statistics = Statistics::new(Arc::new(Refusing));
    assert!(statistics.gate.read().on);
    assert!(statistics.save_consent(TelemetryConsent::Off).is_err());
    assert!(!statistics.gate.read().on);
    assert!(statistics.save_consent(TelemetryConsent::On).is_err());
    assert!(!statistics.gate.read().on, "a yes not kept is no yes");
}
