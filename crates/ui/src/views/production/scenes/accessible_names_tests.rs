//! Production in a headless window (ADR-0040) with the sample scenes:
//! every button and switch it exposes to screen readers has a name, and
//! the icon-only controls of the source tree show a tooltip saying it.
//! With channels too, and with the recordings library open, Tab walks
//! every stop as a screen reader meets it (`views/a11y_audit.rs`).

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::muxing::Container;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_application::services::recording_library::LibraryState;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState, InputKind};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::demo;
use crate::media::MediaServices;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::motion;
use crate::views::a11y_audit;
use crate::views::production::actions::LIBRARY;
use crate::views::production::media_fakes::{
    self, entry, FakeFiles, FakeLister, FakeOpener, FakeRemux, Opened,
};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Roles a user presses or switches: each needs a name.
const NAMED_ROLES: [&str; 6] = [
    "Button",
    "Switch",
    "CheckBox",
    "RadioButton",
    "Tab",
    "MenuItem",
];

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Production at 1440 x 900 over in-memory services holding the sample
/// scenes ("Main camera" active: Camera, the nested Overlay and the Brand
/// group), with a screen reader attached.
fn open() -> VisualTestContext {
    let mut app = TestAppContext::single();
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = SceneService::new(repository).expect("the sample scenes load");
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::new(service);
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    frames(&mut cx, 30);
    cx
}

/// A JSON value, enough to read GPUI's accessibility tree dump.
#[derive(Debug)]
enum Json {
    Null,
    Bool,
    Number,
    Text(String),
    List,
    Object(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// A small recursive-descent JSON reader: strings with their escapes,
/// numbers, booleans, null, lists and objects.
struct Reader<'a> {
    rest: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Reader<'_> {
    fn skip_space(&mut self) {
        while self.rest.next_if(|c| c.is_whitespace()).is_some() {}
    }

    fn expect(&mut self, wanted: char) {
        self.skip_space();
        assert_eq!(self.rest.next(), Some(wanted), "malformed JSON");
    }

    fn value(&mut self) -> Json {
        self.skip_space();
        match self.rest.peek().copied() {
            Some('{') => {
                self.rest.next();
                let mut fields = Vec::new();
                self.skip_space();
                if self.rest.next_if_eq(&'}').is_some() {
                    return Json::Object(fields);
                }
                loop {
                    self.skip_space();
                    let Json::Text(key) = self.value() else {
                        panic!("an object key is a string");
                    };
                    self.expect(':');
                    fields.push((key, self.value()));
                    self.skip_space();
                    match self.rest.next() {
                        Some(',') => {}
                        Some('}') => return Json::Object(fields),
                        other => panic!("malformed object at {other:?}"),
                    }
                }
            }
            Some('[') => {
                self.rest.next();
                self.skip_space();
                if self.rest.next_if_eq(&']').is_some() {
                    return Json::List;
                }
                loop {
                    // The lists (children, actions) are not read.
                    self.value();
                    self.skip_space();
                    match self.rest.next() {
                        Some(',') => {}
                        Some(']') => return Json::List,
                        other => panic!("malformed list at {other:?}"),
                    }
                }
            }
            Some('"') => {
                self.rest.next();
                let mut text = String::new();
                loop {
                    match self.rest.next().expect("a closed string") {
                        '"' => return Json::Text(text),
                        '\\' => match self.rest.next().expect("an escape") {
                            'u' => {
                                let hex: String = (0..4).filter_map(|_| self.rest.next()).collect();
                                let code = u32::from_str_radix(&hex, 16).expect("hex digits");
                                text.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                            }
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            'r' => text.push('\r'),
                            other => text.push(other),
                        },
                        other => text.push(other),
                    }
                }
            }
            Some('t' | 'f') => {
                while self.rest.next_if(char::is_ascii_alphabetic).is_some() {}
                Json::Bool
            }
            Some('n') => {
                while self.rest.next_if(char::is_ascii_alphabetic).is_some() {}
                Json::Null
            }
            _ => {
                while self
                    .rest
                    .next_if(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
                    .is_some()
                {}
                Json::Number
            }
        }
    }
}

/// Every node of the last frame's accessibility tree: its element id
/// (debug builds), role and name.
fn nodes(cx: &mut VisualTestContext) -> Vec<(String, String, Option<String>)> {
    let dump = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is attached");
    let tree = Reader {
        rest: dump.chars().peekable(),
    }
    .value();
    let Some(Json::Object(nodes)) = tree.get("nodes") else {
        panic!("the dump lists its nodes");
    };
    nodes
        .iter()
        .map(|(key, node)| {
            let aria = node.get("aria");
            let role = aria
                .and_then(|aria| aria.get("role"))
                .and_then(Json::text)
                .unwrap_or_default()
                .to_owned();
            let label = aria
                .and_then(|aria| aria.get("label"))
                .and_then(Json::text)
                .map(str::to_owned);
            let element = node
                .get("element_id")
                .and_then(Json::text)
                .unwrap_or(key)
                .to_owned();
            (element, role, label)
        })
        .collect()
}

#[test]
fn every_button_and_switch_in_production_has_a_name() {
    let mut cx = open();
    let nodes = nodes(&mut cx);
    let pressable: Vec<_> = nodes
        .iter()
        .filter(|(_, role, _)| NAMED_ROLES.contains(&role.as_str()))
        .collect();
    assert!(pressable.len() > 20, "{} controls exposed", pressable.len());
    let unnamed: Vec<String> = pressable
        .iter()
        .filter(|(_, _, label)| label.as_deref().is_none_or(|label| label.trim().is_empty()))
        .map(|(element, role, _)| format!("{role} {element}"))
        .collect();
    assert!(unnamed.is_empty(), "unnamed: {unnamed:?}");
    // The icon-only controls of the source tree and the scene rail.
    let labels: Vec<&str> = pressable
        .iter()
        .filter_map(|(_, _, label)| label.as_deref())
        .collect();
    for wanted in [
        "Add everywhere",
        "Add on PC only",
        "Add on Mobile only",
        "Show Camera, on PC",
        "Lock Camera, on Mobile",
        "Lock Logo, on PC",
        "Collapse Brand, on Mobile",
        "Actions for Brand, on PC",
        "More scene actions",
    ] {
        assert!(labels.contains(&wanted), "{wanted} missing from {labels:?}");
    }
}

#[test]
fn the_eye_of_a_source_shows_its_name_as_a_tooltip() {
    let mut cx = open();
    let eye = cx
        .debug_bounds("source-eye-21")
        .expect("the eye of Camera is drawn");
    assert!(cx.debug_bounds("tooltip").is_none());
    cx.simulate_mouse_move(eye.center(), None, Modifiers::none());
    frames(&mut cx, 1);
    assert!(cx.debug_bounds("tooltip").is_none(), "not at once");
    cx.executor().advance_clock(motion::TOOLTIP_DELAY);
    cx.run_until_parked();
    frames(&mut cx, 1);
    let tip = cx.debug_bounds("tooltip").expect("the tooltip shows");
    assert!(tip.top() >= eye.bottom(), "{tip:?} under {eye:?}");
}

/// Walk every Tab stop of the window from the focus it has, and every
/// control of the tree, naming what fails in `place`.
fn screen_reader_problems(cx: &mut VisualTestContext, place: &str) -> Vec<String> {
    let walk = a11y_audit::walk_tab_stops(cx, place);
    println!("{place}: {} stops {:?}", walk.stops.len(), walk.stops);
    let mut problems = walk.problems;
    problems.extend(
        a11y_audit::tree(cx)
            .unnamed_controls()
            .into_iter()
            .map(|problem| format!("{place}: {problem}")),
    );
    problems
}

/// Production at 1440 x 900 over the sample scenes, two channels and
/// the default routing with a microphone, with a screen reader attached.
fn populated() -> VisualTestContext {
    let mut app = TestAppContext::single();
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = SceneService::new(repository).expect("the sample scenes load");
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::new(service);
    // The default routing with a microphone too: strips in the mixer.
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
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    frames(&mut cx, 30);
    cx
}

/// Click the element tagged `selector`.
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    frames(cx, 2);
}

#[test]
fn every_stop_of_production_with_scenes_and_channels_has_a_role_and_a_name() {
    let mut cx = populated();
    cx.update(Window::focus_next);
    frames(&mut cx, 1);
    let problems = screen_reader_problems(&mut cx, "Production");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_effects_editor_names_every_effect_it_offers_to_add() {
    let mut cx = populated();
    click(&mut cx, "mixer-effects-0");
    click(&mut cx, "effect-add");
    assert!(cx.debug_bounds("effect-kind-0").is_some(), "the kinds show");
    let problems: Vec<String> = a11y_audit::tree(&mut cx)
        .unnamed_controls()
        .into_iter()
        .map(|problem| format!("Effects editor: {problem}"))
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_stop_of_the_open_recordings_library_has_a_role_and_a_name() {
    let lister = FakeLister::with(vec![
        entry("Clip.mp4", LibraryState::Complete, Container::FMp4),
        entry("Now.mp4", LibraryState::Recording, Container::FMp4),
    ]);
    let media = MediaServices {
        library: Some(Arc::clone(&lister) as _),
        remux: Some(Arc::new(FakeRemux::default()) as _),
        files: Some(FakeFiles::over(&lister) as _),
        opener: Arc::new(FakeOpener::default()) as _,
        ..MediaServices::none()
    };
    let Opened { mut cx, .. } = media_fakes::open(media, None);
    cx.simulate_accessibility_activation();
    cx.simulate_keystrokes(LIBRARY.keys);
    media_fakes::frames(&mut cx, 3);
    cx.update(Window::focus_next);
    media_fakes::frames(&mut cx, 1);
    let problems = screen_reader_problems(&mut cx, "Recordings library");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
