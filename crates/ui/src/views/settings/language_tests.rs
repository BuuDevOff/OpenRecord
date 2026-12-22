//! The interface's language is chosen in Settings and the Recording page
//! follows it as it changes (ADR-0118): the Settings tab runs in GPUI's
//! test window (ADR-0040), over in-memory ports, nothing on screen. The
//! language is chosen with the keys alone; the page is drawn in English,
//! switched to French and back, and the fields' names, which the fields
//! keep, follow at the next frame. The choice is saved with the
//! preferences and the next start speaks it (ADR-0249).

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::system_languages::FixedLanguages;

use crate::locale::{self, Language, LanguageChoice, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Recording page, with the system language
/// `system`.
fn open(system: &[&str]) -> (VisualTestContext, Entity<SettingsView>) {
    open_on(system, SettingsCategory::Recording)
}

/// The Settings tab on `category`, with the system language `system`.
fn open_on(
    system: &[&str],
    category: SettingsCategory,
) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices::in_memory());
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags(system));
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| view.select(category, cx));
    frame(&mut cx);
    (cx, view)
}

/// The accessible names of the page's three fields: the file name
/// pattern, then the two disk space levels.
fn field_names(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let view = view.read(cx);
        let mut inputs = Vec::new();
        inputs.extend(view.names.input().cloned());
        inputs.extend(view.space.inputs().into_iter().flatten().cloned());
        inputs
            .iter()
            .map(|input| {
                let debug = format!("{:?}", input.read(cx));
                let start = debug.find("aria_label: \"").map(|at| at + 13);
                start
                    .and_then(|start| {
                        debug[start..]
                            .find('"')
                            .map(|end| debug[start..start + end].to_owned())
                    })
                    .unwrap_or_default()
            })
            .collect()
    })
}

#[test]
fn the_recording_page_switches_language_without_closing() {
    let (mut cx, view) = open(&["de-DE"]);
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::English);
    assert_eq!(
        field_names(&view, &mut cx),
        ["File name pattern", "Say space is low under", "Stop under"]
    );

    cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::French), cx));
    frame(&mut cx);
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::French);
    assert_eq!(
        field_names(&view, &mut cx),
        [
            "Modèle de nom de fichier",
            "Signaler l’espace faible sous",
            "Arrêter sous"
        ]
    );

    // Back to the system's language, which the interface does not have.
    cx.update(|_, cx| locale::choose(LanguageChoice::System, cx));
    frame(&mut cx);
    assert_eq!(
        field_names(&view, &mut cx),
        ["File name pattern", "Say space is low under", "Stop under"]
    );
}

#[test]
fn a_french_system_opens_the_page_in_french() {
    let (mut cx, view) = open(&["fr-CA", "en-US"]);
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::French);
    assert_eq!(
        field_names(&view, &mut cx),
        [
            "Modèle de nom de fichier",
            "Signaler l’espace faible sous",
            "Arrêter sous"
        ]
    );
}

#[test]
fn the_language_is_chosen_from_the_keyboard_and_applies_at_once() {
    let (mut cx, view) = open_on(&["fr-FR"], SettingsCategory::General);
    let language = |cx: &mut VisualTestContext| cx.update(|_, cx| locale::language(cx));
    let choice = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.global::<Locale>().choice());
    // System, on a French computer.
    assert_eq!(language(&mut cx), Language::French);
    assert_eq!(choice(&mut cx), LanguageChoice::System);

    let control = view.update(&mut cx, |view, cx| {
        view.focus.get("general-language", 0, cx)
    });
    cx.update(|window, cx| window.focus(&control, cx));
    cx.run_until_parked();
    for (key, wanted, speaks) in [
        (
            "right",
            LanguageChoice::Fixed(Language::English),
            Language::English,
        ),
        (
            "right",
            LanguageChoice::Fixed(Language::French),
            Language::French,
        ),
        ("home", LanguageChoice::System, Language::French),
        (
            "down",
            LanguageChoice::Fixed(Language::English),
            Language::English,
        ),
    ] {
        cx.simulate_keystrokes(key);
        frame(&mut cx);
        assert_eq!(choice(&mut cx), wanted, "after {key}");
        assert_eq!(language(&mut cx), speaks, "after {key}");
    }

    // The Recording page, opened next, speaks the chosen English.
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Recording, cx);
    });
    frame(&mut cx);
    assert_eq!(
        field_names(&view, &mut cx),
        ["File name pattern", "Say space is low under", "Stop under"]
    );
}

#[test]
fn every_settings_page_draws_in_french() {
    for category in SettingsCategory::ALL {
        let (mut cx, view) = open_on(&["fr-FR"], category);
        cx.update(|_, cx| assert_eq!(locale::language(cx), Language::French));
        view.read_with(&cx, |view, _| assert_eq!(view.category(), category));
        assert_ne!(category.label_in(Language::French), category.slug());
    }
}

/// A Settings tab on the General page, as the shell opens it: the
/// locale set by `locale::init` from `preferences` and a system that
/// prefers `system`.
fn start(
    preferences: &Arc<InMemoryPreferencesStore>,
    system: &[&str],
) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        system_languages: Arc::new(FixedLanguages::new(system.iter().copied())),
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.update(locale::init);
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::General, cx);
        view
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frame(&mut cx);
    (cx, view)
}

#[test]
fn the_chosen_language_is_saved_and_comes_back_at_the_next_start() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = start(&preferences, &["de-DE"]);
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::English);
    assert_eq!(preferences.interface_language().expect("readable"), None);

    // Français, from the keyboard: System, English, then Français.
    let control = view.update(&mut cx, |view, cx| {
        view.focus.get("general-language", 0, cx)
    });
    cx.update(|window, cx| window.focus(&control, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("right right");
    frame(&mut cx);
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::French);
    assert_eq!(
        preferences
            .interface_language()
            .expect("readable")
            .as_deref(),
        Some("fr"),
        "the last of two quick choices is the one kept"
    );
    view.read_with(&cx, |view, _| assert_eq!(view.language_save.error, None));
    drop((cx, view));

    // The next start, on the same preferences, speaks French at once.
    let (mut cx, view) = start(&preferences, &["de-DE"]);
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::French);
    assert_eq!(
        cx.update(|_, cx| cx.global::<Locale>().choice()),
        LanguageChoice::Fixed(Language::French)
    );

    // Back to System: nothing is kept, and the next start follows the
    // computer's languages again.
    let control = view.update(&mut cx, |view, cx| {
        view.focus.get("general-language", 0, cx)
    });
    cx.update(|window, cx| window.focus(&control, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("home");
    frame(&mut cx);
    assert_eq!(preferences.interface_language().expect("readable"), None);
    drop((cx, view));
    let (mut cx, _view) = start(&preferences, &["fr-CA"]);
    assert_eq!(
        cx.update(|_, cx| cx.global::<Locale>().choice()),
        LanguageChoice::System
    );
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::French);
    // Leave the thread in English for whatever runs on it next.
    cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::English), cx));
}

#[test]
fn a_saved_language_this_build_does_not_have_follows_the_system() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_interface_language(Some("de"))
        .expect("a valid tag");
    let (mut cx, _view) = start(&preferences, &["fr-FR"]);
    assert_eq!(
        cx.update(|_, cx| cx.global::<Locale>().choice()),
        LanguageChoice::System
    );
    assert_eq!(cx.update(|_, cx| locale::language(cx)), Language::French);
    assert_eq!(
        preferences
            .interface_language()
            .expect("readable")
            .as_deref(),
        Some("de"),
        "kept as it is until the user chooses"
    );
    cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::English), cx));
}
