//! Tests of the Devices panel: its words without a window, then the
//! Audio page in a headless GPUI window over a fake device report. No
//! device is opened.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, BufferSizeError, BufferSizeRange,
};
use openrecord_application::ports::audio_device_settings::{
    buffer_choice, BufferChangeError, NoAudioDeviceSettings, SharedBuffer,
};
use openrecord_application::ports::audio_engine::NodeKey;
use openrecord_application::services::audio_plan::monitoring::{
    BufferRole, FeedbackRisk, MonitorError,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::BusId;

use super::*;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};

const LATENCY: Duration = Duration::from_millis(30);
/// The language most tests read the panel in.
const EN: Language = Language::English;
const MIC: SourceKey = SourceKey(1);
const DESKTOP: SourceKey = SourceKey(2);
const HEADSET: SourceKey = SourceKey(3);

/// 96 to 480 frames at 48 kHz in steps of 96, 480 by default.
fn mic_range() -> BufferSizeRange {
    BufferSizeRange {
        sample_rate: 48_000,
        min_frames: 96,
        max_frames: 480,
        step_frames: 96,
        default_frames: 480,
    }
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// The microphone's path: 10 ms in, 30 ms in the engine, 10 ms out.
fn mic_latency() -> PathLatency {
    PathLatency {
        source: MIC,
        input: Some(ms(10)),
        processing: ms(30),
        effects: Duration::ZERO,
        output: Some(ms(10)),
        input_late: false,
    }
}

fn risk(source: SourceKey, label: &str, reason: FeedbackReason) -> FeedbackRisk {
    FeedbackRisk {
        source,
        label: label.into(),
        endpoint: AudioEndpointId::new("endpoint"),
        reason,
    }
}

/// A microphone that is there and monitored, desktop audio of the
/// monitor's own speakers, and a headset microphone that is gone and
/// shares a bus with the microphone.
fn report() -> AudioDeviceReport {
    AudioDeviceReport {
        inputs: vec![
            InputDevice {
                source: MIC,
                label: "Mic".into(),
                state: InputDeviceState::Present,
                buffer: buffer_choice(Some(&mic_range()), BufferRole::Input, None, LATENCY),
                shared: None,
                monitor_latency: Some(mic_latency()),
            },
            InputDevice {
                source: DESKTOP,
                label: "Desktop Audio".into(),
                state: InputDeviceState::Present,
                buffer: buffer_choice(None, BufferRole::Input, None, LATENCY),
                shared: None,
                monitor_latency: None,
            },
            InputDevice {
                source: HEADSET,
                label: "Headset".into(),
                state: InputDeviceState::Gone,
                buffer: buffer_choice(None, BufferRole::Input, None, LATENCY),
                shared: None,
                monitor_latency: None,
            },
        ],
        monitor: MonitorReport::On {
            output: Some(BufferSize {
                frames: 480,
                sample_rate: 48_000,
            }),
            refused: vec![
                MutedMonitorFeed {
                    from: NodeKey::Input(DESKTOP),
                    causes: vec![risk(
                        DESKTOP,
                        "Desktop Audio",
                        FeedbackReason::LoopbackOfMonitorOutput,
                    )],
                    also_silenced: Vec::new(),
                },
                MutedMonitorFeed {
                    from: NodeKey::Bus(BusId::from_raw(9)),
                    causes: vec![risk(HEADSET, "Headset", FeedbackReason::SamePhysicalDevice)],
                    also_silenced: vec![MIC],
                },
            ],
        },
    }
}

#[test]
fn an_input_whose_device_another_input_has_at_another_size_says_both() {
    let mut mic = report().inputs.remove(0);
    let size = |frames| BufferSize {
        frames,
        sample_rate: 48_000,
    };
    mic.shared = Some(SharedBuffer {
        runs_at: size(480),
        other: size(144),
    });
    assert_eq!(
        input_lines(&mic, EN)[2],
        "It runs at 480 (10.0 ms): another input of Open Record already has this device open \
         at 144 (3.0 ms)."
    );
    assert_eq!(
        input_lines(&mic, Language::French)[2],
        "Il fonctionne à 480 (10,0 ms)\u{a0}: une autre entrée d’Open Record a déjà ouvert ce \
         périphérique à 144 (3,0 ms)."
    );
}

#[test]
fn an_input_says_its_state_its_buffer_and_its_path_to_the_monitor() {
    let report = report();
    assert_eq!(
        input_lines(&report.inputs[0], EN),
        [
            "The device is there and its sound comes in.",
            "Buffer: 480 (10.0 ms), the device's default.",
            "50.0 ms to the monitor: input 10.0 ms, processing 30.0 ms, output 10.0 ms.",
        ]
    );
    assert_eq!(
        input_lines(&report.inputs[1], EN)[1..],
        [
            "No buffer size can be chosen: this device does not report the buffer sizes it \
             accepts; its default is used.",
            "Not monitored.",
        ]
    );
    let (gone, meaning) = state_words(report.inputs[2].state, EN);
    assert_eq!(gone, "Disconnected");
    // It may be a plugin that is off (ADR-0342): nothing was unplugged.
    for what in ["device", "application", "network", "plugin"] {
        assert!(meaning.contains(what), "{meaning}");
    }
    assert_eq!(
        state_words(InputDeviceState::Reconnecting, EN).0,
        "Reconnecting"
    );
    assert_eq!(state_words(InputDeviceState::Opening, EN).0, "Opening");
}

#[test]
fn a_path_without_an_output_buffer_or_with_a_late_input_says_so() {
    let unknown = PathLatency {
        input: None,
        output: None,
        effects: ms(5),
        processing: ms(45),
        ..mic_latency()
    };
    assert_eq!(
        latency_words(Some(&unknown), EN),
        "At least 45.0 ms to the monitor: input not open yet, processing 45.0 ms with 5.0 ms \
         of effects; the monitor device does not report its buffer."
    );
    let late = PathLatency {
        input: Some(ms(50)),
        processing: ms(10),
        input_late: true,
        ..mic_latency()
    };
    assert_eq!(
        latency_words(Some(&late), EN),
        "70.0 ms to the monitor: input 50.0 ms, processing 10.0 ms, output 10.0 ms. Its buffer \
         is longer than the audio engine's latency, so it is heard as silence."
    );
}

#[test]
fn the_feedback_guard_s_refusals_are_said_in_words() {
    assert_eq!(
        refusal_lines(&report(), EN),
        [
            "Desktop Audio is not monitored: it records the device the monitor plays on, so the \
             monitor would hear itself again and again.",
            "Headset is not monitored: its microphone is on the device the monitor plays on, so \
             the sound would feed back.",
            "Mic shares a mix with it, so the monitor does not hear it through that mix either.",
        ]
    );
    let mut two = report();
    if let MonitorReport::On { refused, .. } = &mut two.monitor {
        refused[1].also_silenced = vec![MIC, SourceKey(42)];
    }
    assert_eq!(
        refusal_lines(&two, EN)[2],
        "Mic, another input share a mix with it, so the monitor does not hear them through that \
         mix either."
    );
    let off = AudioDeviceReport {
        monitor: MonitorReport::Off,
        ..report()
    };
    assert_eq!(refusal_lines(&off, EN), Vec::<String>::new());
}

#[test]
fn the_monitor_says_its_buffer_or_why_it_cannot_play() {
    assert_eq!(
        monitor_words(&report().monitor, EN),
        "The monitor plays with a buffer of 480 (10.0 ms)."
    );
    assert_eq!(
        monitor_words(&MonitorReport::Off, EN),
        "Nothing is monitored: no Monitor bus plays on a device."
    );
    assert_eq!(
        monitor_words(
            &MonitorReport::On {
                output: None,
                refused: Vec::new()
            },
            EN
        ),
        "The monitor device does not report its buffer size."
    );
    assert_eq!(
        monitor_words(
            &MonitorReport::Unusable(MonitorError::Device(AudioDeviceError::NotFound)),
            EN
        ),
        "The monitor device cannot be used: audio endpoint not found."
    );
}

/// What the fake devices hold.
struct FakeState {
    report: AudioDeviceReport,
    ranges: HashMap<SourceKey, BufferSizeRange>,
    chosen: HashMap<SourceKey, u32>,
    /// Every size asked for.
    asked: Vec<(SourceKey, Option<u32>)>,
    /// Refuse the next size with this.
    refuse: Option<BufferChangeError>,
    /// Reports read.
    reads: usize,
}

/// Devices that answer from memory, with each input's buffer choice
/// built from its range and the size set.
struct FakeDevices(Mutex<FakeState>);

impl FakeDevices {
    fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(FakeState {
            report: report(),
            ranges: HashMap::from([(MIC, mic_range())]),
            chosen: HashMap::new(),
            asked: Vec::new(),
            refuse: None,
            reads: 0,
        })))
    }

    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.0.lock().expect("the fake's lock")
    }
}

impl AudioDeviceSettings for FakeDevices {
    fn report(&self) -> Result<AudioDeviceReport, AudioDeviceError> {
        let mut state = self.state();
        state.reads += 1;
        let mut report = state.report.clone();
        for input in &mut report.inputs {
            input.buffer = buffer_choice(
                state.ranges.get(&input.source),
                BufferRole::Input,
                state.chosen.get(&input.source).copied(),
                LATENCY,
            );
        }
        Ok(report)
    }

    fn set_buffer_size(
        &self,
        source: SourceKey,
        frames: Option<u32>,
    ) -> Result<Option<BufferSize>, BufferChangeError> {
        let mut state = self.state();
        state.asked.push((source, frames));
        if let Some(error) = state.refuse.take() {
            return Err(error);
        }
        let range = state
            .ranges
            .get(&source)
            .copied()
            .ok_or(BufferChangeError::Refused(BufferSizeError::RangeUnknown))?;
        let size = range.check(frames.unwrap_or(range.default_frames))?;
        state.chosen.insert(source, size.frames);
        Ok(Some(size))
    }
}

/// The Audio page in a headless window, over an in-memory routing and
/// `devices`.
fn audio_page(devices: Arc<dyn AudioDeviceSettings>) -> (Entity<SettingsView>, VisualTestContext) {
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let mut audio = AudioServices::unavailable("unused");
    audio.routing = Some(routing);
    let services = UiServices {
        audio,
        audio_devices: devices,
        ..UiServices::in_memory()
    };
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(720.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Audio, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    settle(&mut cx);
    (view, cx)
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// A key pressed and released on the focus of the buffer choice of
/// `source`.
fn press_on_buffer(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    source: SourceKey,
    key: &'static str,
) {
    let focus = view.update(cx, |view, cx| view.focus.get("audio-buffer", source.0, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse(key).expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    settle(cx);
}

fn current_frames(view: &Entity<SettingsView>, cx: &VisualTestContext, source: SourceKey) -> u32 {
    view.read_with(cx, |view, _| {
        let report = view.audio_devices.report().expect("a report is shown");
        let input = report
            .inputs
            .iter()
            .find(|input| input.source == source)
            .expect("the input is shown");
        match &input.buffer {
            BufferChoice::Offered { current, .. } => current.frames,
            BufferChoice::Refused(reason) => panic!("refused: {reason}"),
        }
    })
}

#[test]
fn the_page_shows_the_report_of_the_devices() {
    let devices = FakeDevices::new();
    let (view, cx) = audio_page(Arc::clone(&devices) as _);
    let expected = devices.report().expect("the fake reports");
    view.read_with(&cx, |view, _| {
        assert_eq!(view.audio_devices.report(), Some(&expected));
        assert_eq!(view.audio_devices.problem(), None);
    });
}

#[test]
fn a_buffer_size_is_chosen_from_the_keyboard_and_read_back() {
    let devices = FakeDevices::new();
    let (view, mut cx) = audio_page(Arc::clone(&devices) as _);
    assert_eq!(current_frames(&view, &cx, MIC), 480);

    // Left from the default, the longest: 384 frames.
    press_on_buffer(&view, &mut cx, MIC, "left");
    assert_eq!(devices.state().asked, [(MIC, Some(384))]);
    assert_eq!(current_frames(&view, &cx, MIC), 384);

    // Home: the shortest.
    press_on_buffer(&view, &mut cx, MIC, "home");
    assert_eq!(devices.state().asked[1], (MIC, Some(96)));
    assert_eq!(current_frames(&view, &cx, MIC), 96);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.audio_devices.problem(), None);
    });
}

#[test]
fn a_refused_buffer_size_is_said_and_the_size_stays() {
    let devices = FakeDevices::new();
    let (view, mut cx) = audio_page(Arc::clone(&devices) as _);
    devices.state().refuse = Some(BufferChangeError::Refused(BufferSizeError::TooShort {
        frames: 96,
        min: 192,
    }));
    press_on_buffer(&view, &mut cx, MIC, "home");
    assert_eq!(devices.state().asked, [(MIC, Some(96))]);
    assert_eq!(current_frames(&view, &cx, MIC), 480);
    view.read_with(&cx, |view, _| {
        assert_eq!(
            view.audio_devices.problem().as_deref(),
            Some(
                "The buffer size was not changed: 96 frames is shorter than this device allows \
                 (192 frames at least)."
            )
        );
    });
}

#[test]
fn a_device_that_goes_and_comes_back_is_seen_while_the_page_is_shown() {
    let devices = FakeDevices::new();
    let (view, mut cx) = audio_page(Arc::clone(&devices) as _);
    let state_of = |view: &Entity<SettingsView>, cx: &VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.audio_devices.report().expect("a report").inputs[0].state
        })
    };
    assert_eq!(state_of(&view, &cx), InputDeviceState::Present);

    devices.state().report.inputs[0].state = InputDeviceState::Gone;
    cx.executor().advance_clock(DEVICE_POLL);
    settle(&mut cx);
    assert_eq!(state_of(&view, &cx), InputDeviceState::Gone);

    devices.state().report.inputs[0].state = InputDeviceState::Reconnecting;
    cx.executor().advance_clock(DEVICE_POLL);
    settle(&mut cx);
    assert_eq!(state_of(&view, &cx), InputDeviceState::Reconnecting);

    devices.state().report.inputs[0].state = InputDeviceState::Present;
    cx.executor().advance_clock(DEVICE_POLL);
    settle(&mut cx);
    assert_eq!(state_of(&view, &cx), InputDeviceState::Present);

    // Another page: the reads stop after the one in flight.
    view.update(&mut cx, |view, cx| view.select(SettingsCategory::Video, cx));
    settle(&mut cx);
    cx.executor().advance_clock(DEVICE_POLL);
    settle(&mut cx);
    let reads = devices.state().reads;
    for _ in 0..3 {
        cx.executor().advance_clock(DEVICE_POLL);
        settle(&mut cx);
    }
    assert_eq!(devices.state().reads, reads);

    // Back on the Audio page, the reads start again.
    view.update(&mut cx, |view, cx| view.select(SettingsCategory::Audio, cx));
    settle(&mut cx);
    assert!(devices.state().reads > reads);
}

#[test]
fn without_devices_the_panel_says_why() {
    let (view, cx) = audio_page(Arc::new(NoAudioDeviceSettings));
    view.read_with(&cx, |view, _| {
        assert_eq!(
            view.audio_devices.unavailable().as_deref(),
            Some(
                "The audio devices cannot be read: audio devices are not supported: this build \
                 reads no audio devices."
            )
        );
    });
}

#[test]
fn the_poll_stops_when_the_settings_tab_is_hidden_and_starts_when_drawn_again() {
    let devices = FakeDevices::new();
    let (view, mut cx) = audio_page(Arc::clone(&devices) as _);
    cx.executor().advance_clock(DEVICE_POLL);
    settle(&mut cx);
    let polled = devices.state().reads;
    assert!(polled >= 2, "{polled} reads");

    // Hiding the tab stops the poll. In this window the view is the
    // root and is drawn again at once, so the stop is made here without
    // the redraw `leave` asks for, as when the shell no longer draws the
    // tab.
    let before = view.read_with(&cx, |view, _| view.audio_devices.generation());
    view.update(&mut cx, SettingsView::leave);
    let after = view.read_with(&cx, |view, _| view.audio_devices.generation());
    assert_ne!(before, after, "leave stops the poll");
    view.update(&mut cx, |view, _| view.audio_devices.stop());
    cx.run_until_parked();
    let reads = devices.state().reads;
    for _ in 0..3 {
        cx.executor().advance_clock(DEVICE_POLL);
        cx.run_until_parked();
    }
    assert_eq!(devices.state().reads, reads);

    // Drawn again: a read at once, then one every second.
    view.update(&mut cx, |_, cx| cx.notify());
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
    assert_eq!(devices.state().reads, reads + 1);
    cx.executor().advance_clock(DEVICE_POLL);
    cx.run_until_parked();
    assert_eq!(devices.state().reads, reads + 2);
}

#[test]
fn the_panel_is_said_in_french() {
    let fr = Language::French;
    let report = report();
    assert_eq!(
        input_lines(&report.inputs[0], fr),
        [
            "Le périphérique est là et son son arrive.",
            "Tampon\u{a0}: 480 (10,0 ms), la valeur par défaut du périphérique.",
            "50,0 ms jusqu’au retour\u{a0}: entrée 10,0 ms, traitement 30,0 ms, sortie 10,0 ms.",
        ]
    );
    let (gone, meaning) = state_words(InputDeviceState::Gone, fr);
    assert_eq!(gone, "Déconnecté");
    for what in ["périphérique", "application", "réseau", "extension"] {
        assert!(meaning.contains(what), "{meaning}");
    }
    assert_eq!(
        refusal_lines(&report, fr)[2],
        "Mic partage un mixage avec elle, le retour ne l’entend donc pas non plus par ce mixage."
    );
    assert_eq!(
        monitor_words(&MonitorReport::Off, fr),
        "Rien n’est dans le retour\u{a0}: aucun bus de retour ne joue sur un périphérique."
    );
    assert_eq!(
        read_failed("no device", fr),
        "Les périphériques audio ne peuvent pas être lus\u{a0}: no device."
    );
}
