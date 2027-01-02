//! The interface speaks the user's language everywhere, at once
//! (ADR-0294): the shell the app opens, over in-memory services, whose kept
//! preference or a choice made while pages are open asks for French, and
//! for each other translation where the whole interface is walked.
//!
//! Two things are held on every page. No name, description or value of the
//! accessibility tree is a text the catalog has in English and says
//! otherwise in that language. And no page asks the catalog for an English text
//! while it is drawn, which also covers the texts screen readers skip.
//! Nothing is on screen.

use std::collections::HashSet;

use gpui::{px, size, TestAppContext, VisualTestContext};
use openrecord_application::ports::preferences::DelayProfile;
use openrecord_domain::source::SourceKindTag;

use super::a11y_audit::{frame, press, tree};
use super::accessibility_tests::{delayed, open_settings_page, populated, tab_to, RAIL, TAB_BAR};
use super::settings::SettingsCategory;
use super::Shell;
use crate::locale::{asked, choose, text, Key, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::ThemeSettings;

/// The shell over `services`, with a screen reader attached.
fn open(services: UiServices) -> VisualTestContext {
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    draw(&mut cx);
    cx
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..6 {
        frame(cx);
    }
}

fn speak(cx: &mut VisualTestContext, language: Language) {
    cx.update(|_, cx| choose(LanguageChoice::Fixed(language), cx));
    draw(cx);
}

/// Every language the interface is translated into.
fn translations() -> impl Iterator<Item = Language> {
    Language::ALL
        .into_iter()
        .filter(|language| *language != Language::English)
}

/// The catalog's English texts that `language` says otherwise, those
/// without a slot: what no page may show in it.
fn english_only(language: Language) -> HashSet<&'static str> {
    let translated: HashSet<&str> = Key::ALL.iter().map(|key| text(*key, language)).collect();
    Key::ALL
        .iter()
        .map(|key| text(*key, Language::English))
        .filter(|english| !translated.contains(english) && !english.contains('{'))
        // The names the routing of the tests gives its inputs, which are
        // the user's to change, not texts of a page.
        .filter(|english| !["Microphone", "Desktop Audio"].contains(english))
        .collect()
}

/// What `place` still says in English while the interface speaks another
/// language.
fn english_left(cx: &mut VisualTestContext, place: &str) -> Vec<String> {
    let language = cx.update(|_, cx| crate::locale::language(cx));
    let english = english_only(language);
    asked::start();
    draw(cx);
    let mut left: Vec<String> = asked::english()
        .into_iter()
        .map(|key| format!("{place}: {key:?} is drawn in English"))
        .collect();
    for node in tree(cx).nodes {
        for said in [&node.label, &node.description, &node.value]
            .into_iter()
            .flatten()
        {
            if english.contains(said.as_str()) {
                left.push(format!("{place}: {said:?} at {}", node.source));
            }
        }
    }
    left.sort();
    left.dedup();
    left
}

/// Whether a node of the accessibility tree is named `name`.
fn says(cx: &mut VisualTestContext, name: &str) -> bool {
    tree(cx).nodes.iter().any(|node| node.name() == Some(name))
}

/// Open Settings from the tab bar and look at each page.
fn every_settings_page(cx: &mut VisualTestContext) -> Vec<String> {
    tab_to(cx, TAB_BAR);
    press(cx, "right");
    press(cx, "right");
    press(cx, "enter");
    let mut left = Vec::new();
    for (index, category) in SettingsCategory::ALL.into_iter().enumerate() {
        if index > 0 {
            tab_to(cx, RAIL);
            press(cx, "down");
        }
        draw(cx);
        let place = format!("Settings > {}", category.label_in(Language::English));
        left.extend(english_left(cx, &place));
    }
    left
}

#[test]
fn a_kept_language_reaches_every_page_the_app_opens() {
    for language in translations() {
        let services = populated();
        services
            .preferences
            .save_interface_language(Some(language.code()))
            .expect("kept in memory");
        let mut cx = open(services);
        let mut left = english_left(&mut cx, "Production");
        left.extend(every_settings_page(&mut cx));
        speak(&mut cx, Language::English);
        assert!(left.is_empty(), "{language:?}:\n{}", left.join("\n"));
    }
}

#[test]
fn the_instant_delay_page_speaks_french_in_every_profile() {
    for profile in [
        DelayProfile::Competitive,
        DelayProfile::Balanced,
        DelayProfile::Cinematic,
    ] {
        let services = delayed(profile);
        services
            .preferences
            .save_interface_language(Some("fr"))
            .expect("kept in memory");
        let mut cx = open(services);
        open_settings_page(&mut cx, SettingsCategory::InstantDelay);
        let left = english_left(&mut cx, &format!("Instant Delay, {profile:?}"));
        let unnamed = tree(&mut cx).unnamed_controls();
        speak(&mut cx, Language::English);
        assert!(left.is_empty(), "{}", left.join("\n"));
        assert_eq!(unnamed, Vec::<String>::new(), "{profile:?}");
    }
}

#[test]
fn production_follows_a_change_of_language_at_once() {
    let mut cx = open(populated());
    // Drawn in English first, so that whatever is kept was made in it.
    assert!(says(&mut cx, "Go Live"));
    speak(&mut cx, Language::French);
    let left = english_left(&mut cx, "Production");
    assert!(left.is_empty(), "{}", left.join("\n"));
    assert!(says(&mut cx, "Lancer le direct"));
    speak(&mut cx, Language::English);
}

#[test]
fn an_open_destination_form_follows_a_change_of_language_at_once() {
    let mut cx = open(populated());
    tab_to(&mut cx, TAB_BAR);
    press(&mut cx, "right");
    press(&mut cx, "right");
    press(&mut cx, "enter");
    tab_to(&mut cx, RAIL);
    for _ in 0..5 {
        press(&mut cx, "down");
    }
    tab_to(&mut cx, "\"add-destination\"");
    press(&mut cx, "enter");
    speak(&mut cx, Language::French);
    let mut left = english_left(&mut cx, "Platform picker");
    speak(&mut cx, Language::English);
    tab_to(&mut cx, "\"platform-tile\"");
    press(&mut cx, "enter");
    // A refused save leaves its messages on the fields.
    tab_to(&mut cx, "\"save-destination-form\"");
    press(&mut cx, "enter");
    speak(&mut cx, Language::French);
    left.extend(english_left(&mut cx, "Destination form"));
    assert!(left.is_empty(), "{}", left.join("\n"));
    speak(&mut cx, Language::English);
}

/// Production with a scene and a source of each kind the rail lists.
fn with_scenes() -> UiServices {
    let services = populated();
    let scenes = &services.scenes.service;
    let scene = scenes.add_scene(Some("Atelier")).expect("a scene");
    for (number, tag) in SourceKindTag::ALL.into_iter().enumerate() {
        scenes
            .add_source(scene, tag.default_kind(), Some(&format!("S{number}")))
            .expect("a source");
    }
    services
}

/// The menu of each source, of the scene, and what they say of a source
/// that is not drawn.
#[test]
fn the_menus_of_the_scenes_rail_speak_french() {
    let mut cx = open(with_scenes());
    speak(&mut cx, Language::French);
    let mut left = english_left(&mut cx, "Production");
    tab_to(&mut cx, "\"scene-list\"");
    press(&mut cx, "shift-f10");
    left.extend(english_left(&mut cx, "The menu of a scene"));
    assert!(says(&mut cx, "Renommer"), "the scene's menu is open");
    press(&mut cx, "escape");
    tab_to(&mut cx, "\"source-tree\"");
    press(&mut cx, "home");
    for number in 0..SourceKindTag::ALL.len() {
        press(&mut cx, "shift-f10");
        left.extend(english_left(
            &mut cx,
            &format!("The menu of source {number}"),
        ));
        assert!(
            says(&mut cx, "Dupliquer comme instance"),
            "the menu of source {number}"
        );
        press(&mut cx, "escape");
        press(&mut cx, "down");
    }
    left.sort();
    left.dedup();
    assert!(left.is_empty(), "{}", left.join("\n"));
    speak(&mut cx, Language::English);
}
