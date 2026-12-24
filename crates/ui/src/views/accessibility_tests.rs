//! The shell as a screen reader meets it (TASK.md 3, 11.3b): with a
//! screen reader attached to GPUI's test window, Tab walks every stop of
//! the Production tab and of every Settings page, and each stop must be
//! a node of the accessibility tree with a control's role, a name and
//! the value its role announces. Every node that can be pressed or
//! focused, Tab stop or not, is held to the same rule. The shell is
//! driven from the keyboard alone, as its user would; nothing is on
//! screen and the services are in memory.

use std::sync::Arc;

use gpui::{px, size, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::preferences::{
    DelayLivePreferences, DelayPlanPreferences, DelayPolicyPreferences, DelayPreferences,
    DelayProfile,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::KeptLive;
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState, InputKind};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::Protocol;

use super::a11y_audit::{frame, press, tree, walk_tab_stops, Tree, Walk};
use super::settings::SettingsCategory;
use super::Shell;
use crate::services::UiServices;
use crate::test_keys;
use crate::theme::ThemeSettings;

/// More presses than any tab has stops.
const MOST_STOPS: usize = 400;

/// The shell at 1440 x 900 over in-memory services, with a screen reader
/// attached.
fn open() -> VisualTestContext {
    open_over(UiServices::in_memory())
}

/// In-memory services with two channels and an audio routing that has
/// a microphone: Destinations lists them, Audio and the mixer show them.
pub(super) fn populated() -> UiServices {
    let mut services = UiServices::in_memory();
    let mut document = default_document();
    let add = document.add_input_command("Microphone", InputKind::DefaultCapture);
    add.apply(&mut document).expect("an input");
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
        .expect("the routing opens");
    services.audio.routing = Some(Arc::new(routing));
    for (index, name) in ["Main channel", "Backup channel"].iter().enumerate() {
        services
            .destination_service
            .add(
                &DestinationDraft {
                    platform: PlatformId::custom(),
                    channel: (*name).to_owned(),
                    protocol: Protocol::Rtmp,
                    ingest_url: Some("rtmp://127.0.0.1/live".to_owned()),
                    enabled: index == 0,
                },
                None,
            )
            .expect("the channel is added");
    }
    services
}

/// [`populated`] with Instant Delay set so that its page draws every
/// section `profile` has: a preset, a delay of its own for each channel,
/// and a source kept live, whose warning is still to be answered.
pub(super) fn delayed(profile: DelayProfile) -> UiServices {
    let services = populated();
    let mut settings = DelayPreferences {
        target: StreamDelay::from_seconds(90).expect("a delay"),
        ..DelayPreferences::DEFAULT
    };
    settings
        .add_preset("Ranked", StreamDelay::from_seconds(120).expect("a delay"))
        .expect("a preset");
    let routing = services.audio.routing.as_ref().expect("a routing");
    let kept = routing.document().inputs.last().expect("an input").id;
    let store = &services.preferences;
    store.save_delay_preferences(&settings).expect("in memory");
    store
        .save_delay_policy(DelayPolicyPreferences {
            profile,
            ..DelayPolicyPreferences::DEFAULT
        })
        .expect("in memory");
    store
        .save_delay_plan(&DelayPlanPreferences {
            per_destination: true,
            ..DelayPlanPreferences::DEFAULT
        })
        .expect("in memory");
    store
        .save_delay_live(&DelayLivePreferences {
            kept: vec![KeptLive::Input(kept)],
            ..DelayLivePreferences::default()
        })
        .expect("in memory");
    services
}

/// Open the page of `category` from the tab bar, with the keyboard.
pub(super) fn open_settings_page(cx: &mut VisualTestContext, category: SettingsCategory) {
    tab_to(cx, TAB_BAR);
    press(cx, "right");
    press(cx, "right");
    press(cx, "enter");
    tab_to(cx, RAIL);
    let down = SettingsCategory::ALL
        .into_iter()
        .position(|known| known == category)
        .expect("a category");
    for _ in 0..down {
        press(cx, "down");
    }
    for _ in 0..4 {
        frame(cx);
    }
}

/// The shell at 1440 x 900 over `services`, with a screen reader
/// attached.
fn open_over(services: UiServices) -> VisualTestContext {
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    for _ in 0..10 {
        frame(&mut cx);
    }
    cx
}

/// Press Tab until the focus is on the element whose id is `element`.
pub(super) fn tab_to(cx: &mut VisualTestContext, element: &str) {
    if cx.update(|window, cx| window.focused(cx)).is_none() {
        cx.update(gpui::Window::focus_next);
        frame(cx);
    }
    for _ in 0..MOST_STOPS {
        if tree(cx)
            .focused()
            .is_some_and(|node| node.element.contains(element))
        {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reaches {element}");
}

/// The tab bar's element id.
pub(super) const TAB_BAR: &str = "\"tab-bar\"";
/// The Settings category rail's element id.
pub(super) const RAIL: &str = "\"settings-rail\"";

/// The tab bar's tabs, by name, and the one selected.
fn tabs(cx: &mut VisualTestContext) -> Vec<String> {
    tree(cx)
        .nodes
        .iter()
        .filter(|node| node.role == "Tab" && node.element.contains("\"tab\""))
        .filter_map(|node| node.name().map(str::to_owned))
        .collect()
}

/// The buttons and switches drawn in `place` that `walk` never reached,
/// but for the bell of the title bar, which has its shortcut and leaves
/// the focus where it is.
fn without_the_keyboard(walk: &Walk, tree: &Tree, place: &str) -> Vec<String> {
    walk.unreached(tree)
        .into_iter()
        .filter(|node| !node.contains("\"notifications\""))
        .map(|node| format!("{place}: Tab never reaches {node}"))
        .collect()
}

#[test]
fn every_stop_of_production_has_a_role_and_a_name() {
    let mut cx = open();
    tab_to(&mut cx, TAB_BAR);
    let walk = walk_tab_stops(&mut cx, "Production");
    println!("Production: {} stops {:?}", walk.stops.len(), walk.stops);
    let mut problems = without_the_keyboard(&walk, &tree(&mut cx), "Production");
    problems.extend(walk.problems);
    problems.extend(
        tree(&mut cx)
            .unnamed_controls()
            .into_iter()
            .map(|problem| format!("Production: {problem}")),
    );
    assert!(walk.stops.len() >= 16, "only {} stops", walk.stops.len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Open Settings from the tab bar and walk every page, from the
/// category rail, as a screen reader meets it; the failures, by page.
fn walk_every_settings_page(cx: &mut VisualTestContext) -> Vec<String> {
    tab_to(cx, TAB_BAR);
    // Right past Library, then Enter opens Settings, on its first
    // category.
    press(cx, "right");
    press(cx, "right");
    press(cx, "enter");
    let mut problems = Vec::new();
    for (index, category) in SettingsCategory::ALL.into_iter().enumerate() {
        if index > 0 {
            // Down on the category rail opens the next page.
            tab_to(cx, RAIL);
            press(cx, "down");
        }
        for _ in 0..4 {
            frame(cx);
        }
        let place = format!("Settings > {}", category.label());
        problems.extend(walk(cx, &place));
    }
    problems
}

/// Walk the Tab stops from the focus, and every control of the tree,
/// naming what fails in `place`.
fn walk(cx: &mut VisualTestContext, place: &str) -> Vec<String> {
    let walk = walk_tab_stops(cx, place);
    println!("{place}: {} stops {:?}", walk.stops.len(), walk.stops);
    // The tab bar and the category rail at least.
    assert!(walk.stops.len() >= 2, "{place}: {} stops", walk.stops.len());
    let mut problems = without_the_keyboard(&walk, &tree(cx), place);
    problems.extend(walk.problems);
    problems.extend(
        tree(cx)
            .unnamed_controls()
            .into_iter()
            .map(|problem| format!("{place}: {problem}")),
    );
    problems.dedup();
    problems
}

#[test]
fn every_stop_of_every_settings_page_has_a_role_and_a_name() {
    let mut cx = open();
    let problems = walk_every_settings_page(&mut cx);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_settings_page_over_channels_and_a_routing_has_named_stops() {
    let mut cx = open_over(populated());
    let problems = walk_every_settings_page(&mut cx);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_instant_delay_page_has_named_stops_in_every_profile() {
    let mut stops = Vec::new();
    for profile in [
        DelayProfile::Competitive,
        DelayProfile::Balanced,
        DelayProfile::Cinematic,
    ] {
        let mut cx = open_over(delayed(profile));
        open_settings_page(&mut cx, SettingsCategory::InstantDelay);
        let problems = walk(&mut cx, &format!("Instant Delay, {profile:?}"));
        assert!(problems.is_empty(), "{}", problems.join("\n"));
        let drawn = tree(&mut cx).nodes;
        // The sources kept live are offered, but never in Competitive.
        assert_eq!(
            drawn.iter().any(|n| n.element.contains("delay-live-input")),
            profile != DelayProfile::Competitive,
            "{profile:?}"
        );
        stops.push(drawn.len());
    }
    assert!(stops[0] < stops[1] && stops[1] < stops[2], "{stops:?}");
}

#[test]
fn the_platform_picker_and_the_destination_form_have_named_stops() {
    let mut cx = open_over(populated());
    tab_to(&mut cx, TAB_BAR);
    press(&mut cx, "right");
    press(&mut cx, "right");
    press(&mut cx, "enter");
    // Destinations, the fourth category.
    tab_to(&mut cx, RAIL);
    for _ in 0..3 {
        press(&mut cx, "down");
    }
    // Add destination opens the picker.
    tab_to(&mut cx, "\"add-destination\"");
    press(&mut cx, "enter");
    let mut problems = walk(&mut cx, "Platform picker");
    // The first platform opens its form.
    tab_to(&mut cx, "\"platform-tile\"");
    press(&mut cx, "enter");
    problems.extend(walk(&mut cx, "Destination form"));
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_stop_of_the_library_has_a_role_and_a_name() {
    let mut cx = open_over(populated());
    tab_to(&mut cx, TAB_BAR);
    press(&mut cx, "right");
    press(&mut cx, "enter");
    let problems = walk(&mut cx, "Library");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_tab_bar_is_a_named_list_of_four_named_tabs() {
    let mut cx = open();
    tab_to(&mut cx, TAB_BAR);
    let bar = tree(&mut cx)
        .focused()
        .cloned()
        .expect("the tab bar is a node");
    assert_eq!(
        (bar.role.as_str(), bar.name()),
        ("TabList", Some("Sections"))
    );
    assert_eq!(
        tabs(&mut cx),
        ["Production", "Library", "Settings", "Marketplace"]
    );
}

#[test]
fn the_tabs_are_named_in_the_language_of_the_interface() {
    let mut cx = open();
    cx.update(|_, cx| {
        crate::locale::choose(
            crate::locale::LanguageChoice::Fixed(crate::locale::Language::French),
            cx,
        );
    });
    frame(&mut cx);
    tab_to(&mut cx, TAB_BAR);
    let bar = tree(&mut cx)
        .focused()
        .cloned()
        .expect("the tab bar is a node");
    assert_eq!(bar.name(), Some("Sections"));
    assert_eq!(
        tabs(&mut cx),
        ["Production", "Bibliothèque", "Paramètres", "Marketplace"]
    );
    // Leave the thread in English for the next test.
    cx.update(|_, cx| {
        crate::locale::choose(
            crate::locale::LanguageChoice::Fixed(crate::locale::Language::English),
            cx,
        );
    });
}

#[test]
fn every_button_of_the_channels_and_of_each_drawer_is_a_tab_stop() {
    for drawer in [
        "secondary-shift-c",
        "secondary-shift-p",
        "secondary-shift-l",
    ] {
        let mut cx = open_over(populated());
        test_keys::press(&mut cx, drawer);
        for _ in 0..4 {
            frame(&mut cx);
        }
        tab_to(&mut cx, TAB_BAR);
        let problems = walk(&mut cx, drawer);
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }
}

#[test]
fn the_chat_is_pinned_and_hidden_from_the_keyboard() {
    let mut cx = open();
    test_keys::press(&mut cx, "secondary-shift-c");
    frame(&mut cx);
    let pin = |cx: &mut VisualTestContext| {
        let tree = tree(cx);
        let name = tree.focused().and_then(|node| node.name());
        name.map(str::to_owned)
    };
    tab_to(&mut cx, "\"chat-pin\"");
    let before = pin(&mut cx).expect("the pin has a name");
    assert!(cx.debug_bounds("focus-ring").is_some(), "the ring is drawn");
    press(&mut cx, "enter");
    let after = pin(&mut cx).expect("the focus stays on the pin");
    assert_ne!(before, after, "pinned");
    tab_to(&mut cx, "\"chat-hide\"");
    press(&mut cx, "enter");
    assert!(cx.debug_bounds("chat-drawer").is_none(), "hidden");
}
