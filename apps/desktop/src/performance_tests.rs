//! Tests of the statistics: what a session is, what its report holds, what
//! is counted of the usage, when something is sent, and that nothing is
//! read, kept or sent without the consent.

use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::mpsc::{channel, Sender as Texts};

use openrecord_application::ports::encoding::{
    BackendId, LatencyMode, QualityPreset, RateControlModeKind, VideoCodec,
};
use openrecord_application::ports::performance_reports::{Count, Ended, PerformanceReport, Trend};
use openrecord_application::ports::usage_reports::{UsageReport, Used};
use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, PixelFormat};

use super::*;

const PERIOD: Duration = Duration::from_secs(5);

/// Figures the test sets.
#[derive(Default)]
struct Fake {
    activity: Option<Activity>,
    figures: Vec<(Figure, f64)>,
    totals: Totals,
    destinations: Vec<Destination>,
    looks: Arc<AtomicUsize>,
    clips: Arc<AtomicU64>,
    rested: usize,
}

impl Readings for Fake {
    fn activity(&mut self) -> Activity {
        self.looks.fetch_add(1, Ordering::SeqCst);
        self.activity.clone().unwrap_or(Activity::Idle)
    }

    fn figures(&mut self) -> Vec<(Figure, f64)> {
        self.figures.clone()
    }

    fn totals(&mut self) -> Totals {
        self.totals
    }

    fn destinations(&mut self) -> Vec<Destination> {
        self.destinations.clone()
    }

    fn machine(&mut self) -> Machine {
        Machine {
            threads: Some(8),
            ..Machine::default()
        }
    }

    fn scene(&mut self) -> Option<SceneCounts> {
        None
    }

    fn features(&mut self) -> Features {
        Features {
            clips: Some(true),
            delay: Some(Duration::from_secs(20)),
            plugins: None,
        }
    }

    fn card_refused(&mut self) -> Option<CardRefusal> {
        Some(CardRefusal::Settings)
    }

    fn startup(&mut self) -> Option<Duration> {
        Some(Duration::from_millis(400))
    }

    fn thread_time(&mut self) -> Option<Duration> {
        None
    }

    fn clips(&mut self) -> u64 {
        self.clips.load(Ordering::Relaxed)
    }

    fn look_chosen(&mut self) -> (Option<String>, Option<bool>) {
        (Some("fr".into()), Some(true))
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
            rate_control: RateControlModeKind::Cbr,
            preset: QualityPreset::Balanced,
            latency: LatencyMode::LowLatency,
            keyframe_frames: 120,
            b_frames: 0,
            pixel_format: PixelFormat::Nv12,
        },
        encodes: 1,
        recording: true,
        streaming: false,
        paused: false,
    }
}

fn destination(id: u64, bytes: u64) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        live: true,
        queued: Duration::from_millis(40),
        so_far: StreamedTo {
            protocol: Protocol::Rtmps,
            platform: None,
            bytes,
            frames: 0,
            frames_dropped: 0,
            congestions: 0,
            reconnects: 0,
            failed: false,
        },
    }
}

/// A watch looked through at a level.
struct Rig {
    watch: Watch,
    fake: Fake,
    now: Instant,
    level: StatisticsLevel,
}

impl Rig {
    fn new(level: StatisticsLevel) -> Self {
        Self {
            watch: Watch::default(),
            fake: Fake::default(),
            now: Instant::now(),
            level,
        }
    }

    /// Look `times` more, one period apart.
    fn look(&mut self, times: usize) -> Vec<PerformanceReport> {
        (0..times)
            .filter_map(|_| {
                self.now += self.level.sample_period();
                let activity = self.fake.activity();
                let level = self.level;
                self.watch
                    .look(&activity, || level, &mut self.fake, self.now)
            })
            .collect()
    }

    fn does(&mut self, activity: Activity) {
        self.fake.activity = Some(activity);
    }
}

fn told<K: PartialEq + Copy, V: Copy>(all: &[(K, V)], wanted: K) -> Option<V> {
    all.iter()
        .find(|(key, _)| *key == wanted)
        .map(|(_, value)| *value)
}

#[test]
fn a_recording_is_told_once_when_it_ends_with_what_it_did_alone() {
    let mut rig = Rig::new(StatisticsLevel::Standard);
    // Before it: not its own.
    rig.fake.totals.run.pipelines.encode.frames_encoded = 1000;
    rig.fake.totals.run.audio_gap_blocks = 5;
    rig.fake.totals.first_frames = Some(1000);
    rig.fake.totals.page_faults = Some(u32::MAX);
    rig.does(Activity::Running(recorded(1080)));
    assert_eq!(rig.look(1), []);
    for step in 1..=20_u32 {
        rig.fake.figures = vec![
            (Figure::Cpu, f64::from(step)),
            (Figure::Memory, 300.0 + f64::from(step)),
            (Figure::Gpu, f64::NAN),
        ];
        rig.fake.totals.run.pipelines.encode.frames_encoded += 300;
        rig.fake.totals.first_frames = Some(1000 + u64::from(step) * 300);
        assert_eq!(rig.look(1), []);
    }
    rig.fake.totals.run.audio_gap_blocks = 7;
    rig.fake.totals.page_faults = Some(9);
    // A stop holds the outputs: nothing is concluded from it.
    rig.does(Activity::Unknown);
    assert_eq!(rig.look(1), []);
    rig.does(Activity::Idle);
    let reports = rig.look(3);
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!((report.samples, report.lasted), (20, PERIOD * 20));
    assert_eq!(report.ended, Ended::Stopped);
    let cpu = told(&report.figures, Figure::Cpu).unwrap();
    assert_eq!((cpu.min, cpu.max), (Some(1.0), Some(20.0)));
    assert_eq!((cpu.average, cpu.samples), (Some(10.5), 20));
    assert_eq!(told(&report.figures, Figure::Gpu), None, "no number");
    let fps = told(&report.figures, Figure::Fps).unwrap();
    assert_eq!(fps.average, Some(60.0));
    assert_eq!(told(&report.figures, Figure::Upload), None, "no stream");
    let counted = |count| told(&report.counts, count);
    assert_eq!(counted(Count::FramesEncoded), Some(6000));
    assert_eq!(counted(Count::AudioGapBlocks), Some(2));
    assert_eq!(counted(Count::PageFaults), Some(10), "past its 32 bits");
    assert_eq!(counted(Count::StreamBytes), None, "null, not zero");
    let memory: Trend = told(&report.trends, Figure::Memory).unwrap();
    assert!(memory.last > memory.first);
    assert_eq!(told(&report.trends, Figure::Cpu), None);
    assert!(report.recording && !report.streaming);
    assert_eq!(report.card_refused, None, "a card encoded it");
    assert_eq!((report.destinations, report.streams.len()), (0, 0));
    assert_eq!(
        (report.timeline.clone(), report.cost.samples_missed),
        (None, 0)
    );
    assert_eq!(rig.fake.rested, 1);
}

#[test]
fn a_recording_the_processor_encoded_says_why_the_card_did_not() {
    let mut rig = Rig::new(StatisticsLevel::Standard);
    let mut running = recorded(1080);
    running.video.backend = BackendId::new("software.media-foundation");
    rig.does(Activity::Running(running));
    rig.look(20);
    rig.does(Activity::Idle);
    let reports = rig.look(3);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].card_refused, Some(CardRefusal::Settings));
}

#[test]
fn a_short_recording_a_pause_and_a_sleep_are_not_measured() {
    let mut rig = Rig::new(StatisticsLevel::Standard);
    rig.does(Activity::Running(recorded(1080)));
    rig.look(4);
    // Paused for a minute.
    rig.does(Activity::Running(Running {
        paused: true,
        ..recorded(1080)
    }));
    rig.look(12);
    // Asleep for an hour.
    rig.does(Activity::Running(recorded(1080)));
    rig.now += Duration::from_hours(1);
    rig.look(1);
    rig.does(Activity::Idle);
    assert_eq!(rig.look(1), []);
}

#[test]
fn other_settings_and_too_long_a_time_start_another_session() {
    let mut rig = Rig::new(StatisticsLevel::Standard);
    rig.does(Activity::Running(recorded(1080)));
    rig.look(8);
    let streamed = Running {
        streaming: true,
        encodes: 2,
        ..recorded(1440)
    };
    // One was live before this session; the other joins it.
    rig.fake.destinations = vec![destination(1, 5_000)];
    rig.does(Activity::Running(streamed));
    let first = rig.look(1).remove(0);
    assert_eq!((first.video.height, first.ended), (1080, Ended::Changed));
    rig.fake.totals.run.bytes_sent += 3_750_000;
    rig.fake.destinations = vec![destination(1, 7_000), destination(2, 900)];
    rig.look(8);
    // The first starts its counters again after a reconnection.
    rig.fake.destinations[0].so_far.bytes = 100;
    rig.look(1);
    rig.does(Activity::Idle);
    let second = rig.look(1).remove(0);
    assert_eq!((second.video.height, second.encodes), (1440, 2));
    assert_eq!(second.destinations, 2);
    let upload = told(&second.figures, Figure::Upload).unwrap();
    assert_eq!(upload.max, Some(6000.0));
    let queue = told(&second.figures, Figure::StreamQueue).unwrap();
    assert_eq!(queue.max, Some(40.0));
    let sent: Vec<_> = second.streams.iter().map(|to| to.bytes).collect();
    assert_eq!(sent, [100, 900]);

    rig.fake.destinations.clear();
    rig.does(Activity::Running(recorded(1080)));
    let a_day = 24 * 3600 / 5;
    let split = rig.look(a_day);
    assert_eq!((split.len(), split[0].ended), (1, Ended::Split));
}

#[test]
fn a_diagnostic_course_stays_bounded_and_keeps_its_averages() {
    let mut rig = Rig::new(StatisticsLevel::Diagnostic);
    rig.fake.figures = vec![(Figure::Cpu, 4.0)];
    rig.does(Activity::Running(recorded(1080)));
    rig.look(1);
    rig.look(3 * 3600);
    let report = rig.watch.close(&mut rig.fake).unwrap();
    assert_eq!(report.ended, Ended::Closed);
    let timeline = report.timeline.unwrap();
    assert_eq!(
        timeline.every,
        Duration::from_secs(20),
        "each two became one"
    );
    for (figure, points) in &timeline.points {
        assert!((300..=720).contains(&points.len()), "{}", points.len());
        let cpu = *figure == Figure::Cpu;
        let same = points.iter().all(|point| *point == cpu.then_some(4.0));
        assert!(same, "{}", figure.name());
    }
}

#[test]
fn a_look_that_came_late_is_counted_as_the_cost_of_measuring() {
    let mut rig = Rig::new(StatisticsLevel::Standard);
    rig.does(Activity::Running(recorded(1080)));
    rig.look(8);
    rig.now += Duration::from_secs(8);
    rig.look(1);
    rig.does(Activity::Idle);
    let report = rig.look(1).remove(0);
    assert_eq!(report.cost.samples_missed, 1);
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("openrecord-stats-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn holds(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn usage_counts_what_was_started_and_for_how_long() {
    let dir = TempDir::new("usage");
    let file = dir.0.join(USAGE_FILE);
    // An hour short of eight whole days: a slow computer stays in the eighth.
    let before = SystemTime::now() - Duration::from_hours(8 * 24 - 1);
    UsageLog::begin(&file, "1.0.0", true, before).end();
    let log = UsageLog::begin(&file, "1.0.0", false, before);
    let mut now = Instant::now();
    let mut usage = Usage::new(log, 0, now);
    let mut fake = Fake::default();
    // What cannot be sent yet stays in the totals; then the first look tells it.
    let full = usage.look(&Activity::Idle, &mut fake, now, || false);
    assert_eq!(full, None);
    let first = usage
        .look(&Activity::Idle, &mut fake, now, || true)
        .unwrap();
    assert_eq!((first.days, first.totals.get(Used::Starts)), (8, 2));
    assert_eq!(
        (first.language.as_deref(), first.dark),
        (Some("fr"), Some(true))
    );

    fake.destinations = vec![destination(1, 0), destination(2, 0)];
    fake.clips.store(3, Ordering::Relaxed);
    let live = Activity::Running(Running {
        streaming: true,
        encodes: 2,
        ..recorded(1080)
    });
    let recording = Activity::Running(recorded(1080));
    for activity in [
        &live,
        &live,
        &Activity::Unknown,
        &live,
        &recording,
        &Activity::Idle,
        &recording,
    ] {
        now += Duration::from_millis(5500);
        assert_eq!(usage.look(activity, &mut fake, now, || true), None);
    }
    usage.end(now);
    let kept = std::fs::read_to_string(&file).unwrap();
    for line in [
        "running no",
        "recordings 2",
        "streams 1",
        "multistreams 1",
        "multi_encodes 1",
        "delayed_streams 1",
        "clips 3",
        "open_seconds 38",
        "recording_seconds 33",
        "streaming_seconds 22",
    ] {
        assert!(kept.lines().any(|kept| kept == line), "{line} in\n{kept}");
    }
}

/// Hands every text to the test, and answers what it is told to.
struct Server(Texts<String>, Result<(), NotReceived>);

impl PerformanceReports for Server {
    fn written(&self, report: &PerformanceReport) -> String {
        format!("performance {}", report.samples)
    }

    fn usage_written(&self, _: &UsageReport) -> String {
        "usage".into()
    }

    fn send(&self, written: &str) -> Result<(), NotReceived> {
        let _ = self.0.send(written.into());
        self.1
    }
}

/// The statistics kept in `dir`.
fn kept_in(dir: &TempDir, first_start: bool) -> Statistics {
    Statistics::in_dir(Some(&dir.0), first_start)
}

#[test]
fn each_is_measured_only_after_its_own_yes_also_at_the_next_start() {
    let dir = TempDir::new("rule");
    let may = || {
        let allowed = kept_in(&dir, false).gate.read();
        [Told::Performance, Told::Usage].map(|about| allowed.may(about))
    };
    let answer = |about, consent| {
        let kept = kept_in(&dir, false).consent_to(about);
        kept.save_consent(consent).unwrap();
    };
    assert_eq!(may(), [false; 2], "nobody answered");
    answer(Told::Performance, TelemetryConsent::On);
    assert_eq!(may(), [true, false]);
    answer(Told::Usage, TelemetryConsent::On);
    answer(Told::Performance, TelemetryConsent::Off);
    assert_eq!(may(), [false, true]);
}

#[test]
fn nothing_is_read_before_a_yes_nor_after_a_no() {
    let dir = TempDir::new("consent");
    let statistics = kept_in(&dir, true);
    let read = Arc::new(AtomicUsize::new(0));
    let fake = Fake {
        activity: Some(Activity::Running(recorded(1080))),
        looks: Arc::clone(&read),
        ..Fake::default()
    };
    let (sent, texts) = channel();
    let period = Duration::from_millis(2);
    let measuring = start(&statistics, fake, Server(sent, Ok(())), period);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(read.load(Ordering::SeqCst), 0, "off until a yes");
    assert!(!dir.holds(USAGE_FILE));

    let usage = statistics.consent_to(Told::Usage);
    usage.save_consent(TelemetryConsent::On).unwrap();
    let performance = statistics.consent_to(Told::Performance);
    assert!(!statistics.gate.read().may(Told::Performance));
    assert_eq!(performance.consent().unwrap(), TelemetryConsent::Off);
    let limit = Instant::now() + Duration::from_secs(20);
    while read.load(Ordering::SeqCst) < 3 {
        assert!(Instant::now() < limit, "it looks once allowed");
        std::thread::sleep(period);
    }
    assert!(dir.holds(USAGE_FILE));

    usage.save_consent(TelemetryConsent::Off).unwrap();
    std::thread::sleep(Duration::from_millis(60));
    let after = read.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(read.load(Ordering::SeqCst), after, "a no stops it");
    assert!(!dir.holds(USAGE_FILE), "and deletes what was counted");
    // The thread ends with what was returned, and lets the server go.
    drop(measuring);
    assert!(texts.recv_timeout(Duration::from_secs(20)).is_err());
}

#[test]
fn a_no_deletes_what_waits_and_holds_even_when_it_cannot_be_saved() {
    let dir = TempDir::new("no");
    let statistics = kept_in(&dir, false);
    let consent = statistics.consent_to(Told::Performance);
    consent.save_consent(TelemetryConsent::On).unwrap();
    let outbox = &statistics.files.as_ref().unwrap().outbox;
    outbox
        .put(Told::Performance, "{}", SystemTime::now())
        .unwrap();
    assert_eq!(statistics.last_summary().as_deref(), Some("{}"));
    // A folder where its file should be: nothing can be saved there.
    let file = dir.0.join(PERFORMANCE_CONSENT_FILE);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("full")).unwrap();
    assert!(consent.save_consent(TelemetryConsent::Off).is_err());
    assert!(!statistics.gate.read().may(Told::Performance));
    assert_eq!(statistics.last_summary(), None);
    assert_eq!(outbox.oldest(SystemTime::now()), None);
    assert!(consent.save_consent(TelemetryConsent::On).is_err());
    let allowed = statistics.gate.read().may(Told::Performance);
    assert!(!allowed, "a yes not kept is no yes");
}

#[test]
fn the_totals_go_during_a_recording_and_a_summary_waits_for_its_end() {
    let dir = TempDir::new("live");
    let statistics = kept_in(&dir, false);
    for told in [Told::Performance, Told::Usage] {
        let consent = statistics.consent_to(told);
        consent.save_consent(TelemetryConsent::On).unwrap();
    }
    let outbox = &statistics.files.as_ref().unwrap().outbox;
    let today = SystemTime::now();
    outbox.put(Told::Performance, "summary", today).unwrap();
    let fake = Fake {
        activity: Some(Activity::Running(recorded(1080))),
        ..Fake::default()
    };
    // Something was done before: due at the first look.
    let before = today - Duration::from_hours(1);
    UsageLog::begin(dir.0.join(USAGE_FILE), "1.0.0", false, before).end();
    let (sent, texts) = channel();
    let period = Duration::from_millis(2);
    let measuring = start(&statistics, fake, Server(sent, Ok(())), period);
    let first = texts.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(first, "usage");
    assert!(texts.recv_timeout(Duration::from_millis(80)).is_err());
    assert!(outbox.oldest_of(Told::Performance, today).is_some());
    drop(measuring);
}

/// What a sender did at `now` with a text waiting and `answer` given.
fn sent_at(
    sender: &mut Sender,
    statistics: &Statistics,
    now: Instant,
    answer: Result<(), NotReceived>,
) -> usize {
    let (sent, texts) = channel();
    sender.send(statistics, &Server(sent, answer), now, None);
    texts.try_iter().count()
}

#[test]
fn what_cannot_be_sent_is_kept_and_tried_again_later_and_later() {
    let dir = TempDir::new("sender");
    let statistics = kept_in(&dir, false);
    let outbox = &statistics.files.as_ref().unwrap().outbox;
    let put = || {
        let now = SystemTime::now();
        outbox.put(Told::Performance, "{}", now).unwrap();
    };
    let waits = || outbox.oldest(SystemTime::now()).is_some();
    let mut sender = Sender::new(Arc::new(AtomicBool::new(false)));
    let now = Instant::now();
    put();
    assert_eq!(sent_at(&mut sender, &statistics, now, Ok(())), 0, "not yet");
    sender.hurry(now);
    assert_eq!(
        sent_at(&mut sender, &statistics, now, Ok(())),
        0,
        "not allowed"
    );
    let consent = statistics.consent_to(Told::Performance);
    consent.save_consent(TelemetryConsent::On).unwrap();

    let later = Err(NotReceived::Later);
    assert_eq!(sent_at(&mut sender, &statistics, now, later), 1);
    assert!(waits());
    // A new summary does not shorten the wait of a server that is down.
    sender.hurry(now);
    assert_eq!(sent_at(&mut sender, &statistics, now, later), 0);
    for _ in 0..12 {
        let at = sender.next;
        assert_eq!(sent_at(&mut sender, &statistics, at, later), 1);
    }
    assert!(sender.next <= Instant::now() + LONGEST_RETRY * 3 / 2);
    assert!(sender.next >= Instant::now() + LONGEST_RETRY / 3);
    let at = sender.next;
    assert_eq!(sent_at(&mut sender, &statistics, at, Ok(())), 1);
    assert!(!waits(), "sent once");
    put();
    let refused = Err(NotReceived::Refused);
    assert_eq!(sent_at(&mut sender, &statistics, at, refused), 1);
    assert!(!waits(), "one the server never takes is dropped");
}

#[test]
fn each_report_has_an_id_of_its_own() {
    let ids: std::collections::HashSet<_> = (0..100).map(|_| random_id()).collect();
    assert_eq!(ids.len(), 100);
}
