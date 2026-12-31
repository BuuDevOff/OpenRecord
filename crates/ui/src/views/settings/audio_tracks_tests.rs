//! The "Several audio tracks" switch: its rule without a window, and the
//! Audio page in a headless GPUI window over a routing of one track and
//! over one of six.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, single_track_document, AudioRoutingState, RoutingDocument,
};

use super::super::SettingsCategory;
use super::*;
use crate::locale::Language;
use crate::services::AudioServices;
use crate::theme::{Appearance, ThemeSettings};

#[test]
fn the_controls_show_with_the_switch_on_or_with_more_than_one_track() {
    let one = single_track_document();
    let six = default_document();
    assert!(!several_shown(false, &one));
    assert!(several_shown(true, &one));
    // Whoever has several tracks keeps their controls, switch or not.
    assert!(several_shown(false, &six));
    assert!(several_shown(true, &six));
}

#[test]
fn the_switch_is_named_in_english_and_in_french() {
    for (language, name) in [
        (Language::English, "Several audio tracks"),
        (Language::French, "Plusieurs pistes audio"),
    ] {
        assert_eq!(text(Key::AudioSeveralTracks, language), name);
        assert!(!text(Key::AudioSeveralTracksCaption, language).is_empty());
        assert!(!text(Key::AudioSeveralTracksKept, language).is_empty());
    }
}

/// The Audio page over `document`, in memory, and the preferences it
/// stores the switch in.
fn audio_page(
    document: RoutingDocument,
) -> (
    Entity<SettingsView>,
    VisualTestContext,
    Arc<AudioRoutingService>,
    Arc<dyn PreferencesStore>,
) {
    let state = AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    };
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::with(state)),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let mut audio = AudioServices::unavailable("unused");
    audio.routing = Some(Arc::clone(&routing));
    let services = UiServices {
        audio,
        ..UiServices::in_memory()
    };
    let preferences = Arc::clone(&services.preferences);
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
    frame(&mut cx);
    (view, cx, routing, preferences)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Focus the switch and press Space.
fn flip(view: &Entity<SettingsView>, cx: &mut VisualTestContext) {
    let focus = view.update(cx, |view, cx| view.focus.get("audio-several-tracks", 0, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    frame(cx);
}

#[test]
fn a_routing_of_one_track_shows_no_record_switch_until_the_switch_is_on() {
    let (view, mut cx, routing, preferences) = audio_page(single_track_document());
    let before = routing.document();
    let track = before.tracks[0].id.get();
    let record: &'static str = Box::leak(format!("audio-record-{track}").into_boxed_str());
    assert!(cx.debug_bounds("audio-several-tracks").is_some());
    assert!(cx.debug_bounds(record).is_none(), "one track: no switch");
    assert_eq!(preferences.multitrack().ok(), Some(false));

    // From the keyboard: Space on the switch stores it and shows them.
    flip(&view, &mut cx);
    assert_eq!(preferences.multitrack().ok(), Some(true));
    assert!(cx.debug_bounds(record).is_some());
    assert_eq!(routing.document(), before, "the routing is not touched");

    flip(&view, &mut cx);
    assert_eq!(preferences.multitrack().ok(), Some(false));
    assert!(cx.debug_bounds(record).is_none());
}

#[test]
fn a_routing_of_several_tracks_keeps_its_switches_with_the_switch_off() {
    let (_view, mut cx, routing, preferences) = audio_page(default_document());
    assert_eq!(preferences.multitrack().ok(), Some(false));
    for track in &routing.document().tracks {
        let record: &'static str =
            Box::leak(format!("audio-record-{}", track.id.get()).into_boxed_str());
        assert!(cx.debug_bounds(record).is_some(), "{}", track.name);
    }
}
