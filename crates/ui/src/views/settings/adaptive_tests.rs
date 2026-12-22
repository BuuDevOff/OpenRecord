//! The Adaptive resources section of Settings > Advanced in a headless
//! window: what it says without a policy, and its controls putting the
//! settings in force and saving them.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;

use super::*;
use crate::adaptive::tests::{service, FakeOutputs};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;

fn advanced(services: UiServices) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(900.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Advanced, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

/// Focus `name`'s control and press Space, as the keyboard does.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, name: &'static str) {
    let handle = view.update(cx, |view, cx| view.focus.get(name, 0, cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

#[test]
fn without_a_policy_the_section_says_it_is_not_available() {
    let (_view, mut cx) = advanced(UiServices::in_memory());
    assert!(cx.debug_bounds("adaptive-section").is_some());
    assert!(cx.debug_bounds("adaptive-unavailable").is_some());
}

#[test]
fn the_switches_and_the_floor_put_the_settings_in_force_and_save_them() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let outputs = Arc::new(FakeOutputs::default());
    let policy = service(Arc::clone(&store) as Arc<dyn PreferencesStore>, &outputs);
    let (view, mut cx) = advanced(UiServices {
        preferences: Arc::clone(&store) as Arc<dyn PreferencesStore>,
        adaptive: Some(Arc::clone(&policy)),
        ..UiServices::in_memory()
    });
    // Off by default, and nothing saved until the user changes it.
    assert_eq!(policy.preferences(), AdaptivePolicyPreferences::DEFAULT);
    assert!(cx.debug_bounds("adaptive-section").is_some());
    assert!(cx.debug_bounds("adaptive-unavailable").is_none());
    assert_eq!(store.adaptive_policy().expect("readable"), None);

    press(&view, &mut cx, "adaptive-switch");
    let on = AdaptivePolicyPreferences {
        enabled: true,
        ..AdaptivePolicyPreferences::DEFAULT
    };
    assert_eq!(policy.preferences(), on);
    assert_eq!(store.adaptive_policy().expect("readable"), Some(on));

    press(&view, &mut cx, "adaptive-recording");
    assert!(policy.preferences().may_lower_recording);

    // The floor: End picks the last choice, none taken away.
    let handle = view.update(&mut cx, |view, cx| view.focus.get("adaptive-floor", 0, cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
    let end = gpui::Keystroke::parse("end").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: end.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke: end });
    cx.run_until_parked();
    assert_eq!(policy.preferences().stream_floor_percent, 100);
    assert_eq!(
        store.adaptive_policy().expect("readable"),
        Some(AdaptivePolicyPreferences {
            enabled: true,
            may_lower_recording: true,
            stream_floor_percent: 100,
        })
    );

    // Off again: saved off.
    press(&view, &mut cx, "adaptive-switch");
    assert!(!policy.preferences().enabled);
    assert!(
        !store
            .adaptive_policy()
            .expect("readable")
            .expect("kept")
            .enabled
    );
    view.read_with(&cx, |view, _| assert_eq!(view.adaptive.error, None));
}

#[test]
fn every_floor_offered_is_one_the_policy_takes() {
    for floor in FLOORS {
        assert!(AdaptivePolicyPreferences {
            stream_floor_percent: floor,
            ..AdaptivePolicyPreferences::DEFAULT
        }
        .is_valid());
    }
    assert!(FLOORS.contains(&AdaptivePolicyPreferences::DEFAULT.stream_floor_percent));
}
