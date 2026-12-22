//! The adaptive policy of the running app, over fake monitors, meters,
//! outputs and an in-memory preferences store.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use openrecord_domain::ids::DestinationId;

use super::*;
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::resources::{FrameDrops, OutputSnapshot, ResourceSnapshot};
use crate::ports::streaming::{DestinationStatus, LinkStatus, OutputCounters};
use crate::services::adaptive_policy::StepReason;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A resource monitor that reports what the test sets and counts its
/// samples.
#[derive(Default)]
struct FakeMonitor {
    now: Mutex<ResourceSnapshot>,
    samples: AtomicU64,
}

impl ResourceMonitor for FakeMonitor {
    fn sample(&self) -> ResourceSnapshot {
        self.samples.fetch_add(1, Ordering::SeqCst);
        *lock(&self.now)
    }
}

/// Output meters, media meters, stream statuses and running outputs that
/// report what the test sets and count every call.
#[derive(Default)]
struct FakeOutputs {
    now: Mutex<OutputsNow>,
    media: Mutex<MediaSnapshot>,
    statuses: Mutex<Vec<DestinationStatus>>,
    calls: AtomicU64,
}

impl FakeOutputs {
    fn called(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

impl RunningOutputs for FakeOutputs {
    fn now(&self) -> OutputsNow {
        self.called();
        *lock(&self.now)
    }
}

impl OutputMeters for FakeOutputs {
    fn sample(&self) -> OutputSnapshot {
        self.called();
        OutputSnapshot::default()
    }
}

impl MediaMeters for FakeOutputs {
    fn sample(&self) -> MediaSnapshot {
        self.called();
        *lock(&self.media)
    }
}

impl StreamStatusPort for FakeOutputs {
    fn statuses(&self) -> Vec<DestinationStatus> {
        self.called();
        lock(&self.statuses).clone()
    }

    fn subscribe(&self) -> Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

/// The stream's rate control, as the shared encoder takes it.
#[derive(Default)]
struct FakeStream {
    shares: Mutex<Vec<u8>>,
    recording: Mutex<bool>,
}

impl StreamRateControl for FakeStream {
    fn set_stream_percent(&self, percent: u8, recording_allowed: bool) -> Result<(), String> {
        if *lock(&self.recording) && !recording_allowed && percent < 100 {
            return Err("A recording shares the stream's encoder.".into());
        }
        lock(&self.shares).push(percent);
        Ok(())
    }
}

struct Rig {
    monitor: Arc<FakeMonitor>,
    made: Arc<AtomicU64>,
    outputs: Arc<FakeOutputs>,
    stream: Arc<FakeStream>,
    store: Arc<InMemoryPreferencesStore>,
    service: Arc<AdaptiveService>,
}

const ON: AdaptivePolicyPreferences = AdaptivePolicyPreferences {
    enabled: true,
    may_lower_recording: false,
    stream_floor_percent: 50,
};

/// No step taken.
const NONE: Vec<AdaptiveChange> = Vec::new();

const STREAMING: OutputsNow = OutputsNow {
    previewing: true,
    streaming: true,
    recording: false,
};

impl Rig {
    fn new(saved: Option<AdaptivePolicyPreferences>) -> Self {
        let store = Arc::new(InMemoryPreferencesStore::default());
        if let Some(saved) = saved {
            store.save_adaptive_policy(saved).unwrap();
        }
        let monitor = Arc::new(FakeMonitor::default());
        let made = Arc::new(AtomicU64::new(0));
        let outputs = Arc::new(FakeOutputs::default());
        let stream = Arc::new(FakeStream::default());
        let factory = {
            let monitor = Arc::clone(&monitor);
            let made = Arc::clone(&made);
            Box::new(move || {
                made.fetch_add(1, Ordering::SeqCst);
                Arc::clone(&monitor) as Arc<dyn ResourceMonitor>
            })
        };
        let service = Arc::new(AdaptiveService::new(
            Arc::clone(&store) as Arc<dyn PreferencesStore>,
            AdaptiveSources {
                monitor: factory,
                meters: Arc::clone(&outputs) as _,
                media: Arc::clone(&outputs) as _,
                streams: Arc::clone(&outputs) as _,
                outputs: Arc::clone(&outputs) as _,
            },
            Arc::clone(&stream) as Arc<dyn StreamRateControl>,
        ));
        Self {
            monitor,
            made,
            outputs,
            stream,
            store,
            service,
        }
    }

    fn load(&self, cpu: Option<f32>) {
        lock(&self.monitor.now).system_cpu_percent = cpu;
    }

    fn run(&self, now: OutputsNow) {
        *lock(&self.outputs.now) = now;
        *lock(&self.stream.recording) = now.recording;
    }

    fn readings(&self, count: u32) -> Vec<AdaptiveChange> {
        (0..count).flat_map(|_| self.service.read_once()).collect()
    }

    fn samples(&self) -> u64 {
        self.monitor.samples.load(Ordering::SeqCst)
    }

    fn shares(&self) -> Vec<u8> {
        lock(&self.stream.shares).clone()
    }
}

#[test]
fn off_by_default_nothing_is_made_sampled_asked_or_changed_under_any_load() {
    let rig = Rig::new(None);
    rig.load(Some(100.0));
    rig.run(STREAMING);
    *lock(&rig.outputs.statuses) = vec![congested(40)];

    assert_eq!(
        rig.service.preferences(),
        AdaptivePolicyPreferences::DEFAULT
    );
    assert_eq!(rig.readings(60), NONE);

    assert_eq!(rig.made.load(Ordering::SeqCst), 0, "no monitor is made");
    assert_eq!(rig.samples(), 0, "the system is never sampled");
    assert_eq!(
        rig.outputs.calls.load(Ordering::SeqCst),
        0,
        "no output is asked"
    );
    assert_eq!(
        rig.shares(),
        Vec::<u8>::new(),
        "the stream's rate is never touched"
    );
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Full);
    assert_eq!(rig.service.board().take(), NONE, "nothing is announced");
    assert_eq!(
        rig.store.adaptive_policy().unwrap(),
        None,
        "nothing is saved"
    );
}

#[test]
fn turned_on_it_lowers_the_preview_then_the_stream_and_announces_each_step() {
    let rig = Rig::new(None);
    rig.run(STREAMING);
    rig.load(Some(99.0));
    assert_eq!(rig.service.set_preferences(ON).unwrap(), NONE);
    assert_eq!(rig.store.adaptive_policy().unwrap(), Some(ON), "saved");

    rig.readings(3);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Reduced);
    rig.readings(3);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Lowest);
    rig.readings(3);
    assert_eq!(rig.shares(), vec![85]);
    assert_eq!(rig.made.load(Ordering::SeqCst), 1, "one monitor, kept");

    let announced = rig.service.board().take();
    assert_eq!(announced.len(), 3);
    assert!(announced.iter().all(AdaptiveChange::lowers));
    assert_eq!(rig.service.board().take(), NONE, "each step is told once");
}

#[test]
fn saved_preferences_are_in_force_from_the_start() {
    let rig = Rig::new(Some(ON));
    assert_eq!(rig.service.preferences(), ON);
    rig.run(STREAMING);
    rig.load(Some(97.0));
    rig.readings(3);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Reduced);
}

#[test]
fn without_leave_a_recording_on_the_stream_is_never_lowered() {
    let rig = Rig::new(Some(ON));
    rig.run(OutputsNow {
        recording: true,
        ..STREAMING
    });
    rig.load(Some(100.0));
    rig.readings(40);
    assert!(
        rig.shares().iter().all(|&share| share == 100),
        "{:?}",
        rig.shares()
    );
    // Only the preview gave way.
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Lowest);
}

#[test]
fn turned_off_everything_goes_back_and_the_monitor_is_released() {
    let rig = Rig::new(Some(ON));
    rig.run(STREAMING);
    rig.load(Some(100.0));
    rig.readings(9);
    assert_eq!(rig.shares(), vec![85]);
    rig.service.board().take();

    let held = Arc::strong_count(&rig.monitor);
    let back = rig
        .service
        .set_preferences(AdaptivePolicyPreferences {
            enabled: false,
            ..ON
        })
        .unwrap();
    assert_eq!(back.len(), 2, "{back:?}");
    assert_eq!(rig.shares(), vec![85, 100]);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Full);
    assert_eq!(rig.service.board().take(), back, "each step back is told");

    assert_eq!(
        Arc::strong_count(&rig.monitor),
        held - 1,
        "the service let its monitor go"
    );
    let sampled = rig.samples();
    let asked = rig.outputs.calls.load(Ordering::SeqCst);
    assert_eq!(rig.readings(30), NONE);
    assert_eq!(rig.samples(), sampled);
    assert_eq!(rig.outputs.calls.load(Ordering::SeqCst), asked);
}

#[test]
fn a_floor_out_of_bounds_changes_nothing() {
    let rig = Rig::new(None);
    let refused = rig.service.set_preferences(AdaptivePolicyPreferences {
        stream_floor_percent: 10,
        ..ON
    });
    assert_eq!(refused, Err(AdaptiveSettingsError::Invalid));
    assert_eq!(
        rig.service.preferences(),
        AdaptivePolicyPreferences::DEFAULT
    );
    assert_eq!(rig.store.adaptive_policy().unwrap(), None);
}

#[test]
fn the_media_figures_count_the_frames_lost_when_the_meters_do_not() {
    let rig = Rig::new(Some(ON));
    rig.run(OutputsNow {
        previewing: true,
        ..OutputsNow::default()
    });
    // No CPU or GPU figure: before the media figures measure anything the
    // readings are no evidence.
    rig.load(None);
    assert_eq!(rig.readings(12), NONE);
    // The first count is the baseline; three that grew are a load.
    let mut lost = 0;
    for _ in 0..4 {
        lost += 5;
        lock(&rig.outputs.media).drops = FrameDrops {
            capture: lost,
            ..FrameDrops::default()
        };
        rig.service.read_once();
    }
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Reduced);
}

#[test]
fn the_destinations_are_read_only_while_a_stream_runs() {
    let rig = Rig::new(Some(ON));
    rig.load(Some(10.0));
    *lock(&rig.outputs.statuses) = vec![congested(3)];
    rig.run(OutputsNow {
        previewing: true,
        ..OutputsNow::default()
    });
    // A congested destination of the last stream is not this load.
    assert_eq!(rig.readings(5), NONE);
    rig.run(STREAMING);
    rig.readings(3);
    assert_eq!(rig.service.board().preview_level(), PreviewLevel::Reduced);
}

#[test]
fn the_board_keeps_the_newest_steps_only() {
    let board = AdaptiveBoard::default();
    for share in 0..u8::try_from(MAX_WAITING + 5).unwrap() {
        board.announce(&AdaptiveChange::StreamBitrate {
            from_percent: 100,
            to_percent: share,
            reason: StepReason::Loaded,
            recording_shares: false,
        });
    }
    let kept = board.take();
    assert_eq!(kept.len(), MAX_WAITING);
    assert!(matches!(
        kept[0],
        AdaptiveChange::StreamBitrate { to_percent: 5, .. }
    ));
    for level in [
        PreviewLevel::Lowest,
        PreviewLevel::Reduced,
        PreviewLevel::Full,
    ] {
        board.set_preview_level(level);
        assert_eq!(board.preview_level(), level);
    }
}

#[test]
fn the_loop_reads_until_it_is_dropped() {
    let rig = Rig::new(Some(ON));
    rig.load(Some(20.0));
    let running = rig.service.start(Duration::from_millis(5)).unwrap();
    // Generous: a loaded machine may run the thread late.
    let deadline = Instant::now() + Duration::from_secs(20);
    while rig.samples() < 3 {
        assert!(Instant::now() < deadline, "the loop took no reading");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(running);
    let stopped = rig.samples();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.samples(), stopped, "no reading after the drop");
}

fn congested(dropped: u64) -> DestinationStatus {
    DestinationStatus {
        destination: DestinationId::from_raw(1),
        status: LinkStatus::Live {
            bitrate_kbps: 6_000,
            dropped_frames: dropped,
            congested: true,
        },
        counters: OutputCounters {
            dropped_gop: dropped,
            ..OutputCounters::default()
        },
        live_for: Some(Duration::from_secs(5)),
    }
}

/// A stream whose encoder takes until the test lets it go to switch.
struct SlowStream {
    switching: std::sync::mpsc::Sender<()>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl StreamRateControl for SlowStream {
    fn set_stream_percent(&self, _: u8, _: bool) -> Result<(), String> {
        let _ = self.switching.send(());
        let _ = lock(&self.release).recv();
        Ok(())
    }
}

#[test]
fn the_preferences_and_a_stop_never_wait_on_a_bitrate_switch() {
    const LONG: Duration = Duration::from_secs(60);
    let store = Arc::new(InMemoryPreferencesStore::default());
    store.save_adaptive_policy(ON).unwrap();
    let outputs = Arc::new(FakeOutputs::default());
    *lock(&outputs.now) = OutputsNow {
        previewing: false,
        ..STREAMING
    };
    let monitor = Arc::new(FakeMonitor::default());
    lock(&monitor.now).system_cpu_percent = Some(100.0);
    let (switching, on_switch) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    let service = Arc::new(AdaptiveService::new(
        store,
        AdaptiveSources {
            monitor: Box::new(move || Arc::clone(&monitor) as Arc<dyn ResourceMonitor>),
            meters: Arc::clone(&outputs) as _,
            media: Arc::clone(&outputs) as _,
            streams: Arc::clone(&outputs) as _,
            outputs: outputs as _,
        },
        Arc::new(SlowStream {
            switching,
            release: Mutex::new(released),
        }),
    ));
    let mut running = service.start(Duration::from_millis(1)).unwrap();
    on_switch.recv_timeout(LONG).expect("the policy switches");

    // The encoder is still switching: the page draws the preferences and
    // the exit asks the thread to stop all the same.
    let (answer, answered) = std::sync::mpsc::channel();
    let asked = Arc::clone(&service);
    let asking = std::thread::spawn(move || {
        let preferences = asked.preferences();
        running.ask_stop();
        let _ = answer.send(preferences);
        running
    });
    let drawn = answered.recv_timeout(LONG);
    drop(release);
    assert_eq!(drawn, Ok(ON), "answered while the encoder switched");
    drop(asking.join().unwrap());
}
