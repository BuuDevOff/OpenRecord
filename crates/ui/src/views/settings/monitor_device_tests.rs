//! Tests of the choice of the monitoring device: its options without a
//! window, then the Audio page in a headless GPUI window over a fake
//! device list and an in-memory routing. No device is opened.

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::AudioDeviceError;
use openrecord_application::ports::audio_device_settings::NoAudioDeviceSettings;
use openrecord_domain::audio_routing::MonitorMode;

use super::super::SettingsCategory;
use super::*;
use crate::services::AudioServices;
use crate::theme::{Appearance, ThemeSettings};

fn device(id: &str, name: &str, is_default: bool) -> PlaybackDevice {
    PlaybackDevice {
        endpoint_id: id.into(),
        name: name.into(),
        is_default,
    }
}

fn reference(id: &str, name: Option<&str>) -> DeviceRef {
    DeviceRef {
        endpoint_id: id.into(),
        name_hint: name.map(Into::into),
        stable_id: None,
    }
}

/// Laptop speakers, the default, and headphones.
fn listed() -> Vec<PlaybackDevice> {
    vec![
        device("speakers", "Speakers", true),
        device("phones", "Headphones", false),
    ]
}

#[test]
fn the_options_are_the_default_then_each_device_and_a_missing_choice_stays() {
    let en = Language::English;
    let mut choice = Choice {
        devices: listed(),
        current: None,
    };
    let (labels, devices, selected) = options(&choice, en);
    assert_eq!(
        labels,
        ["Default playback device", "Speakers", "Headphones"]
    );
    assert_eq!(devices[0], None);
    assert_eq!(devices[2], Some(reference("phones", Some("Headphones"))));
    assert_eq!(selected, 0);

    choice.current = Some(reference("phones", None));
    assert_eq!(options(&choice, en).2, 2);

    // A chosen device that is not connected is kept, under its name.
    choice.current = Some(reference("usb", Some("USB headset")));
    let (labels, devices, selected) = options(&choice, en);
    assert_eq!(labels[3], "USB headset (not connected)");
    assert_eq!(devices[3], choice.current);
    assert_eq!(selected, 3);
    choice.current = Some(reference("usb", None));
    assert_eq!(
        options(&choice, Language::French).0[3],
        "Un périphérique sans nom (non connecté)"
    );
    assert_eq!(
        options(&choice, Language::French).0[0],
        "Périphérique de lecture par défaut"
    );
}

/// Playback devices from memory.
struct FakePlayback(Result<Vec<PlaybackDevice>, AudioDeviceError>);

impl PlaybackDevices for FakePlayback {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        self.0.clone()
    }
}

/// The Audio page in a headless window over `playback` and a routing.
fn audio_page(
    playback: FakePlayback,
) -> (
    Entity<SettingsView>,
    VisualTestContext,
    Arc<AudioRoutingService>,
) {
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let mut audio = AudioServices::unavailable("unused");
    audio.routing = Some(Arc::clone(&routing));
    let services = UiServices {
        audio,
        audio_devices: Arc::new(NoAudioDeviceSettings),
        playback_devices: Arc::new(playback),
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
    (view, cx, routing)
}

fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// A key pressed and released on the choice.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, key: &'static str) {
    let focus = view.update(cx, |view, cx| view.focus.get("monitor-device", 0, cx));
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

fn read(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<Result<Choice, String>> {
    view.read_with(cx, |view, _| view.audio_devices.monitor.read.clone())
}

fn problem(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, _| view.audio_devices.monitor.problem.clone())
}

#[test]
fn the_monitoring_device_is_chosen_from_the_keyboard_and_saved_in_the_routing() {
    let (view, mut cx, routing) = audio_page(FakePlayback(Ok(listed())));
    assert_eq!(
        read(&view, &cx),
        Some(Ok(Choice {
            devices: listed(),
            current: None
        }))
    );
    // Right twice from the default: the headphones.
    press(&view, &mut cx, "right");
    press(&view, &mut cx, "right");
    let chosen = Some(reference("phones", Some("Headphones")));
    assert_eq!(routing.document().routes.monitoring.device, chosen);
    let shown = read(&view, &cx).expect("read").expect("devices");
    assert_eq!(shown.current, chosen);
    assert_eq!(problem(&view, &cx), None);

    // Home: back to the default playback device.
    press(&view, &mut cx, "home");
    assert_eq!(routing.document().routes.monitoring.device, None);
}

#[test]
fn a_device_that_would_feed_back_is_refused_in_words() {
    let (view, mut cx, routing) = audio_page(FakePlayback(Ok(listed())));
    // Desktop Audio records the default playback device: monitored on
    // the headphones, the default cannot be chosen.
    routing
        .set_monitoring_device(Some(&reference("phones", Some("Headphones"))))
        .unwrap();
    let desktop = routing.document().inputs[0].id;
    routing
        .set_input_monitoring(desktop, MonitorMode::MonitorOnly)
        .unwrap();
    // The page reads the choice again within a poll.
    cx.executor().advance_clock(super::super::DEVICE_POLL);
    settle(&mut cx);
    press(&view, &mut cx, "home");
    assert_eq!(
        routing
            .document()
            .routes
            .monitoring
            .device
            .map(|d| d.endpoint_id),
        Some("phones".to_owned())
    );
    let said = problem(&view, &cx).expect("the refusal is kept");
    let words = fill(
        Key::MonitorDeviceNotChanged,
        Language::English,
        &[("error", &said)],
    );
    assert!(
        words.starts_with("The monitoring device was not changed: "),
        "{words}"
    );
}

#[test]
fn without_playback_devices_the_choice_says_why() {
    let (view, cx, _routing) = audio_page(FakePlayback(Err(AudioDeviceError::NotFound)));
    assert_eq!(
        read(&view, &cx),
        Some(Err(AudioDeviceError::NotFound.to_string()))
    );
}
