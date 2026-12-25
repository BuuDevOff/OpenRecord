//! Tests of the audio devices dialog in a headless Production tab, over
//! an in-memory routing and fixed devices: none is opened.

use std::sync::Arc;

use gpui::{px, size, Modifiers, Pixels, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::AudioDeviceError;
use openrecord_application::ports::audio_device_settings::{PlaybackDevice, PlaybackDevices};
use openrecord_application::services::audio_routing::AudioRoutingService;

use super::*;
use crate::services::AudioServices;
use crate::theme::ThemeSettings;
use crate::views::a11y_audit;
use crate::views::production::ProductionView;

/// Speakers, the default, and four headsets with long names.
struct Playback;

impl PlaybackDevices for Playback {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        Ok((0..5)
            .map(|index| PlaybackDevice {
                endpoint_id: format!("device {index}"),
                name: format!("Headset {index} of a brand with a very long name (USB Audio 2.0)"),
                is_default: index == 0,
            })
            .collect())
    }
}

fn production(
    width: Pixels,
    height: Pixels,
) -> (
    Entity<ProductionView>,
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
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio,
        playback_devices: Arc::new(Playback),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(width, height), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    settle(&mut cx);
    (view, cx, routing)
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let drawn = cx.debug_bounds(selector);
    let at = drawn.unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(at.center(), Modifiers::none());
    settle(cx);
}

#[test]
fn the_mixer_opens_the_audio_devices_in_simple_mode_and_escape_closes_them() {
    let (view, mut cx, routing) = production(px(1440.0), px(900.0));
    assert!(cx.debug_bounds("audio-devices").is_none());
    click(&mut cx, "mixer-devices");
    assert!(cx.debug_bounds("audio-devices").is_some());

    // Tab goes round the dialog and never to the tab behind it.
    let dialog = view.read_with(&cx, |view, _| view.devices.clone());
    let dialog = dialog.expect("the dialog is open");
    let settings = dialog.read_with(&cx, |dialog, _| dialog.settings().clone());
    let add = settings.update(&mut cx, |view, cx| {
        view.focus.get("monitor-device-add", 0, cx)
    });
    let mut reached = false;
    for key in std::iter::repeat_n("tab", 40).chain(std::iter::repeat_n("shift-tab", 40)) {
        a11y_audit::press(&mut cx, key);
        settle(&mut cx);
        let (inside, on_add) = cx.update(|window, cx| {
            let focus = dialog.focus_handle(cx);
            (focus.contains_focused(window, cx), add.is_focused(window))
        });
        assert!(inside, "{key} left the dialog");
        reached |= on_add;
    }
    assert!(reached, "the Add button is a stop");

    // A second headset, from the mixer.
    cx.update(|window, cx| window.focus(&add, cx));
    a11y_audit::press(&mut cx, "enter");
    settle(&mut cx);
    let also = routing.document().routes.monitoring.also;
    assert_eq!(also.len(), 1);
    assert_eq!(also[0].endpoint_id, "device 1");

    a11y_audit::press(&mut cx, "escape");
    settle(&mut cx);
    assert!(view.read_with(&cx, |view, _| view.devices.is_none()));
    assert!(cx.debug_bounds("audio-devices").is_none());
    // Again, and closed by its button.
    click(&mut cx, "mixer-devices");
    click(&mut cx, "audio-devices-close");
    assert!(view.read_with(&cx, |view, _| view.devices.is_none()));
}

#[test]
fn the_dialog_stays_in_the_smallest_window() {
    for (width, height) in [(960.0, 600.0), (1920.0, 1040.0)] {
        let (view, mut cx, _) = production(px(width), px(height));
        view.update(
            &mut cx,
            crate::views::production::ProductionView::open_devices,
        );
        settle(&mut cx);
        let drawn = cx.debug_bounds("audio-devices").expect("the dialog");
        assert!(drawn.left() >= px(0.0) && drawn.right() <= px(width));
        assert!(drawn.top() >= px(0.0) && drawn.bottom() <= px(height));
    }
}
