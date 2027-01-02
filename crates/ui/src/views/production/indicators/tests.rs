//! The transport bar's indicators: their levels and sentences, pure, and
//! the readout in a headless window over fakes of the resource monitor,
//! the outputs' meters, the recorder and the stream (ADR-0040), drawn
//! into memory, nothing on screen.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::ports::resources::{
    DroppedFrames, FreeSpace, OutputMeters, OutputSnapshot, ResourceMonitor, ResourceSnapshot,
};
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, OutputCounters, StreamFailure, StreamStatusPort,
};
use openrecord_application::ports::volume_space::SpaceLevel;
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::*;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::motion::TOOLTIP_DELAY;
use crate::views::production::readout::DASH;
use crate::views::production::sampling::SAMPLE_PERIOD;
use crate::views::production::ProductionView;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

// ----- levels and sentences --------------------------------------------------

fn calm() -> ResourceSnapshot {
    ResourceSnapshot {
        process_cpu_percent: Some(12.0),
        system_cpu_percent: Some(40.0),
        process_memory_bytes: Some(300 * MIB),
        process_resident_bytes: None,
        process_gpu_engine: None,
        system_memory_used_bytes: Some(12 * GIB),
        system_memory_total_bytes: Some(64 * GIB),
        process_gpu_percent: Some(8.0),
        system_gpu_percent: Some(21.0),
        process_gpu_memory_bytes: Some(512 * MIB),
        video_encode_percent: None,
    }
}

fn read(resources: &ResourceSnapshot, outputs: &OutputSnapshot, running: bool) -> Indicators {
    Indicators::new(&Reading {
        resources,
        outputs,
        sampling: Sampling::Running,
        running,
        dropped_before: None,
        language: Language::English,
    })
}

#[test]
fn a_percentage_is_high_from_its_threshold_and_very_high_from_the_next() {
    for (thresholds, high, very_high) in [
        (Thresholds::BUSY, 85.0, 95.0),
        (Thresholds::MEMORY, 90.0, 95.0),
        (Thresholds::ENCODER, 85.0, 95.0),
    ] {
        assert_eq!(thresholds.level(None), Level::Normal);
        assert_eq!(thresholds.level(Some(f32::NAN)), Level::Normal);
        assert_eq!(thresholds.level(Some(0.0)), Level::Normal);
        assert_eq!(thresholds.level(Some(high - 0.1)), Level::Normal);
        assert_eq!(thresholds.level(Some(high)), Level::High);
        assert_eq!(thresholds.level(Some(very_high - 0.1)), Level::High);
        assert_eq!(thresholds.level(Some(very_high)), Level::VeryHigh);
        assert_eq!(thresholds.level(Some(100.0)), Level::VeryHigh);
    }
}

#[test]
fn a_calm_computer_leaves_every_indicator_quiet() {
    let shown = read(&calm(), &OutputSnapshot::default(), false);
    for indicator in [&shown.cpu, &shown.gpu, &shown.memory, &shown.vram] {
        assert_eq!(indicator.level, Level::Normal, "{}", indicator.label);
    }
    assert_eq!(shown.cpu.value, "12 %");
    assert_eq!(
        shown.cpu.tip,
        "CPU: Open Record uses 12 %; the processor is 40 % busy in all."
    );
    assert_eq!(
        shown.memory.tip,
        "Memory: Open Record uses 300 MiB; 12.0 GiB of 64.0 GiB in use on this computer."
    );
    assert_eq!(shown.vram.tip, "Video memory: Open Record uses 512 MiB.");
    assert_eq!(shown.encoder, None);
    assert_eq!(shown.dropped, None);
    assert_eq!(shown.disk, None);
    assert_eq!(shown.alert_of(true), None);
    assert_eq!(shown.alert_of(false), None);
    assert_eq!(
        shown.label,
        "Open Record uses CPU 12 %; GPU 8 %; memory 300 MiB; video memory 512 MiB. \
         Shows details."
    );
}

#[test]
fn the_sentences_speak_french() {
    let busy = ResourceSnapshot {
        system_cpu_percent: Some(88.0),
        system_gpu_percent: Some(97.0),
        ..calm()
    };
    let outputs = OutputSnapshot {
        encoder_load_percent: Some(40.0),
        dropped: Some(DroppedFrames {
            lost: 1,
            frames: 400,
        }),
        free_space: Some(FreeSpace {
            available: 3 * GIB,
            total: 1024 * GIB,
            level: SpaceLevel::Low,
        }),
    };
    let shown = Indicators::new(&Reading {
        resources: &busy,
        outputs: &outputs,
        sampling: Sampling::Running,
        running: true,
        dropped_before: None,
        language: Language::French,
    });
    assert_eq!(
        shown.cpu.tip,
        "CPU\u{a0}: le processeur est chargé à 88 % au total\u{a0}; des images peuvent être \
         perdues. Fermez d’autres applications ou baissez les réglages de sortie."
    );
    assert_eq!(
        shown.memory.tip,
        "Mémoire\u{a0}: Open Record utilise 300 MiB\u{a0}; 12.0 GiB sur 64.0 GiB utilisés sur \
         cet ordinateur."
    );
    assert_eq!(shown.encoder.as_ref().map(|e| e.label), Some("Enc"));
    let dropped = shown.dropped.as_ref().expect("shown");
    assert_eq!(dropped.label, "Pertes");
    assert!(
        dropped
            .tip
            .starts_with("Images perdues\u{a0}: 1\u{a0}image depuis"),
        "{}",
        dropped.tip
    );
    let disk = shown.disk.as_ref().expect("shown");
    assert_eq!(disk.label, "Disque");
    assert!(
        disk.tip.starts_with("Disque\u{a0}: 3.0 GiB libres"),
        "{}",
        disk.tip
    );
    assert!(
        shown
            .label
            .starts_with("Open Record utilise CPU 12 %, élevé\u{a0}; GPU 8 %, très élevé\u{a0}; "),
        "{}",
        shown.label
    );
    let (_, tips) = shown.alert_of(true).expect("the GPU is very high");
    assert!(
        tips.starts_with("Élevé aussi\u{a0}: GPU 8 %\u{a0}; images perdues 1\u{a0}; disque "),
        "{tips}"
    );
}

#[test]
fn cpu_and_gpu_follow_how_busy_the_whole_computer_is() {
    let busy = ResourceSnapshot {
        system_cpu_percent: Some(88.0),
        system_gpu_percent: Some(97.0),
        ..calm()
    };
    let shown = read(&busy, &OutputSnapshot::default(), false);
    // Open Record's own share is the figure; the computer's is the level.
    assert_eq!(shown.cpu.value, "12 %");
    assert_eq!(shown.cpu.level, Level::High);
    assert_eq!(
        shown.cpu.tip,
        "CPU: the processor is 88 % busy in all; frames may be lost. Close other apps or \
         lower the output settings."
    );
    assert_eq!(shown.gpu.level, Level::VeryHigh);
    assert!(shown.gpu.tip.contains("frames are likely lost"));
    assert!(shown.label.contains("CPU 12 %, high; GPU 8 %, very high;"));
    // The compact readout leaves the GPU out, so it marks it.
    let (level, tips) = shown.alert_of(true).expect("the GPU is very high");
    assert_eq!(*level, Level::VeryHigh);
    assert_eq!(*tips, "Also high: GPU 8 %.");
    assert_eq!(shown.alert_of(false), None, "the full bar shows the GPU");
}

#[test]
fn memory_follows_the_share_of_the_computers_memory_in_use() {
    for (used, level) in [
        (57 * GIB, Level::Normal),
        (58 * GIB, Level::High),
        (61 * GIB, Level::VeryHigh),
    ] {
        let snapshot = ResourceSnapshot {
            system_memory_used_bytes: Some(used),
            ..calm()
        };
        let shown = read(&snapshot, &OutputSnapshot::default(), false);
        assert_eq!(shown.memory.level, level, "{used} bytes of 64 GiB");
    }
    let unknown = ResourceSnapshot {
        system_memory_total_bytes: None,
        ..calm()
    };
    let shown = read(&unknown, &OutputSnapshot::default(), false);
    assert_eq!(shown.memory.level, Level::Normal);
    assert_eq!(shown.memory.tip, "Memory: Open Record uses 300 MiB.");
}

#[test]
fn nothing_measured_is_a_dash_and_quiet() {
    let shown = Indicators::default();
    for indicator in [&shown.cpu, &shown.gpu, &shown.memory, &shown.vram] {
        assert_eq!(indicator.value, DASH, "{}", indicator.label);
        assert_eq!(indicator.level, Level::Normal, "{}", indicator.label);
        assert!(
            indicator.tip.ends_with("not measured."),
            "{}",
            indicator.tip
        );
    }
}

#[test]
fn a_priming_sample_shows_no_rate_and_no_level_from_a_rate() {
    let busy = ResourceSnapshot {
        system_cpu_percent: Some(99.0),
        ..calm()
    };
    let outputs = OutputSnapshot {
        encoder_load_percent: Some(99.0),
        dropped: Some(DroppedFrames {
            lost: 40,
            frames: 400,
        }),
        free_space: None,
    };
    let shown = Indicators::new(&Reading {
        resources: &busy,
        outputs: &outputs,
        sampling: Sampling::Priming,
        running: true,
        dropped_before: None,
        language: Language::English,
    });
    assert_eq!(shown.cpu.value, DASH);
    assert_eq!(shown.cpu.level, Level::Normal);
    assert_eq!(shown.encoder, None, "a load is a rate");
    let dropped = shown.dropped.expect("the count is shown");
    assert_eq!(dropped.value, "40");
    assert_eq!(
        dropped.level,
        Level::Normal,
        "no earlier read to compare with"
    );
    assert_eq!(shown.memory.value, "300 MiB", "bytes are instantaneous");
}

#[test]
fn the_encoders_load_shows_only_while_a_port_gives_it() {
    let shown = read(&calm(), &OutputSnapshot::default(), true);
    assert_eq!(shown.encoder, None);
    let outputs = OutputSnapshot {
        encoder_load_percent: Some(91.0),
        ..OutputSnapshot::default()
    };
    let encoder = read(&calm(), &outputs, true)
        .encoder
        .expect("the load is given");
    assert_eq!(encoder.value, "91 %");
    assert_eq!(encoder.level, Level::High);
    assert_eq!(
        encoder.tip,
        "Encoder: 91 % busy; frames may be lost. Lower the resolution, the frame rate or the \
         encoder preset."
    );
}

#[test]
fn the_encoders_load_is_the_systems_encode_engine_while_an_output_runs() {
    let encoding = ResourceSnapshot {
        video_encode_percent: Some(96.0),
        ..calm()
    };
    let shown = read(&encoding, &OutputSnapshot::default(), true);
    let encoder = shown.encoder.as_ref().expect("the engine is busy");
    assert_eq!(encoder.value, "96 %");
    assert_eq!(encoder.level, Level::VeryHigh);
    // A stream without a recording: the bar has room for it.
    let in_bar: Vec<Kind> = shown
        .figures(false)
        .iter()
        .map(|figure| figure.kind)
        .collect();
    assert_eq!(in_bar, [Kind::Cpu, Kind::Encoder, Kind::Gpu, Kind::Memory]);
    // An output's own reading comes first, and nothing shows while none
    // runs.
    let outputs = OutputSnapshot {
        encoder_load_percent: Some(12.0),
        ..OutputSnapshot::default()
    };
    let own = read(&encoding, &outputs, true).encoder.expect("given");
    assert_eq!(own.value, "12 %");
    assert_eq!(
        read(&encoding, &OutputSnapshot::default(), false).encoder,
        None
    );
}

#[test]
fn counts_and_shares_fit_their_slots() {
    assert_eq!(short_count(0), "0");
    assert_eq!(short_count(9_999), "9999");
    assert_eq!(short_count(10_000), "10k");
    assert_eq!(short_count(999_999), "999k");
    assert_eq!(short_count(1_000_000), "1M");
    assert_eq!(lost_share(0, 0, Language::English), None);
    assert_eq!(
        lost_share(0, 3_000, Language::English).as_deref(),
        Some("0.0 %")
    );
    assert_eq!(
        lost_share(1, 3_000, Language::English).as_deref(),
        Some("< 0.1 %")
    );
    assert_eq!(
        lost_share(12, 3_000, Language::English).as_deref(),
        Some("0.4 %")
    );
    assert_eq!(
        lost_share(3_000, 3_000, Language::English).as_deref(),
        Some("100.0 %")
    );
}

#[test]
fn dropped_frames_are_high_while_they_rise_and_very_high_above_one_percent() {
    let at = |lost, frames| DroppedFrames { lost, frames };
    // Not rising: quiet, whatever the total.
    assert_eq!(
        dropped_level(at(500, 1_000), Some(at(500, 940))),
        Level::Normal
    );
    assert_eq!(dropped_level(at(0, 60), None), Level::Normal);
    // 1 of the last 60 frames: 1.7 %.
    assert_eq!(dropped_level(at(1, 60), Some(at(0, 0))), Level::VeryHigh);
    // 1 of the last 200 frames: 0.5 %.
    assert_eq!(
        dropped_level(at(11, 1_200), Some(at(10, 1_000))),
        Level::High
    );
    // Exactly 1 % is not above it.
    assert_eq!(dropped_level(at(2, 200), Some(at(0, 0))), Level::High);
    // Frames lost and none handled.
    assert_eq!(dropped_level(at(3, 100), Some(at(1, 100))), Level::VeryHigh);
    // A lower count belongs to new outputs: it counts from 0.
    assert_eq!(
        dropped_level(at(1, 1_000), Some(at(50, 9_000))),
        Level::High
    );
}

#[test]
fn dropped_frames_show_only_while_an_output_runs() {
    let outputs = OutputSnapshot {
        dropped: Some(DroppedFrames {
            lost: 12,
            frames: 3_000,
        }),
        ..OutputSnapshot::default()
    };
    assert_eq!(read(&calm(), &outputs, false).dropped, None);
    let shown = read(&calm(), &outputs, true);
    let dropped = shown.dropped.as_ref().expect("an output runs");
    assert_eq!(dropped.value, "12");
    assert_eq!(dropped.level, Level::High, "12 since nothing");
    assert!(
        dropped
            .tip
            .starts_with("Dropped: 12 frames lost since the outputs started (0.4 %), and still"),
        "{}",
        dropped.tip
    );
    assert!(shown.label.contains("dropped frames 12, high"));
    let quiet = Indicators::new(&Reading {
        resources: &calm(),
        outputs: &outputs,
        sampling: Sampling::Running,
        running: true,
        dropped_before: outputs.dropped,
        language: Language::English,
    });
    assert_eq!(
        quiet.dropped.expect("shown").tip,
        "Dropped: 12 frames lost since the outputs started (0.4 %)."
    );
    let none = OutputSnapshot {
        dropped: Some(DroppedFrames {
            lost: 0,
            frames: 60,
        }),
        ..OutputSnapshot::default()
    };
    assert_eq!(
        read(&calm(), &none, true).dropped.expect("shown").tip,
        "Dropped: no frame lost since the outputs started."
    );
}

#[test]
fn disk_space_takes_the_level_of_the_recorders_watch() {
    for (level, shown_level, words) in [
        (
            SpaceLevel::Ample,
            Level::Normal,
            "free where the recording is written.",
        ),
        (SpaceLevel::Low, Level::High, "which is low"),
        (
            SpaceLevel::Critical,
            Level::VeryHigh,
            "under the stop level",
        ),
    ] {
        let outputs = OutputSnapshot {
            free_space: Some(FreeSpace {
                available: 3 * GIB + GIB / 5,
                total: 1024 * GIB,
                level,
            }),
            ..OutputSnapshot::default()
        };
        let disk = read(&calm(), &outputs, true).disk.expect("watched");
        assert_eq!(disk.value, "3.2 GiB");
        assert_eq!(disk.level, shown_level, "{level:?}");
        assert!(disk.tip.contains(words), "{}", disk.tip);
    }
}

#[test]
fn a_state_redraws_only_for_a_change_and_quietens_when_sampling_stops() {
    let busy = ResourceSnapshot {
        system_cpu_percent: Some(97.0),
        ..calm()
    };
    let outputs = OutputSnapshot {
        encoder_load_percent: Some(50.0),
        dropped: Some(DroppedFrames {
            lost: 0,
            frames: 60,
        }),
        free_space: Some(FreeSpace {
            available: 3 * GIB,
            total: 1024 * GIB,
            level: SpaceLevel::Low,
        }),
    };
    let mut state = IndicatorState::default();
    assert!(state.apply(&busy, &outputs, Sampling::Priming, true));
    assert!(state.apply(&busy, &outputs, Sampling::Running, true));
    assert_eq!(state.shown().cpu.level, Level::VeryHigh);
    assert!(!state.apply(&busy, &outputs, Sampling::Running, true));
    // Frames lost since the last read: dropped frames rise.
    let losing = OutputSnapshot {
        dropped: Some(DroppedFrames {
            lost: 30,
            frames: 120,
        }),
        ..outputs
    };
    assert!(state.apply(&busy, &losing, Sampling::Running, true));
    assert_eq!(
        state.shown().dropped.as_ref().map(|dropped| dropped.level),
        Some(Level::VeryHigh)
    );
    // The same count at the next read: quiet again.
    assert!(state.apply(&busy, &losing, Sampling::Running, true));
    assert_eq!(
        state.shown().dropped.as_ref().map(|dropped| dropped.level),
        Some(Level::Normal)
    );
    assert!(!state.apply(&busy, &losing, Sampling::Running, true));
    // Sampling stops: rates are dashes, the load is left out, bytes and
    // the disk's level stay as last read.
    assert!(state.stop());
    let shown = state.shown();
    assert_eq!(shown.cpu.value, DASH);
    assert_eq!(shown.cpu.level, Level::Normal);
    assert_eq!(shown.encoder, None);
    assert_eq!(shown.memory.value, "300 MiB");
    assert_eq!(
        shown.disk.as_ref().map(|disk| disk.level),
        Some(Level::High)
    );
    assert!(!state.stop());
}

#[test]
fn the_readout_keeps_cpu_and_ram_when_compact_and_makes_room_for_the_outputs() {
    let labels = |shown: &Indicators, compact: bool| -> Vec<&'static str> {
        shown
            .figures(compact)
            .into_iter()
            .map(|indicator| indicator.label)
            .collect()
    };
    let idle = read(&calm(), &OutputSnapshot::default(), false);
    assert_eq!(labels(&idle, true), ["CPU", "RAM"]);
    assert_eq!(labels(&idle, false), ["CPU", "GPU", "RAM", "VRAM"]);
    let encoding = OutputSnapshot {
        encoder_load_percent: Some(97.0),
        ..OutputSnapshot::default()
    };
    let shown = read(&calm(), &encoding, false);
    assert_eq!(labels(&shown, false), ["CPU", "Enc", "GPU", "RAM"]);
    // Live without a recording: no disk.
    let live = OutputSnapshot {
        dropped: Some(DroppedFrames {
            lost: 0,
            frames: 60,
        }),
        ..encoding
    };
    let shown = read(&calm(), &live, true);
    assert_eq!(labels(&shown, false), ["CPU", "Enc", "RAM", "Drop"]);
    assert_eq!(labels(&shown, true), ["CPU", "RAM"]);
    // The compact bar marks the encoder it leaves out.
    let (level, tips) = shown.alert_of(true).expect("the encoder is very high");
    assert_eq!(*level, Level::VeryHigh);
    assert_eq!(*tips, "Also high: encoder 97 %.");
    assert_eq!(shown.alert_of(false), None);
    // Recording too: the disk takes the encoder's place, which the full
    // bar marks now.
    let recording = OutputSnapshot {
        free_space: Some(FreeSpace {
            available: 100 * GIB,
            total: 1024 * GIB,
            level: SpaceLevel::Ample,
        }),
        ..live
    };
    let shown = read(&calm(), &recording, true);
    assert_eq!(labels(&shown, false), ["CPU", "RAM", "Drop", "Disk"]);
    assert_eq!(
        shown.alert_of(false).map(|(level, _)| *level),
        Some(Level::VeryHigh)
    );
}

// ----- the readout in a window -----------------------------------------------

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// A monitor that measures what the test sets.
#[derive(Default)]
struct FakeMonitor(Mutex<ResourceSnapshot>);

impl ResourceMonitor for FakeMonitor {
    fn sample(&self) -> ResourceSnapshot {
        *self.0.lock().expect("the snapshot lock")
    }
}

/// Outputs that report what the test sets.
#[derive(Default)]
struct FakeMeters(Mutex<OutputSnapshot>);

impl FakeMeters {
    fn set(&self, snapshot: OutputSnapshot) {
        *self.0.lock().expect("the snapshot lock") = snapshot;
    }
}

impl OutputMeters for FakeMeters {
    fn sample(&self) -> OutputSnapshot {
        *self.0.lock().expect("the snapshot lock")
    }
}

/// A recorder that records, or not, as the test says.
struct FakeRecorder(RecorderStatus);

impl FakeRecorder {
    /// Recording for 99:59:59, the widest time the timer shows.
    fn recording() -> Self {
        Self(RecorderStatus::Recording {
            path: PathBuf::from("Clip.mp4"),
            recorded: Duration::from_secs(99 * 3_600 + 59 * 60 + 59),
            note: None,
            paused: false,
        })
    }

    fn ready() -> Self {
        Self(RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: None,
            problem: None,
        })
    }
}

impl Recorder for FakeRecorder {
    fn status(&self) -> RecorderStatus {
        self.0.clone()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::Busy)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// A stream live on two channels, the second failed.
struct FakeLive {
    channels: Mutex<Vec<DestinationId>>,
}

impl GoLive for FakeLive {
    fn status(&self) -> LiveStatus {
        LiveStatus::Live { destinations: 2 }
    }

    fn start(&self) -> Result<usize, LiveError> {
        Ok(2)
    }

    fn stop(&self) -> Result<(), LiveError> {
        Ok(())
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        Ok(())
    }
}

impl StreamStatusPort for FakeLive {
    fn statuses(&self) -> Vec<DestinationStatus> {
        let channels = self.channels.lock().expect("the channels lock");
        let longest = Some(Duration::from_secs(99 * 3_600 + 59 * 60 + 59));
        channels
            .iter()
            .enumerate()
            .map(|(index, &destination)| DestinationStatus {
                destination,
                status: if index == 0 {
                    LinkStatus::Live {
                        bitrate_kbps: 50_000,
                        dropped_frames: 0,
                        congested: false,
                    }
                } else {
                    LinkStatus::Failed {
                        reason: StreamFailure::Tls,
                    }
                },
                counters: OutputCounters::default(),
                live_for: if index == 0 { longest } else { None },
            })
            .collect()
    }

    fn subscribe(&self) -> crossbeam_channel::Receiver<DestinationStatus> {
        crossbeam_channel::never()
    }
}

struct Opened {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    monitor: Arc<FakeMonitor>,
    meters: Arc<FakeMeters>,
}

/// The view in a window `width` x `height`, recording when `recording`
/// and live on two channels when `live`.
fn open(width: f32, height: f32, recording: bool, live: bool) -> Opened {
    let monitor = Arc::new(FakeMonitor::default());
    let meters = Arc::new(FakeMeters::default());
    let recorder = if recording {
        FakeRecorder::recording()
    } else {
        FakeRecorder::ready()
    };
    let stream = Arc::new(FakeLive {
        channels: Mutex::new(Vec::new()),
    });
    let mut services = UiServices {
        resources: Arc::clone(&monitor) as Arc<dyn ResourceMonitor>,
        output_meters: Arc::clone(&meters) as Arc<dyn OutputMeters>,
        recorder: Arc::new(recorder),
        ..UiServices::in_memory()
    };
    if live {
        services.live = Arc::clone(&stream) as Arc<dyn GoLive>;
        services.stream_status = Arc::clone(&stream) as Arc<dyn StreamStatusPort>;
        let ids = (1..=2)
            .map(|index| {
                services
                    .destination_service
                    .add(
                        &DestinationDraft {
                            platform: PlatformId::custom(),
                            channel: format!("Sample {index}"),
                            protocol: Protocol::Rtmp,
                            ingest_url: Some("rtmp://127.0.0.1/live".to_owned()),
                            enabled: true,
                        },
                        None,
                    )
                    .expect("the channel is added")
            })
            .collect();
        *stream.channels.lock().expect("the channels lock") = ids;
    }
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    frames(&mut cx, 30);
    Opened {
        cx,
        view,
        monitor,
        meters,
    }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Let the sampler read the ports once more, then draw.
fn sample(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(SAMPLE_PERIOD);
    cx.run_until_parked();
    frames(cx, 2);
}

/// The accessibility tree of the last frame, as JSON.
fn drawn(cx: &mut VisualTestContext) -> String {
    cx.update(|window, _| window.debug_a11y_tree_json())
        .expect("accessibility is on")
}

fn level_of(
    view: &Entity<ProductionView>,
    cx: &mut VisualTestContext,
    pick: fn(&Indicators) -> Option<&Indicator>,
) -> Option<Level> {
    view.read_with(cx, |view, _| {
        pick(view.indicators.shown()).map(|indicator| indicator.level)
    })
}

/// Every indicator at its widest and very high.
fn alarming() -> (ResourceSnapshot, OutputSnapshot) {
    (
        ResourceSnapshot {
            process_cpu_percent: Some(100.0),
            system_cpu_percent: Some(100.0),
            process_memory_bytes: Some(1023 * MIB),
            process_resident_bytes: None,
            process_gpu_engine: None,
            system_memory_used_bytes: Some(63 * GIB),
            system_memory_total_bytes: Some(64 * GIB),
            process_gpu_percent: Some(100.0),
            system_gpu_percent: Some(100.0),
            process_gpu_memory_bytes: Some(1023 * MIB),
            video_encode_percent: None,
        },
        OutputSnapshot {
            encoder_load_percent: Some(100.0),
            dropped: Some(DroppedFrames {
                lost: 9_999,
                frames: 20_000,
            }),
            free_space: Some(FreeSpace {
                available: 1023 * MIB,
                total: 1024 * GIB,
                level: SpaceLevel::Critical,
            }),
        },
    )
}

#[test]
fn each_indicator_shows_in_the_bar_with_its_level_while_a_recording_runs() {
    let Opened {
        mut cx,
        view,
        monitor,
        meters,
    } = open(1440.0, 900.0, true, false);
    *monitor.0.lock().expect("the snapshot lock") = calm();
    meters.set(OutputSnapshot {
        encoder_load_percent: Some(40.0),
        dropped: Some(DroppedFrames {
            lost: 0,
            frames: 60,
        }),
        free_space: Some(FreeSpace {
            available: 100 * GIB,
            total: 1024 * GIB,
            level: SpaceLevel::Ample,
        }),
    });
    sample(&mut cx);
    sample(&mut cx);
    for id in [
        "readout-cpu",
        "readout-memory",
        "readout-dropped",
        "readout-disk",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "{id} is drawn");
    }
    // Four figures at most: the outputs' take the GPU's places, which
    // the Performance panel shows.
    for id in ["readout-encoder", "readout-gpu", "readout-vram"] {
        assert!(cx.debug_bounds(id).is_none(), "{id} is left out");
    }
    assert!(
        cx.debug_bounds("readout-alert").is_none(),
        "nothing to mark"
    );
    assert_eq!(
        level_of(&view, &mut cx, |shown| shown.dropped.as_ref()),
        Some(Level::Normal)
    );

    // The computer gets busy, frames are lost, the disk fills.
    let (resources, outputs) = alarming();
    *monitor.0.lock().expect("the snapshot lock") = resources;
    meters.set(outputs);
    sample(&mut cx);
    for pick in [
        (|shown: &Indicators| Some(&shown.cpu)) as fn(&Indicators) -> Option<&Indicator>,
        |shown| Some(&shown.memory),
        |shown| shown.encoder.as_ref(),
        |shown| shown.dropped.as_ref(),
        |shown| shown.disk.as_ref(),
    ] {
        assert_eq!(level_of(&view, &mut cx, pick), Some(Level::VeryHigh));
    }
    assert!(
        cx.debug_bounds("readout-alert").is_some(),
        "the encoder left out is marked"
    );
    let tree = drawn(&mut cx);
    assert!(tree.contains("CPU 100 %, very high"), "the level in words");
    assert!(
        tree.contains("encoder 100 %, very high"),
        "left out, still said"
    );
    assert!(tree.contains("dropped frames 9999, very high"));
    assert!(tree.contains("disk 1023 MiB, very high"));
    assert!(tree.contains("under the stop level"), "the sentences too");

    // Nothing is lost at the next read: dropped frames are quiet again.
    sample(&mut cx);
    assert_eq!(
        level_of(&view, &mut cx, |shown| shown.dropped.as_ref()),
        Some(Level::Normal)
    );
}

#[test]
fn the_bar_leaves_the_outputs_indicators_out_while_nothing_runs() {
    let Opened {
        mut cx,
        monitor,
        meters,
        ..
    } = open(1440.0, 900.0, false, false);
    *monitor.0.lock().expect("the snapshot lock") = calm();
    meters.set(OutputSnapshot {
        dropped: Some(DroppedFrames {
            lost: 3,
            frames: 60,
        }),
        ..OutputSnapshot::default()
    });
    sample(&mut cx);
    sample(&mut cx);
    for id in [
        "readout-cpu",
        "readout-gpu",
        "readout-memory",
        "readout-vram",
    ] {
        assert!(cx.debug_bounds(id).is_some(), "{id} is drawn");
    }
    for id in ["readout-encoder", "readout-dropped", "readout-disk"] {
        assert!(cx.debug_bounds(id).is_none(), "{id} is not shown");
    }
}

#[test]
fn a_figure_explains_itself_in_a_tooltip() {
    let Opened {
        mut cx,
        monitor,
        meters,
        ..
    } = open(1440.0, 900.0, true, false);
    let (resources, outputs) = alarming();
    *monitor.0.lock().expect("the snapshot lock") = resources;
    meters.set(outputs);
    sample(&mut cx);
    sample(&mut cx);
    assert!(cx.debug_bounds("tooltip").is_none());
    let disk = cx.debug_bounds("readout-disk").expect("the disk is drawn");
    cx.simulate_mouse_move(disk.center(), None, Modifiers::none());
    cx.executor().advance_clock(TOOLTIP_DELAY);
    frames(&mut cx, 2);
    let tip = cx.debug_bounds("tooltip").expect("the tooltip shows");
    assert!(tip.bottom() <= disk.top(), "{tip:?} opens above {disk:?}");
    assert!(
        f32::from(tip.right()) <= 1440.0,
        "{tip:?} stays in the window"
    );
    let tree = drawn(&mut cx);
    assert!(
        tree.contains("Disk: 1023 MiB free, under the stop level; the recording stops"),
        "the readout's accessible description says the disk's sentence"
    );
}

/// Rest the pointer on `id` until its tooltip shows, and check the
/// bubble is inside a window `width` wide, above `id`.
fn tooltip_of(cx: &mut VisualTestContext, id: &'static str, width: f32) {
    let control = cx.debug_bounds(id).expect("the control is drawn");
    cx.simulate_mouse_move(control.center(), None, Modifiers::none());
    cx.executor().advance_clock(TOOLTIP_DELAY);
    frames(cx, 2);
    let tip = cx.debug_bounds("tooltip").expect("the tooltip shows");
    println!("{id} at {width} px: tooltip {tip:?}");
    assert!(f32::from(tip.left()) >= 0.0, "{id} at {width}: {tip:?}");
    assert!(f32::from(tip.right()) <= width, "{id} at {width}: {tip:?}");
    assert!(tip.bottom() <= control.top(), "{id}: above its control");
    cx.simulate_mouse_move(gpui::point(px(1.0), px(1.0)), None, Modifiers::none());
    frames(cx, 2);
}

#[test]
fn every_tooltip_of_the_readout_fits_the_window_at_its_widest() {
    // The compact bar at the smallest window: CPU, RAM and the badge.
    let Opened {
        mut cx,
        view,
        monitor,
        meters,
    } = open(926.0, 540.0, true, true);
    let (resources, outputs) = alarming();
    *monitor.0.lock().expect("the snapshot lock") = resources;
    meters.set(outputs);
    sample(&mut cx);
    sample(&mut cx);
    for id in ["readout-cpu", "readout-memory", "readout-alert"] {
        tooltip_of(&mut cx, id, 926.0);
    }
    let badge = view.read_with(&cx, |view, _| {
        view.indicators
            .shown()
            .alert_of(true)
            .map(|(_, text)| text.to_string())
    });
    assert_eq!(
        badge.as_deref(),
        // The count did not rise since the last read: not high.
        Some("Also high: encoder 100 %; GPU 100 %; disk 1023 MiB."),
        "the badge names what it marks"
    );
    // The narrowest full bar: every figure it shows, and the badge.
    let Opened {
        mut cx,
        monitor,
        meters,
        ..
    } = open(1_200.0, 720.0, true, true);
    *monitor.0.lock().expect("the snapshot lock") = resources;
    meters.set(outputs);
    sample(&mut cx);
    sample(&mut cx);
    for id in [
        "readout-cpu",
        "readout-memory",
        "readout-dropped",
        "readout-disk",
        "readout-alert",
    ] {
        tooltip_of(&mut cx, id, 1_200.0);
    }
}

#[test]
fn the_compact_readout_marks_what_it_leaves_out() {
    let Opened {
        mut cx,
        monitor,
        meters,
        ..
    } = open(926.0, 540.0, true, false);
    *monitor.0.lock().expect("the snapshot lock") = calm();
    meters.set(OutputSnapshot {
        dropped: Some(DroppedFrames {
            lost: 0,
            frames: 60,
        }),
        ..OutputSnapshot::default()
    });
    sample(&mut cx);
    sample(&mut cx);
    assert!(
        cx.debug_bounds("readout-alert").is_none(),
        "nothing to mark"
    );
    assert!(cx.debug_bounds("readout-dropped").is_none(), "left out");
    let (resources, outputs) = alarming();
    *monitor.0.lock().expect("the snapshot lock") = resources;
    meters.set(outputs);
    sample(&mut cx);
    assert!(cx.debug_bounds("readout-alert").is_some(), "marked");
}

#[test]
fn the_bar_fits_every_indicator_in_alarm_down_to_the_smallest_window() {
    // The window's smallest size (`app.rs`, less the shell around the
    // tab), the compact bar's widest window, the narrowest full bar, the
    // narrowest window with the summary's Retry and with the library's
    // toggle, and a common width. Recording for 99:59:59, live on two
    // channels (one failed), every indicator at its widest and in alarm.
    for width in [
        926.0, 1_199.0, 1_200.0, 1_279.0, 1_280.0, 1_359.0, 1_360.0, 1_440.0,
    ] {
        let Opened {
            mut cx,
            monitor,
            meters,
            ..
        } = open(width, 720.0, true, true);
        let (resources, outputs) = alarming();
        *monitor.0.lock().expect("the snapshot lock") = resources;
        meters.set(outputs);
        sample(&mut cx);
        sample(&mut cx);
        let readout = cx.debug_bounds("readout").expect("the readout is drawn");
        let menu = cx
            .debug_bounds("layout-menu-button")
            .expect("the layout menu button is drawn");
        let status = cx.debug_bounds("transport-status");
        println!(
            "{width} px window: readout {:.0} px wide, status line {:?} px, layout menu ends \
             at {:.0} px",
            f32::from(readout.size.width),
            status.map(|status| f32::from(status.size.width).round()),
            f32::from(menu.right())
        );
        assert!(f32::from(menu.right()) <= width, "{width}: {menu:?}");
        assert!(cx.debug_bounds("record-timer").is_some(), "{width}: timer");
        assert!(
            cx.debug_bounds("readout-alert").is_some(),
            "{width}: the dot"
        );
        if width >= 1_200.0 {
            assert!(
                cx.debug_bounds("readout-dropped").is_some(),
                "{width}: dropped frames"
            );
            assert!(cx.debug_bounds("readout-disk").is_some(), "{width}: disk");
        }
    }
}
