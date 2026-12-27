//! Two quick changes of one setting (ADR-0040): the pages run in GPUI's
//! headless window, whose background executor picks the task to run at
//! random from a seed, so over the seeds the older save comes last too.
//! What the store keeps must be the user's last change every time.

use std::sync::Arc;

use gpui::{
    px, size, Entity, TestAppContext, TestDispatcher, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{AdaptivePolicyPreferences, PreferencesStore};
use openrecord_application::ports::telemetry_consent::{
    InMemoryTelemetryConsent, TelemetryConsent, TelemetryConsentStore,
};

use super::telemetry_consent::Question;
use super::{SettingsCategory, SettingsView};
use crate::adaptive::tests::{service, FakeOutputs};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};

/// Enough seeds for both orders of two tasks.
const SEEDS: u64 = 12;

/// The page of `category` over `services`, its background tasks ordered
/// by `seed`.
fn open(
    seed: u64,
    services: UiServices,
    category: SettingsCategory,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::build(TestDispatcher::new(seed), None);
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(900.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(category, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

fn over(store: &Arc<InMemoryPreferencesStore>) -> UiServices {
    UiServices {
        preferences: Arc::clone(store) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    }
}

#[test]
fn the_last_of_two_quick_policy_changes_is_in_force_and_saved() {
    for seed in 0..SEEDS {
        let store = Arc::new(InMemoryPreferencesStore::default());
        let outputs = Arc::new(FakeOutputs::default());
        let policy = service(Arc::clone(&store) as Arc<dyn PreferencesStore>, &outputs);
        let services = UiServices {
            adaptive: Some(Arc::clone(&policy)),
            ..over(&store)
        };
        let (view, mut cx) = open(seed, services, SettingsCategory::Advanced);
        let with_floor = |stream_floor_percent| AdaptivePolicyPreferences {
            stream_floor_percent,
            ..AdaptivePolicyPreferences::DEFAULT
        };
        view.update(&mut cx, |view, cx| {
            view.change_adaptive(Arc::clone(&policy), with_floor(75), cx);
            view.change_adaptive(Arc::clone(&policy), with_floor(100), cx);
        });
        cx.run_until_parked();
        assert_eq!(policy.preferences(), with_floor(100), "seed {seed}");
        let kept = store.adaptive_policy().expect("readable");
        assert_eq!(kept, Some(with_floor(100)), "seed {seed}");
    }
}

#[test]
fn the_last_of_two_quick_presses_of_a_switch_is_saved() {
    for seed in 0..SEEDS {
        let store = Arc::new(InMemoryPreferencesStore::default());
        let (view, mut cx) = open(seed, over(&store), SettingsCategory::Updates);
        view.update(&mut cx, |view, cx| {
            view.set_checks_for_updates(true, cx);
            view.set_checks_for_updates(false, cx);
            view.set_scan_at_start(true, cx);
            view.set_scan_at_start(false, cx);
            view.set_system_notices(true, cx);
            view.set_system_notices(false, cx);
        });
        cx.run_until_parked();
        assert!(
            !store.checks_for_updates().expect("readable"),
            "seed {seed}"
        );
        let recovery = store.recovery_preferences().expect("readable");
        assert!(!recovery.expect("kept").scan_at_start, "seed {seed}");
        assert!(
            !store.system_notifications().expect("readable"),
            "seed {seed}"
        );
    }
}

#[test]
fn the_last_of_two_quick_consent_answers_is_saved() {
    for seed in 0..SEEDS {
        let store = Arc::new(InMemoryTelemetryConsent::default());
        let mut services = UiServices::in_memory();
        services.startup.consent_store = Arc::clone(&store) as Arc<dyn TelemetryConsentStore>;
        let (view, mut cx) = open(seed, services, SettingsCategory::Privacy);
        view.update(&mut cx, |view, cx| {
            view.answer_telemetry(Question::Reports, TelemetryConsent::On, cx);
            view.answer_telemetry(Question::Reports, TelemetryConsent::Off, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            store.consent().expect("readable"),
            TelemetryConsent::Off,
            "seed {seed}"
        );
    }
}
