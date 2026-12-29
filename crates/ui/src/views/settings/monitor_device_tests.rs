//! Tests of the choice of the monitoring device: its options without a
//! window, then the Audio page in a headless GPUI window over a fake
//! device list and an in-memory routing. No device is opened.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::AudioDeviceError;
use openrecord_application::ports::audio_device_settings::{
    NoAudioDeviceSettings, PlaybackDevices,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{MonitorMode, Monitoring};

use super::super::audio_choices::devices_after;
use super::super::SettingsCategory;
use super::*;
use crate::services::{AudioServices, UiServices};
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
    let (en, fr) = (Language::English, Language::French);
    let devices = listed();
    let shown = |current: Option<&DeviceRef>, taken: &[&DeviceRef], language| {
        let none = Some(default_words(&devices, language));
        let (offers, place) = options(&devices, current, none, taken, language);
        let labels: Vec<String> = offers.into_iter().map(|(label, _)| label).collect();
        (labels, place)
    };
    let default = "Default playback device (Speakers)";
    assert_eq!(
        shown(None, &[], en),
        (
            vec![default.into(), "Speakers".into(), "Headphones".into()],
            0
        )
    );
    let phones = reference("phones", None);
    assert_eq!(shown(Some(&phones), &[], en).1, 2);
    // Not where another row has it, but where it is chosen.
    assert_eq!(shown(None, &[&phones], en).0, [default, "Speakers"]);
    assert_eq!(shown(Some(&phones), &[&phones], en).1, 2);

    // A chosen device that is not connected is kept, under its name.
    let usb = reference("usb", Some("USB headset"));
    let (labels, place) = shown(Some(&usb), &[], en);
    assert_eq!(
        (labels[3].as_str(), place),
        ("USB headset (not connected)", 3)
    );
    assert_eq!(
        shown(Some(&reference("usb", None)), &[], fr).0[3],
        "Un périphérique sans nom (non connecté)"
    );
    assert_eq!(default_words(&[], fr), "Périphérique de lecture par défaut");
}

#[test]
fn headsets_are_added_replaced_and_taken_away_one_by_one() {
    let (a, b) = (reference("a", None), reference("b", None));
    let on = |device: Option<&DeviceRef>, also: &[&DeviceRef]| Monitoring {
        bus: None,
        device: device.cloned(),
        also: also.iter().copied().cloned().collect(),
    };
    let after = |now: Monitoring, edit| {
        let (device, also) = devices_after(&now, edit);
        on(device.as_ref(), &also.iter().collect::<Vec<_>>())
    };
    let add = |device: &DeviceRef| MonitorEdit::Add(Some(device.clone()));
    assert_eq!(after(on(None, &[]), add(&a)), on(None, &[&a]));
    assert_eq!(after(on(None, &[&a]), add(&b)), on(None, &[&a, &b]));
    // The first taken away: the next takes its place.
    assert_eq!(
        after(on(None, &[&a, &b]), MonitorEdit::Remove(0)),
        on(Some(&a), &[&b])
    );
    // The last one stays.
    assert_eq!(
        after(on(Some(&a), &[]), MonitorEdit::Remove(0)),
        on(Some(&a), &[])
    );
    // The default device is kept in the first place.
    assert_eq!(
        after(on(Some(&a), &[]), MonitorEdit::Add(None)),
        on(None, &[&a])
    );
    assert_eq!(
        after(on(Some(&a), &[&b]), MonitorEdit::Replace(1, None)),
        on(None, &[&a])
    );

    // On the default device, the device it is now is not offered again.
    let names = |now: &Monitoring| -> Vec<String> {
        let offers = more(now, &listed(), Language::English);
        offers.into_iter().map(|(label, _)| label).collect()
    };
    assert_eq!(names(&on(None, &[])), ["Headphones"]);
    let phones = reference("phones", None);
    assert_eq!(
        names(&on(Some(&phones), &[])),
        ["Default playback device (Speakers)", "Speakers"]
    );
    assert_eq!(names(&on(None, &[&phones])), [] as [std::string::String; 0]);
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

/// A key pressed and released on the control `kind` and `index`.
fn press_on(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    (kind, index): (&'static str, u64),
    key: &'static str,
) {
    let focus = view.update(cx, |view, cx| view.focus.get(kind, index, cx));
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

/// A key on the first monitoring device.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, key: &'static str) {
    press_on(view, cx, ("monitor-device", 0), key);
}

#[test]
fn the_monitoring_device_is_chosen_from_the_keyboard_and_saved_in_the_routing() {
    let (view, mut cx, routing) = audio_page(FakePlayback(Ok(listed())));
    // Right twice from the default: the headphones.
    press(&view, &mut cx, "right");
    press(&view, &mut cx, "right");
    let chosen = Some(reference("phones", Some("Headphones")));
    assert_eq!(routing.document().routes.monitoring.device, chosen);
    // Home: back to the default playback device.
    press(&view, &mut cx, "home");
    assert_eq!(routing.document().routes.monitoring.device, None);
}

#[test]
fn a_second_headset_and_an_output_are_added_and_removed_from_the_page() {
    let (view, mut cx, routing) = audio_page(FakePlayback(Ok(listed())));
    let phones = reference("phones", Some("Headphones"));
    press_on(&view, &mut cx, ("monitor-device-add", 0), "enter");
    let monitoring = || routing.document().routes.monitoring;
    assert_eq!(monitoring().device, None);
    assert_eq!(monitoring().also, std::slice::from_ref(&phones));
    press_on(&view, &mut cx, ("monitor-device-remove", 0), "enter");
    assert_eq!(monitoring().device, Some(phones));
    assert_eq!(
        monitoring().also,
        [] as [openrecord_domain::audio_routing::DeviceRef; 0]
    );

    // The mix on the headphones, then on the speakers, then nowhere.
    press_on(&view, &mut cx, ("audio-output-add", 1), "end");
    press_on(&view, &mut cx, ("audio-output-add", 0), "enter");
    let output = routing.document().buses.last().expect("a bus").clone();
    assert_eq!(output.name, "Headphones");
    let on = || {
        let document = routing.document();
        document
            .device_output(output.id)
            .map(|d| d.endpoint_id.clone())
    };
    assert_eq!(on().as_deref(), Some("phones"));
    let device = ("audio-output-device", output.id.get());
    press_on(&view, &mut cx, device, "up");
    assert_eq!(on().as_deref(), Some("speakers"));
    press_on(&view, &mut cx, device, "home");
    assert_eq!(on(), None);
    press_on(
        &view,
        &mut cx,
        ("audio-output-remove", output.id.get()),
        "enter",
    );
    assert!(routing.document().bus(output.id).is_none());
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
    cx.executor()
        .advance_clock(super::super::audio_devices::DEVICE_POLL);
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
    let refused = view.read_with(&cx, |view, _| view.audio_inputs.problem_of(Part::Listening));
    let words = refused.expect("the refusal is kept");
    assert!(words.contains("hear itself"), "{words}");
}

#[test]
fn without_playback_devices_the_panels_say_why() {
    let (view, cx, _routing) = audio_page(FakePlayback(Err(AudioDeviceError::NotFound)));
    let said = view.read_with(&cx, |view, _| view.playback(Language::English));
    let words = said.expect_err("no device");
    let cause = AudioDeviceError::NotFound.to_string();
    assert!(words.contains(&cause), "{words}");
}
