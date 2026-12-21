//! Production in a headless window (ADR-0040) with the sample scenes:
//! every button and switch it exposes to screen readers has a name, and
//! the icon-only controls of the source tree show a tooltip saying it.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;

use super::demo;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::tokens::motion;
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
        "Show Camera",
        "Lock Camera",
        "Lock Logo",
        "Collapse Brand",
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
