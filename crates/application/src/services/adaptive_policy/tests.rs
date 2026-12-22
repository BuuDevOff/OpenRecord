//! The adaptive policy driven by fake monitors: readings made of resource
//! and output samples as the adapters report them, and controls that keep
//! what they were asked.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_domain::ids::DestinationId;

use super::*;
use crate::ports::resources::{DroppedFrames, OutputMeters, ResourceMonitor};
use crate::ports::streaming::OutputCounters;

/// A resource monitor that reports what the test sets.
#[derive(Default)]
struct FakeMonitor {
    now: Mutex<ResourceSnapshot>,
}

impl FakeMonitor {
    fn set_cpu(&self, percent: f32) {
        self.now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .system_cpu_percent = Some(percent);
    }
}

impl ResourceMonitor for FakeMonitor {
    fn sample(&self) -> ResourceSnapshot {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Output meters that report what the test sets.
#[derive(Default)]
struct FakeMeters {
    now: Mutex<OutputSnapshot>,
}

impl FakeMeters {
    fn lose(&self, lost: u64) {
        self.now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .dropped = Some(DroppedFrames {
            lost,
            frames: 1_000,
        });
    }
}

impl OutputMeters for FakeMeters {
    fn sample(&self) -> OutputSnapshot {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Controls that keep every call, and a recording's bitrate as the shared
/// encoder would give it.
#[derive(Default)]
struct FakeControls {
    preview: Mutex<Vec<PreviewLevel>>,
    stream: Mutex<Vec<u8>>,
    /// Whether a recording shares the encoder.
    recording: Mutex<bool>,
    /// Every share the recording was encoded at, in order.
    recording_percent: Mutex<Vec<u8>>,
    refuse_stream: Mutex<bool>,
    announced: Mutex<Vec<AdaptiveChange>>,
    /// The leave given with each stream share.
    leaves: Mutex<Vec<bool>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeControls {
    fn previews(&self) -> Vec<PreviewLevel> {
        lock(&self.preview).clone()
    }

    fn streams(&self) -> Vec<u8> {
        lock(&self.stream).clone()
    }

    fn recording_percents(&self) -> Vec<u8> {
        lock(&self.recording_percent).clone()
    }

    fn announced(&self) -> Vec<AdaptiveChange> {
        lock(&self.announced).clone()
    }
}

impl PreviewLoadControl for FakeControls {
    fn set_preview_level(&self, level: PreviewLevel) {
        lock(&self.preview).push(level);
    }
}

impl StreamRateControl for FakeControls {
    fn set_stream_percent(&self, percent: u8, recording_allowed: bool) -> Result<(), String> {
        if *lock(&self.refuse_stream) {
            return Err("The encoder could not change its bitrate.".into());
        }
        let recording = *lock(&self.recording);
        if recording && !recording_allowed && percent < 100 {
            return Err("A recording shares the stream's encoder.".into());
        }
        lock(&self.stream).push(percent);
        lock(&self.leaves).push(recording_allowed);
        if recording {
            lock(&self.recording_percent).push(percent);
        }
        Ok(())
    }
}

impl AdaptiveAnnouncer for FakeControls {
    fn announce(&self, change: &AdaptiveChange) {
        lock(&self.announced).push(*change);
    }
}

struct Rig {
    monitor: FakeMonitor,
    meters: FakeMeters,
    controls: Arc<FakeControls>,
    runner: AdaptiveRunner,
    streams: Vec<DestinationStatus>,
}

const ON: AdaptivePolicyPreferences = AdaptivePolicyPreferences {
    enabled: true,
    may_lower_recording: false,
    stream_floor_percent: 50,
};

const ALL: OutputsNow = OutputsNow {
    previewing: true,
    streaming: true,
    recording: false,
};

impl Rig {
    fn new(preferences: AdaptivePolicyPreferences) -> Self {
        let controls = Arc::new(FakeControls::default());
        let runner = AdaptiveRunner::new(
            AdaptivePolicy::new(preferences, AdaptiveThresholds::DEFAULT),
            Arc::clone(&controls) as Arc<dyn PreviewLoadControl>,
            Arc::clone(&controls) as Arc<dyn StreamRateControl>,
            Arc::clone(&controls) as Arc<dyn AdaptiveAnnouncer>,
        );
        Self {
            monitor: FakeMonitor::default(),
            meters: FakeMeters::default(),
            controls,
            runner,
            streams: Vec::new(),
        }
    }

    fn record(&self, on: bool) {
        *lock(&self.controls.recording) = on;
    }

    /// One reading of the fakes, as the desktop's sampler takes it.
    fn tick(&mut self, now: OutputsNow) -> Vec<AdaptiveChange> {
        self.runner
            .sample(&self.monitor, &self.meters, &self.streams, now)
    }

    fn ticks(&mut self, count: u32, now: OutputsNow) -> Vec<AdaptiveChange> {
        (0..count).flat_map(|_| self.tick(now)).collect()
    }

    fn level(&self) -> (PreviewLevel, u8) {
        let policy = self.runner.policy();
        (policy.preview_level(), policy.stream_percent())
    }
}

#[test]
fn the_encoder_load_is_the_outputs_own_or_the_encode_engine_the_app_keeps_busy() {
    let resources = ResourceSnapshot {
        video_encode_percent: Some(70.0),
        ..ResourceSnapshot::default()
    };
    let mut outputs = OutputSnapshot::default();
    let load = |outputs: &OutputSnapshot| {
        LoadReading::from_samples(&resources, outputs, &[]).encoder_load_percent
    };
    assert_eq!(load(&outputs), Some(70.0));
    outputs.encoder_load_percent = Some(20.0);
    assert_eq!(load(&outputs), Some(20.0));
}

fn destination(dropped: u64, congested: bool) -> DestinationStatus {
    DestinationStatus {
        destination: DestinationId::from_raw(1),
        status: LinkStatus::Live {
            bitrate_kbps: 6_000,
            dropped_frames: dropped,
            congested,
        },
        counters: OutputCounters {
            dropped_gop: dropped,
            ..OutputCounters::default()
        },
        live_for: Some(Duration::from_secs(5)),
    }
}

#[test]
fn off_by_default_it_never_steps_under_any_load() {
    let mut rig = Rig::new(AdaptivePolicyPreferences::default());
    rig.monitor.set_cpu(100.0);
    for lost in 0..30 {
        rig.meters.lose(lost * 10);
        assert_eq!(rig.tick(ALL), Vec::<AdaptiveChange>::new());
    }
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
    assert_eq!(rig.controls.previews(), Vec::<PreviewLevel>::new());
    assert_eq!(rig.controls.streams(), Vec::<u8>::new());
    assert_eq!(rig.controls.announced(), Vec::<AdaptiveChange>::new());
}

#[test]
fn under_load_it_lowers_the_preview_first_then_the_stream_down_to_the_floor() {
    let mut rig = Rig::new(ON);
    rig.monitor.set_cpu(97.0);
    // Two loaded readings are not enough.
    assert_eq!(rig.ticks(2, ALL), Vec::<AdaptiveChange>::new());
    rig.ticks(1, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Reduced, 100));
    rig.ticks(3, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 100));
    rig.ticks(3, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 85));
    rig.ticks(3 * 10, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 50), "the floor holds");
    assert_eq!(
        rig.controls.previews(),
        [PreviewLevel::Reduced, PreviewLevel::Lowest]
    );
    assert_eq!(rig.controls.streams(), [85, 70, 55, 50]);
    // Every step was announced, in order, and each lowers.
    let announced = rig.controls.announced();
    assert_eq!(announced.len(), 6);
    assert!(announced.iter().all(AdaptiveChange::lowers));
    assert!(announced
        .iter()
        .all(|change| change.reason() == StepReason::Loaded));
}

#[test]
fn without_permission_it_never_touches_a_recording_however_loaded() {
    let mut rig = Rig::new(ON);
    rig.record(true);
    let recording = OutputsNow {
        recording: true,
        ..ALL
    };
    rig.monitor.set_cpu(100.0);
    for lost in 0..60 {
        rig.meters.lose(lost);
        rig.tick(recording);
    }
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 100));
    assert_eq!(
        rig.controls.streams(),
        Vec::<u8>::new(),
        "no stream step at all"
    );
    assert_eq!(rig.controls.recording_percents(), Vec::<u8>::new());
    assert!(rig
        .controls
        .announced()
        .iter()
        .all(|change| matches!(change, AdaptiveChange::Preview { .. })));
}

#[test]
fn a_recording_that_joins_a_lowered_stream_gets_the_full_bitrate_back_at_once() {
    let mut rig = Rig::new(ON);
    let streaming = OutputsNow {
        previewing: false,
        ..ALL
    };
    rig.monitor.set_cpu(99.0);
    rig.ticks(6, streaming);
    assert_eq!(rig.level(), (PreviewLevel::Full, 70));

    rig.record(true);
    let changes = rig.tick(OutputsNow {
        recording: true,
        ..streaming
    });
    assert_eq!(
        changes,
        [AdaptiveChange::StreamBitrate {
            from_percent: 70,
            to_percent: 100,
            reason: StepReason::RecordingJoined,
            recording_shares: true,
        }]
    );
    assert_eq!(rig.controls.recording_percents(), [100]);
    // Still loaded: nothing more is lowered while the recording runs.
    rig.ticks(
        30,
        OutputsNow {
            recording: true,
            ..streaming
        },
    );
    assert_eq!(rig.controls.recording_percents(), [100]);
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
}

#[test]
fn with_permission_the_stream_and_the_recording_it_shares_go_down_together() {
    let mut rig = Rig::new(AdaptivePolicyPreferences {
        may_lower_recording: true,
        ..ON
    });
    rig.record(true);
    let recording = OutputsNow {
        previewing: false,
        ..ALL
    };
    let recording = OutputsNow {
        recording: true,
        ..recording
    };
    rig.monitor.set_cpu(95.0);
    rig.ticks(3, recording);
    assert_eq!(rig.controls.recording_percents(), [85]);
    let announced = rig.controls.announced();
    assert!(matches!(
        announced[..],
        [AdaptiveChange::StreamBitrate {
            recording_shares: true,
            ..
        }]
    ));
    assert!(announced[0].sentence().contains("recording"));

    // Taking the permission back gives the recording its bitrate back.
    let changes = rig.runner.set_preferences(ON, recording);
    assert_eq!(changes.len(), 1);
    assert_eq!(rig.controls.recording_percents(), [85, 100]);
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
}

#[test]
fn a_leave_taken_back_while_no_recording_runs_reaches_the_lowered_stream() {
    let mut rig = Rig::new(AdaptivePolicyPreferences {
        may_lower_recording: true,
        ..ON
    });
    let streaming = OutputsNow {
        previewing: false,
        ..ALL
    };
    rig.monitor.set_cpu(99.0);
    rig.ticks(3, streaming);
    assert_eq!(*lock(&rig.controls.leaves), [true]);
    let changes = rig.runner.set_preferences(ON, streaming);
    assert_eq!(changes, Vec::<AdaptiveChange>::new(), "nothing to announce");
    // The same share again, with the leave now in force.
    assert_eq!(rig.controls.streams(), [85, 85]);
    assert_eq!(*lock(&rig.controls.leaves), [true, false]);
}

#[test]
fn when_the_load_falls_it_steps_back_up_the_last_step_first() {
    let mut rig = Rig::new(ON);
    rig.monitor.set_cpu(96.0);
    rig.ticks(12, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 70));

    rig.monitor.set_cpu(20.0);
    // Nine eased readings are not enough.
    assert_eq!(rig.ticks(9, ALL), Vec::<AdaptiveChange>::new());
    rig.ticks(1, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 85));
    rig.ticks(10, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 100));
    rig.ticks(10, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Reduced, 100));
    rig.ticks(10, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
    assert_eq!(
        rig.ticks(50, ALL),
        Vec::<AdaptiveChange>::new(),
        "nothing left to raise"
    );
    assert_eq!(rig.controls.streams(), [85, 70, 85, 100]);
    assert_eq!(
        rig.controls.previews(),
        [
            PreviewLevel::Reduced,
            PreviewLevel::Lowest,
            PreviewLevel::Reduced,
            PreviewLevel::Full
        ]
    );
    let raised: Vec<_> = rig
        .controls
        .announced()
        .into_iter()
        .filter(|change| change.reason() == StepReason::Eased)
        .collect();
    assert_eq!(raised.len(), 4);
    assert!(raised.iter().all(|change| !change.lowers()));
}

#[test]
fn a_load_between_the_limits_holds_and_restarts_both_counts() {
    let mut rig = Rig::new(ON);
    rig.monitor.set_cpu(95.0);
    rig.ticks(2, ALL);
    rig.monitor.set_cpu(80.0);
    rig.ticks(1, ALL);
    rig.monitor.set_cpu(95.0);
    assert_eq!(
        rig.ticks(2, ALL),
        Vec::<AdaptiveChange>::new(),
        "the count started again"
    );
    rig.ticks(1, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Reduced, 100));
    rig.monitor.set_cpu(80.0);
    assert_eq!(
        rig.ticks(40, ALL),
        Vec::<AdaptiveChange>::new(),
        "in between: no step up"
    );
}

#[test]
fn nothing_measured_is_no_evidence() {
    let mut rig = Rig::new(ON);
    // Neither CPU, GPU, encoder nor any counter: hold.
    assert_eq!(rig.ticks(40, ALL), Vec::<AdaptiveChange>::new());
    rig.monitor.set_cpu(95.0);
    rig.ticks(2, ALL);
    *lock(&rig.monitor.now) = ResourceSnapshot::default();
    rig.ticks(5, ALL);
    rig.monitor.set_cpu(95.0);
    rig.ticks(1, ALL);
    assert_eq!(
        rig.level(),
        (PreviewLevel::Reduced, 100),
        "unknown readings neither counted nor reset the run"
    );
}

#[test]
fn lost_frames_and_congestion_count_as_load_even_with_an_idle_cpu() {
    let mut rig = Rig::new(ON);
    rig.monitor.set_cpu(10.0);
    rig.meters.lose(0);
    rig.tick(ALL);
    for lost in 1..=3 {
        rig.meters.lose(lost);
        rig.tick(ALL);
    }
    assert_eq!(rig.level(), (PreviewLevel::Reduced, 100));

    // A total that stays the same is not a loss; one that went down is
    // a new output, not a loss either.
    rig.meters.lose(0);
    assert_eq!(rig.ticks(3, ALL), Vec::<AdaptiveChange>::new());

    rig.streams = vec![destination(0, true)];
    rig.ticks(3, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 100));
    rig.streams = vec![destination(5, false)];
    rig.tick(ALL);
    for dropped in [6, 7] {
        rig.streams = vec![destination(dropped, false)];
        rig.tick(ALL);
    }
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 85));
}

#[test]
fn turning_it_off_puts_everything_back_at_once() {
    let mut rig = Rig::new(ON);
    rig.monitor.set_cpu(99.0);
    rig.ticks(9, ALL);
    assert_eq!(rig.level(), (PreviewLevel::Lowest, 85));
    let changes = rig
        .runner
        .set_preferences(AdaptivePolicyPreferences::DEFAULT, ALL);
    assert_eq!(changes.len(), 2);
    assert!(changes
        .iter()
        .all(|change| change.reason() == StepReason::PolicyChanged && !change.lowers()));
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
    assert_eq!(rig.controls.streams().last(), Some(&100));
    assert_eq!(rig.controls.previews().last(), Some(&PreviewLevel::Full));
    assert_eq!(rig.ticks(30, ALL), Vec::<AdaptiveChange>::new());
}

#[test]
fn a_higher_floor_raises_the_stream_to_it() {
    let mut rig = Rig::new(ON);
    let streaming = OutputsNow {
        previewing: false,
        ..ALL
    };
    rig.monitor.set_cpu(99.0);
    rig.ticks(30, streaming);
    assert_eq!(rig.level(), (PreviewLevel::Full, 50));
    rig.runner.set_preferences(
        AdaptivePolicyPreferences {
            stream_floor_percent: 75,
            ..ON
        },
        streaming,
    );
    assert_eq!(rig.level(), (PreviewLevel::Full, 75));
    assert_eq!(rig.controls.streams().last(), Some(&75));
}

#[test]
fn a_step_the_encoder_refuses_is_taken_back_and_not_asked_again_on_that_stream() {
    let mut rig = Rig::new(ON);
    let streaming = OutputsNow {
        previewing: false,
        ..ALL
    };
    *lock(&rig.controls.refuse_stream) = true;
    rig.monitor.set_cpu(99.0);
    assert_eq!(rig.ticks(3, streaming), Vec::<AdaptiveChange>::new());
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
    assert_eq!(rig.controls.announced(), Vec::<AdaptiveChange>::new());
    // The encoder would take it now, but the stream is not asked again.
    *lock(&rig.controls.refuse_stream) = false;
    assert_eq!(rig.ticks(30, streaming), Vec::<AdaptiveChange>::new());
    assert_eq!(rig.controls.streams(), Vec::<u8>::new());
    // A new stream is asked again.
    rig.tick(OutputsNow::default());
    rig.ticks(3, streaming);
    assert_eq!(rig.level(), (PreviewLevel::Full, 85));
}

#[test]
fn a_stream_that_ends_is_forgotten_and_the_next_starts_full() {
    let mut rig = Rig::new(ON);
    let streaming = OutputsNow {
        previewing: false,
        ..ALL
    };
    rig.monitor.set_cpu(99.0);
    rig.ticks(3, streaming);
    assert_eq!(rig.level(), (PreviewLevel::Full, 85));
    rig.monitor.set_cpu(10.0);
    assert_eq!(
        rig.ticks(1, OutputsNow::default()),
        Vec::<AdaptiveChange>::new()
    );
    assert_eq!(rig.level(), (PreviewLevel::Full, 100));
}

#[test]
fn invalid_preferences_read_as_off() {
    let mut rig = Rig::new(AdaptivePolicyPreferences {
        stream_floor_percent: 5,
        ..ON
    });
    assert!(!rig.runner.policy().preferences().enabled);
    rig.monitor.set_cpu(100.0);
    assert_eq!(rig.ticks(10, ALL), Vec::<AdaptiveChange>::new());
}

#[test]
fn the_sentences_say_what_changed_and_name_no_device_or_destination() {
    let lowered = AdaptiveChange::StreamBitrate {
        from_percent: 100,
        to_percent: 85,
        reason: StepReason::Loaded,
        recording_shares: false,
    };
    assert!(lowered.sentence().contains("85 %"));
    assert!(!lowered.sentence().contains("recording"));
    let back = AdaptiveChange::StreamBitrate {
        from_percent: 85,
        to_percent: 100,
        reason: StepReason::Eased,
        recording_shares: false,
    };
    assert!(back.sentence().contains("full bitrate"));
    for to in [
        PreviewLevel::Full,
        PreviewLevel::Reduced,
        PreviewLevel::Lowest,
    ] {
        let change = AdaptiveChange::Preview {
            from: PreviewLevel::Full,
            to,
            reason: StepReason::Loaded,
        };
        assert!(change
            .sentence()
            .starts_with("Adaptive policy: the preview"));
    }
}

#[test]
fn preview_levels_step_one_at_a_time() {
    assert_eq!(PreviewLevel::Full.lower(), Some(PreviewLevel::Reduced));
    assert_eq!(PreviewLevel::Reduced.lower(), Some(PreviewLevel::Lowest));
    assert_eq!(PreviewLevel::Lowest.lower(), None);
    assert_eq!(PreviewLevel::Lowest.higher(), Some(PreviewLevel::Reduced));
    assert_eq!(PreviewLevel::Reduced.higher(), Some(PreviewLevel::Full));
    assert_eq!(PreviewLevel::Full.higher(), None);
}
