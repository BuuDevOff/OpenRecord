//! How the delayed content is kept: the estimate in words, and the
//! section in GPUI's test window over in-memory ports, nothing on screen.

use std::sync::Arc;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext,
    WeakEntity, Window,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayReadout, InstantDelayControl,
};
use openrecord_application::ports::packet_store::StorageEstimate;
use openrecord_application::ports::preferences::{
    DelayFailure, DelayPolicyPreferences, DelayPreferences, DelayProfile, DelayStorageMode,
    PreferencesStore,
};
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use super::{estimate_lines, Limit, FAILURE, LOWERING, PERFORMANCE, PROFILE, STORAGE};
use crate::locale::{Language, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

const ON_DISK: StorageEstimate = StorageEstimate {
    video_kbps: 6_000,
    disk_bytes: 1_610_612_736,
    memory_bytes: 5 * 1024 * 1024,
    bytes_per_second: 900_000,
    bytes_per_hour: 3_221_225_472,
    within_budget: true,
};

#[test]
fn the_estimate_says_what_a_delay_takes_in_both_languages() {
    let said = |estimate: &StorageEstimate, language| {
        estimate_lines(estimate, delay(600), DelayUnit::MinutesSeconds, language)
    };
    assert_eq!(
        said(&ON_DISK, Language::English),
        [
            "10:00 at up to 6 Mbit/s takes at most 1.5 GB on disk and 5 MB of memory.",
            "It writes up to 1 MB per second, 3.0 GB per hour of streaming.",
        ]
    );
    assert_eq!(
        said(&ON_DISK, Language::French)[0],
        "10:00 jusqu’à 6\u{a0}Mbit/s prend au plus 1,5\u{a0}Go sur le disque et 5\u{a0}Mo de mémoire."
    );
    let in_memory = StorageEstimate {
        disk_bytes: 0,
        memory_bytes: 40 * 1024 * 1024 + 1,
        bytes_per_second: 0,
        bytes_per_hour: 0,
        ..ON_DISK
    };
    assert_eq!(
        said(&in_memory, Language::English),
        ["10:00 at up to 6 Mbit/s takes at most 41 MB of memory. Nothing is written to the disk."]
    );
}

#[test]
fn a_limit_reads_whole_numbers_within_its_bounds_and_0_lifts_the_disks() {
    let policy = DelayPolicyPreferences::DEFAULT;
    let memory = |typed: &str| {
        Limit::Memory
            .typed(policy, typed)
            .map(|next| next.memory_mib)
    };
    assert_eq!(memory(" 512 "), Some(512));
    for wrong in ["", "15", "4097", "-64", "64.5", "lots", "99999999999"] {
        assert_eq!(memory(wrong), None, "{wrong}");
    }
    let disk = |typed: &str| Limit::Disk.typed(policy, typed).map(|next| next.disk_gib);
    assert_eq!(disk("4"), Some(Some(4)));
    assert_eq!(disk("0"), Some(None));
    assert_eq!(disk("65"), None);
}

/// An Instant Delay that only estimates, by the policy saved now.
struct Estimates(Arc<InMemoryPreferencesStore>);

impl InstantDelayControl for Estimates {
    fn readout(&self) -> DelayReadout {
        DelayReadout::OFF
    }

    fn command(&self, _command: DelayCommand, _confirmed: bool) -> Result<(), DelayCommandError> {
        Err(DelayCommandError::Unavailable)
    }

    fn estimate(&self, delay: StreamDelay) -> Option<StorageEstimate> {
        let policy = self.0.delay_policy().unwrap().unwrap_or_default();
        (!delay.is_off()).then_some(StorageEstimate {
            within_budget: policy.disk_gib != Some(1),
            ..ON_DISK
        })
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn open(preferences: &Arc<InMemoryPreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        instant_delay: Some(Arc::new(Estimates(Arc::clone(preferences)))),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags(["en-US"]));
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::InstantDelay, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    (cx, view)
}

/// Give the choice `id` the focus and press `key` in it.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, id: &str, key: &str) {
    let focus = view
        .read_with(cx, |view, _| view.focus.existing(id, 0))
        .unwrap_or_else(|| panic!("{id} is not drawn"));
    cx.update(|window, cx| window.focus(&focus, cx));
    frame(cx);
    cx.simulate_keystrokes(key);
    frame(cx);
}

fn submit(view: &Entity<SettingsView>, cx: &mut VisualTestContext, limit: Limit, typed: &str) {
    let (input, _) = view
        .read_with(cx, |view, _| view.delay.policy.input(limit))
        .expect("the field is made");
    input.update(cx, |input, cx| input.set_text(typed, cx));
    view.update(cx, |view, cx| view.save_delay_limit(limit, cx));
    frame(cx);
}

/// What screen readers find on the page: every name and value.
fn read(cx: &mut VisualTestContext) -> Vec<String> {
    crate::views::a11y_audit::tree(cx)
        .nodes
        .into_iter()
        .filter_map(|node| node.label.or(node.value))
        .collect()
}

#[test]
fn the_profile_the_storage_and_the_limits_are_saved_as_they_are_chosen() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_delay_preferences(&DelayPreferences {
            target: delay(600),
            ..DelayPreferences::DEFAULT
        })
        .unwrap();
    let (mut cx, view) = open(&preferences);
    cx.simulate_accessibility_activation();
    frame(&mut cx);
    let saved = || preferences.delay_policy().unwrap();
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.policy.shown()),
        Some(DelayPolicyPreferences::DEFAULT)
    );
    // Competitive keeps the content on the disk: no choice of storage.
    view.read_with(&cx, |view, _| {
        assert!(view.focus.existing(STORAGE, 0).is_none());
    });
    assert_eq!(saved(), None, "opening the page saves nothing");

    press(&view, &mut cx, PROFILE, "right");
    assert_eq!(saved().unwrap().profile, DelayProfile::Balanced);
    press(&view, &mut cx, STORAGE, "right");
    assert_eq!(saved().unwrap().storage, DelayStorageMode::Hybrid);
    submit(&view, &mut cx, Limit::Memory, "512");
    assert_eq!(saved().unwrap().memory_mib, 512);

    // A limit that does not read says so and saves nothing.
    submit(&view, &mut cx, Limit::Disk, "65");
    assert_eq!(saved().unwrap().disk_gib, None);
    let refused = |cx: &VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.delay
                .policy
                .input(Limit::Disk)
                .is_some_and(|(_, refused)| refused)
        })
    };
    assert!(refused(&cx));
    let over = "This delay does not fit these limits: Go Live refuses to start with it.";
    assert!(!read(&mut cx).iter().any(|name| name == over));
    submit(&view, &mut cx, Limit::Disk, "1");
    assert!(!refused(&cx));
    assert_eq!(saved().unwrap().disk_gib, Some(1));
    assert_eq!(saved().unwrap().memory_mib, 512, "the others are kept");
    assert!(read(&mut cx).iter().any(|name| name == over));

    // Back to Competitive: the choice of storage is kept, not used.
    press(&view, &mut cx, PROFILE, "left");
    let policy = saved().unwrap();
    assert_eq!(policy.storage, DelayStorageMode::Hybrid);
    assert_eq!(policy.effective_storage(), DelayStorageMode::Disk);
}

#[test]
fn how_a_delay_goes_down_and_what_a_fault_does_are_saved_as_they_are_chosen() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let saved = || preferences.delay_policy().unwrap().unwrap_or_default();
    press(&view, &mut cx, FAILURE, "right");
    assert_eq!(saved().failure, DelayFailure::Stop);
    let switch = |view: &Entity<SettingsView>, cx: &mut VisualTestContext, (name, id)| {
        let focus = view
            .read_with(cx, |view, _| view.focus.existing(name, id))
            .expect("the switch is drawn");
        cx.update(|window, cx| window.focus(&focus, cx));
        frame(cx);
        let keystroke = Keystroke::parse("space").unwrap();
        cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke });
        frame(cx);
    };
    assert!(saved().performance, "on until it is turned off");
    switch(&view, &mut cx, (PERFORMANCE, 0));
    assert!(!saved().performance);
    switch(&view, &mut cx, (LOWERING, 0));
    assert!(saved().gradual && !saved().save_skipped);
    switch(&view, &mut cx, (LOWERING, 1));
    assert!(saved().gradual && saved().save_skipped);
    switch(&view, &mut cx, (LOWERING, 0));
    assert!(!saved().gradual && !saved().performance);
    assert_eq!(saved().failure, DelayFailure::Stop, "the others are kept");
}
