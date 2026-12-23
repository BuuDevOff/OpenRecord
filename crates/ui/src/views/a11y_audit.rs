//! Test support: what a screen reader is told about a headless window.
//!
//! GPUI keeps the last accessibility tree it sent and dumps it as JSON
//! (`Window::debug_a11y_tree_json`). This module reads that dump and
//! audits it the way a screen reader user meets a view, by walking its
//! Tab stops: every stop must be a node of the tree, with a role a
//! control has, a name, and the value its role announces (a slider's
//! number, a switch's state). A stop with no node at all is the worst
//! case: the screen reader falls back to reading the window's title.

use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, VisualTestContext, Window};

/// More Tab presses than any view has stops.
const MOST_STOPS: usize = 400;

/// Roles a keyboard stop can take: controls and the composite widgets
/// (lists, trees, grids, tab bars) that keep the focus and move a
/// cursor inside, and the parts of a grid that can be pressed.
const CONTROL_ROLES: [&str; 33] = [
    "Button",
    "DefaultButton",
    "Link",
    "CheckBox",
    "Switch",
    "RadioButton",
    "RadioGroup",
    "Tab",
    "TabList",
    "Slider",
    "SpinButton",
    "Splitter",
    "List",
    "ListItem",
    "ListBox",
    "ListBoxOption",
    "Tree",
    "TreeItem",
    "Grid",
    "GridCell",
    "ColumnHeader",
    "RowHeader",
    "Menu",
    "MenuItem",
    "MenuItemCheckBox",
    "MenuItemRadio",
    "TextInput",
    "PasswordInput",
    "SearchInput",
    "MultilineTextInput",
    "ComboBox",
    "EditableComboBox",
    "Dialog",
];

/// Roles whose value a screen reader reads out after the name.
const NUMERIC_ROLES: [&str; 3] = ["Slider", "SpinButton", "Splitter"];

/// Roles that announce whether they are on.
const TOGGLED_ROLES: [&str; 2] = ["Switch", "CheckBox"];

/// A JSON value, enough to read GPUI's accessibility tree dump.
#[derive(Debug)]
enum Json {
    Null,
    Bool,
    Number,
    Text(String),
    List(Vec<Json>),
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

    fn texts(&self) -> Vec<String> {
        match self {
            Self::List(items) => items
                .iter()
                .filter_map(Json::text)
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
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
                let mut items = Vec::new();
                self.skip_space();
                if self.rest.next_if_eq(&']').is_some() {
                    return Json::List(items);
                }
                loop {
                    items.push(self.value());
                    self.skip_space();
                    match self.rest.next() {
                        Some(',') => {}
                        Some(']') => return Json::List(items),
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

/// One node of the accessibility tree.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    /// The short key of the dump.
    key: String,
    /// The GPUI element id that made it (debug builds).
    pub element: String,
    /// Where in the source the element was built (debug builds).
    pub source: String,
    /// AccessKit's role, as its Debug name ("Button").
    pub role: String,
    /// The name a screen reader reads.
    pub label: Option<String>,
    /// The text value (a slider's readout, a text field's text).
    pub value: Option<String>,
    /// What a screen reader adds after the name.
    pub description: Option<String>,
    /// The keys it names (`aria-keyshortcuts`).
    pub shortcut: Option<String>,
    /// Whether it carries a number (sliders).
    pub numeric: bool,
    /// Whether it says whether it is on (switches).
    pub toggled: bool,
    /// The actions it answers ("Click", "Focus").
    pub actions: Vec<String>,
}

impl Node {
    /// The name, trimmed, if it says anything.
    pub(crate) fn name(&self) -> Option<&str> {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
    }

    /// How a failure points at this node.
    fn describe(&self) -> String {
        format!(
            "{} {:?} ({} at {})",
            self.role,
            self.name().unwrap_or(""),
            self.element,
            self.source
        )
    }

    /// What is wrong with this node as a control the user reaches: a
    /// role that is not a control's, no name, or no value its role
    /// announces.
    fn control_problem(&self) -> Option<String> {
        if !CONTROL_ROLES.contains(&self.role.as_str()) {
            return Some(format!("not a control's role: {}", self.describe()));
        }
        if self.name().is_none() {
            return Some(format!("no name: {}", self.describe()));
        }
        if NUMERIC_ROLES.contains(&self.role.as_str()) && !self.numeric {
            return Some(format!("no value: {}", self.describe()));
        }
        if TOGGLED_ROLES.contains(&self.role.as_str()) && !self.toggled {
            return Some(format!("no on or off state: {}", self.describe()));
        }
        None
    }
}

/// The last frame's accessibility tree.
#[derive(Debug)]
pub(crate) struct Tree {
    pub nodes: Vec<Node>,
    /// The key of the node holding the keyboard focus, when the focused
    /// element has one.
    focus: Option<String>,
    /// The key of the node a composite widget reports as focused inside
    /// it (its cursor), if any.
    active: Option<String>,
}

/// Roles a press alone uses, outside the lists, trees and menus whose
/// own keys reach what they hold.
const PRESSED_ROLES: [&str; 4] = ["Button", "Switch", "CheckBox", "Link"];

impl Walk {
    /// Every button and switch of `tree` a press uses and this walk never
    /// reached: the keyboard cannot use it.
    pub(crate) fn unreached(&self, tree: &Tree) -> Vec<String> {
        tree.nodes
            .iter()
            .filter(|node| {
                PRESSED_ROLES.contains(&node.role.as_str())
                    && node.actions.iter().any(|action| action == "Click")
                    && !self.keys.contains(&node.key)
            })
            .map(Node::describe)
            .collect()
    }
}

impl Tree {
    /// The node of the focused element; `None` when the focused element
    /// has no node (or nothing has the focus).
    pub(crate) fn focused(&self) -> Option<&Node> {
        let key = self.focus.as_deref()?;
        self.nodes.iter().find(|node| node.key == key)
    }

    /// The node a focused composite widget reports as the one a screen
    /// reader reads (a tab bar's cursor, a segmented control's choice).
    pub(crate) fn active_descendant(&self) -> Option<&Node> {
        let key = self.active.as_deref()?;
        self.nodes.iter().find(|node| node.key == key)
    }

    /// Every control of the tree, and every node a screen reader user
    /// can press or focus, that lacks a name, a control's role or the
    /// value its role announces. A control drawn inside a row that does
    /// the pressing is held to it too: the screen reader still reads it.
    pub(crate) fn unnamed_controls(&self) -> Vec<String> {
        self.nodes
            .iter()
            .filter(|node| {
                CONTROL_ROLES.contains(&node.role.as_str())
                    || node
                        .actions
                        .iter()
                        .any(|action| action == "Click" || action == "Focus")
            })
            .filter_map(Node::control_problem)
            .collect()
    }
}

/// Read the accessibility tree of the window's last frame.
pub(crate) fn tree(cx: &mut VisualTestContext) -> Tree {
    let dump = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is attached");
    let root = Reader {
        rest: dump.chars().peekable(),
    }
    .value();
    let Some(Json::Object(entries)) = root.get("nodes") else {
        panic!("the dump lists its nodes");
    };
    let nodes = entries
        .iter()
        .map(|(key, node)| {
            let aria = node.get("aria");
            let field = |name: &str| {
                aria.and_then(|aria| aria.get(name))
                    .and_then(Json::text)
                    .map(str::to_owned)
            };
            let has = |name: &str| aria.and_then(|aria| aria.get(name)).is_some();
            Node {
                key: key.clone(),
                element: node
                    .get("element_id")
                    .and_then(Json::text)
                    .unwrap_or_default()
                    .to_owned(),
                source: node
                    .get("source_location")
                    .and_then(Json::text)
                    .unwrap_or_default()
                    .to_owned(),
                role: field("role").unwrap_or_default(),
                label: field("label"),
                value: field("value"),
                description: field("description"),
                shortcut: field("keyboard_shortcut"),
                numeric: has("numeric_value"),
                toggled: has("toggled"),
                actions: aria
                    .and_then(|aria| aria.get("on_action"))
                    .map_or_else(Vec::new, Json::texts),
            }
        })
        .collect();
    let key = |name: &str| root.get(name).and_then(Json::text).map(str::to_owned);
    Tree {
        nodes,
        focus: key("gpui_focus"),
        active: key("active_descendant_focus"),
    }
}

/// Draw one frame.
pub(crate) fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Press and release `key`, then draw two frames.
pub(crate) fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
    frame(cx);
}

/// What a walk of the Tab stops found.
#[derive(Debug, Default)]
pub(crate) struct Walk {
    /// The name of every stop, in Tab order, the start first (`?` for a
    /// stop with no node).
    pub stops: Vec<String>,
    /// The key of every stop that has a node.
    keys: Vec<String>,
    /// Every stop a screen reader cannot read in full.
    pub problems: Vec<String>,
}

/// Walk the Tab stops of the window from the focus it has, around to it
/// again, and check each one as a screen reader meets it. `place` names
/// the view in the failures.
pub(crate) fn walk_tab_stops(cx: &mut VisualTestContext, place: &str) -> Walk {
    let start = cx
        .update(|window, cx| window.focused(cx))
        .unwrap_or_else(|| panic!("{place}: a stop has the focus"));
    let mut walk = Walk::default();
    let mut seen = Vec::new();
    let mut handle = start.clone();
    for _ in 0..MOST_STOPS {
        let tree = tree(cx);
        if let Some(node) = tree.focused() {
            walk.stops.push(node.name().unwrap_or("").to_owned());
            walk.keys.push(node.key.clone());
            if let Some(problem) = node.control_problem() {
                walk.problems.push(format!("{place}: {problem}"));
            }
        } else {
            let after = walk.stops.last().cloned().unwrap_or_default();
            // Where the focus ring is drawn, when the stop draws one.
            let ring = cx
                .debug_bounds("focus-ring")
                .map_or_else(String::new, |ring| format!(" at {:?}", ring.origin));
            walk.stops.push("?".to_owned());
            walk.problems.push(format!(
                "{place}: stop {} (after {after:?}){ring} has no accessibility node",
                walk.stops.len()
            ));
        }
        seen.push(handle);
        press(cx, "tab");
        handle = cx
            .update(|window, cx| window.focused(cx))
            .unwrap_or_else(|| panic!("{place}: Tab keeps the focus in the window"));
        if handle == start || seen.contains(&handle) {
            return walk;
        }
    }
    panic!("{place}: Tab did not come back to its start in {MOST_STOPS} presses");
}
