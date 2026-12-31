//! The patchbay's context menus (TASK.md 6.1y, ADR-0169): what a right
//! click on a node, a group, a link or the background offers, and how
//! the menu is drawn and driven by the pointer and the keyboard.
//!
//! - **Node:** rename, mute or unmute its fader, group the selection,
//!   remove the selection, line up the selected boxes when there are two
//!   or more ([`arrange`](super::arrange)), and its colour (any node; an
//!   input or a processor may also have none, ADR-0182); on a sidechain
//!   input, the node whose compressor listens to it, and on a device
//!   output, the device it plays on (ADR-0323).
//! - **Group** (a collapsed box or a frame's title band): rename,
//!   collapse or expand, ungroup, and its colour.
//! - **Link:** its gain back to 0 dB, mute or unmute, read the source
//!   after its fader, before it or before its effects, duplicate
//!   it, remove; on every selected link.
//! - **Background:** add a node there, paste, fit the graph to the view.
//!
//! A right click on something not selected selects it alone first, so
//! the menu acts on what it shows. Shift+F10 or the Menu key opens the
//! menu of the selection (the background's when nothing is selected),
//! with its first available entry highlighted. Up and Down move through
//! the available entries, Home and End jump, Enter or Space runs one,
//! Escape or Tab closes the menu and gives the focus back to the graph.
//! Escape is bound in the menu's own key context ([`MENU_CONTEXT`]):
//! bindings are dispatched before key-down listeners and a deeper context
//! sorts first, so it closes the menu before Production's `CloseDrawer`
//! sees it.
//! Every entry is one undo step, sent through the routing service as the
//! keys are; a colour is the node's or the group's own, kept in the
//! routing document.

use gpui::{
    anchored, deferred, div, prelude::*, AnyElement, App, Context, KeyBinding, KeyDownEvent,
    MouseDownEvent, Pixels, ScrollHandle, Window,
};
use openrecord_domain::audio_routing::node_editor::{
    edit, snap_point, Hit, Item, Scene, Selection, Sink,
};
use openrecord_domain::audio_routing::{
    BusId, ConnectionId, GroupId, NodeRef, Point, ProcessorId, ProcessorKind, Rgb, RoutingCommand,
    RoutingDocument, TapPoint,
};

use super::super::label::{NO_COLOR, SWATCHES};
use super::arrange::{arranged_boxes, boxes_needed, Arrange, ARRANGEMENTS};
use super::playback::{device_lines, Playback};
use super::taps::{duplicate_line, tap_lines};
use super::{PatchbayView, HIT_SLOP};
use crate::components::{
    floating_room, menu_item, menu_panel, menu_section, menu_separator, MenuItemLook,
};
use crate::locale::{self, fill, say, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::px;

/// Room kept between a menu and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

/// Key context of the open menu.
pub(super) const MENU_CONTEXT: &str = "PatchbayMenu";

gpui::actions!(
    patchbay_menu,
    [
        /// Close the patchbay's context menu and give the focus back to
        /// the graph.
        CloseMenu,
    ]
);

/// Bind Escape in the menu's key context.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseMenu, Some(MENU_CONTEXT))]);
}

/// What a menu is about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum MenuTarget {
    /// A node's box.
    Node(NodeRef),
    /// A group: its collapsed box or its frame.
    Group(GroupId),
    /// The selected links, this one among them.
    Link(ConnectionId),
    /// The recording or a channel: its wires.
    Sink(Sink),
    /// The background, at a canvas point on the grid.
    Background(Point),
}

/// An open menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct OpenMenu {
    pub target: MenuTarget,
    /// Where it opens, in window coordinates.
    pub at: gpui::Point<Pixels>,
    /// The entry the pointer or the keyboard is on, counted among
    /// entries.
    pub highlighted: Option<usize>,
    /// Counts the menus opened, so a press outside an older one does not
    /// close a newer one.
    pub serial: u64,
}

/// What an entry does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Command {
    RenameNode(NodeRef),
    MuteNode(NodeRef, bool),
    Group,
    RemoveSelection,
    NodeColor(NodeRef, Rgb),
    ClearNodeColor(NodeRef),
    /// Make a sidechain input key this node, or nothing.
    Key(ProcessorId, Option<NodeRef>),
    /// Make a device output play on the device listed there, or nowhere.
    PlayOn(BusId, Option<usize>),
    /// Take the wire from a node into the recording or a channel away.
    Unwire(NodeRef, Sink),
    RenameGroup(GroupId),
    Collapse(GroupId),
    Ungroup(GroupId),
    GroupColor(GroupId, Rgb),
    ResetLinkGain,
    MuteLinks(bool),
    LinkTap(TapPoint),
    DuplicateLinks,
    Arrange(Arrange),
    AddNode(Point),
    Paste,
    Fit,
}

/// The keys of an entry, as the user reads them and as assistive
/// technology names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Keys {
    /// With Ctrl (Cmd on macOS).
    secondary: bool,
    shift: bool,
    /// The key as shown.
    key: &'static str,
    /// The key as `aria-keyshortcuts` names it.
    aria: &'static str,
}

impl Keys {
    const fn plain(key: &'static str, aria: &'static str) -> Self {
        Self {
            secondary: false,
            shift: false,
            key,
            aria,
        }
    }

    const fn secondary(key: &'static str, shift: bool) -> Self {
        Self {
            secondary: true,
            shift,
            key,
            aria: key,
        }
    }

    /// The keys as shown, such as `Ctrl+Shift+G`.
    pub(super) fn label(self) -> String {
        let mut label = String::new();
        if self.secondary {
            label.push_str(say(if cfg!(target_os = "macos") {
                Key::KeyNameCmd
            } else {
                Key::KeyNameCtrl
            }));
            label.push('+');
        }
        if self.shift {
            label.push_str(say(Key::KeyNameShift));
            label.push('+');
        }
        label.push_str(if self == REMOVE_KEYS {
            say(if cfg!(target_os = "macos") {
                Key::KeyNameDelete
            } else {
                Key::KeyNameDel
            })
        } else {
            self.key
        });
        label
    }

    /// The keys as `aria-keyshortcuts` names them, such as
    /// `Control+Shift+G`.
    fn aria(self) -> String {
        let mut aria = String::new();
        if self.secondary {
            aria.push_str(if cfg!(target_os = "macos") {
                "Meta+"
            } else {
                "Control+"
            });
        }
        if self.shift {
            aria.push_str("Shift+");
        }
        aria.push_str(self.aria);
        aria
    }
}

const RENAME_KEYS: Keys = Keys::plain("F2", "F2");
const MUTE_KEYS: Keys = Keys::plain("M", "M");
const GROUP_KEYS: Keys = Keys::secondary("G", false);
const UNGROUP_KEYS: Keys = Keys::secondary("G", true);
const COLLAPSE_KEYS: Keys = Keys::plain("C", "C");
const REMOVE_KEYS: Keys = Keys::plain("Delete", "Delete");
const UNITY_KEYS: Keys = Keys::plain("0", "0");
pub(super) const TAP_KEYS: Keys = Keys::plain("P", "P");
pub(super) const DUPLICATE_KEYS: Keys = Keys::secondary("D", false);
const ADD_KEYS: Keys = Keys {
    secondary: false,
    shift: true,
    key: "A",
    aria: "A",
};
const PASTE_KEYS: Keys = Keys::secondary("V", false);
const FIT_KEYS: Keys = Keys::plain("F", "F");

/// One entry.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entry {
    pub label: String,
    pub keys: Option<Keys>,
    /// A word where the keys go, such as "Current".
    pub hint: Option<&'static str>,
    /// Why it is unavailable.
    pub disabled: Option<String>,
    pub command: Command,
}

/// One line of a menu.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Line {
    Entry(Entry),
    Separator,
    Section(&'static str),
}

fn entry(label: impl Into<String>, keys: Option<Keys>, command: Command) -> Line {
    Line::Entry(Entry {
        label: label.into(),
        keys,
        hint: None,
        disabled: None,
        command,
    })
}

fn blocked(line: Line, reason: Option<String>) -> Line {
    match line {
        Line::Entry(entry) => Line::Entry(Entry {
            disabled: reason,
            ..entry
        }),
        other => other,
    }
}

/// `one` in `language`, or `many` with the count when it acts on
/// several.
fn counted(one: Key, many: Key, count: usize, language: Language) -> String {
    if count > 1 {
        fill(many, language, &[("count", &count.to_string())])
    } else {
        text(one, language).to_owned()
    }
}

/// The colour entries of a node or a group whose colour is `current`.
fn swatches(current: Rgb, command: impl Fn(Rgb) -> Command, language: Language) -> Vec<Line> {
    swatch_lines(Some(current), command, language)
}

/// The colour entries over `current`, which is `None` for no colour.
fn swatch_lines(
    current: Option<Rgb>,
    command: impl Fn(Rgb) -> Command,
    language: Language,
) -> Vec<Line> {
    let mut lines = vec![
        Line::Separator,
        Line::Section(text(Key::ColourSection, language)),
    ];
    lines.extend(SWATCHES.iter().map(|(name, color)| {
        Line::Entry(Entry {
            label: text(*name, language).to_owned(),
            keys: None,
            hint: (Some(*color) == current).then_some(text(Key::PatchCurrent, language)),
            disabled: None,
            command: command(*color),
        })
    }));
    lines
}

/// The lines of the menu of `target`, over `document` drawn as `scene`
/// with `selection` selected; `can_paste` when something was copied, and
/// `playback` the devices a device output can play on.
/// They are said in `language`.
pub(super) fn lines(
    document: &RoutingDocument,
    scene: &Scene,
    selection: &Selection,
    target: MenuTarget,
    can_paste: bool,
    playback: &Playback,
    language: Language,
) -> Vec<Line> {
    let said = |key| text(key, language);
    match target {
        MenuTarget::Node(node) => node_lines(document, scene, selection, node, playback, language),
        MenuTarget::Group(group) => group_lines(document, group, language),
        MenuTarget::Link(link) => link_lines(document, selection, link, language),
        MenuTarget::Sink(sink) => {
            let wires = scene.wires().iter().filter(|wire| wire.to == sink);
            let wires: Vec<NodeRef> = wires.map(|wire| wire.from).collect();
            super::sinks::menu_lines(document, sink, &wires, language)
        }
        MenuTarget::Background(at) => vec![
            entry(
                said(Key::PatchAddNode),
                Some(ADD_KEYS),
                Command::AddNode(at),
            ),
            blocked(
                entry(said(Key::PatchPaste), Some(PASTE_KEYS), Command::Paste),
                (!can_paste).then(|| said(Key::PatchNothingCopied).to_owned()),
            ),
            blocked(
                entry(said(Key::PatchFit), Some(FIT_KEYS), Command::Fit),
                scene
                    .bounds()
                    .is_none()
                    .then(|| said(Key::PatchNothingToFit).to_owned()),
            ),
        ],
    }
}

fn node_lines(
    document: &RoutingDocument,
    scene: &Scene,
    selection: &Selection,
    node: NodeRef,
    playback: &Playback,
    language: Language,
) -> Vec<Line> {
    let said = |key| text(key, language);
    let nodes = selection.nodes(scene).len().max(1);
    let mute = match document.strip(node) {
        Some(strip) => entry(
            said(if strip.muted {
                Key::PatchUnmute
            } else {
                Key::SimpleMute
            }),
            None,
            Command::MuteNode(node, !strip.muted),
        ),
        None => blocked(
            entry(said(Key::SimpleMute), None, Command::MuteNode(node, true)),
            Some(said(Key::PatchNoFader).to_owned()),
        ),
    };
    let mut lines = vec![
        entry(
            said(Key::LabelRename),
            Some(RENAME_KEYS),
            Command::RenameNode(node),
        ),
        mute,
        entry(
            counted(Key::PatchGroup, Key::PatchGroupNodes, nodes, language),
            Some(GROUP_KEYS),
            Command::Group,
        ),
        Line::Separator,
        entry(
            counted(Key::PatchRemove, Key::PatchRemoveNodes, nodes, language),
            Some(REMOVE_KEYS),
            Command::RemoveSelection,
        ),
    ];
    lines.extend(sidechain_lines(document, node, language));
    lines.extend(device_lines(document, node, playback, language));
    lines.extend(arrange_lines(scene, selection, language));
    let current = document.color(node);
    lines.extend(swatch_lines(
        current,
        |c| Command::NodeColor(node, c),
        language,
    ));
    // An input or a processor may go back to no colour of its own; a bus
    // or a track always keeps one (ADR-0182).
    if matches!(node, NodeRef::Input(_) | NodeRef::Processor(_)) {
        lines.push(Line::Entry(Entry {
            label: said(NO_COLOR).to_owned(),
            keys: None,
            hint: current.is_none().then_some(said(Key::PatchCurrent)),
            disabled: None,
            command: Command::ClearNodeColor(node),
        }));
    }
    lines
}

/// The nodes a sidechain input can key, the one it keys marked; none for
/// any other node.
fn sidechain_lines(document: &RoutingDocument, node: NodeRef, language: Language) -> Vec<Line> {
    let NodeRef::Processor(id) = node else {
        return Vec::new();
    };
    let Some(ProcessorKind::Sidechain { target }) = document.processor(id).map(|p| &p.kind) else {
        return Vec::new();
    };
    let said = |key| text(key, language);
    let mut lines = vec![Line::Separator, Line::Section(said(Key::PatchKeySection))];
    let targets = edit::sidechain_targets(document, id);
    if targets.is_empty() && target.is_none() {
        lines.push(blocked(
            entry(said(Key::PatchKeyNothing), None, Command::Key(id, None)),
            Some(said(Key::PatchKeyNoCompressor).to_owned()),
        ));
        return lines;
    }
    let choices = std::iter::once(None).chain(targets.into_iter().map(Some));
    lines.extend(choices.map(|choice| {
        let label = choice
            .and_then(|node| document.name_of(node))
            .unwrap_or_else(|| said(Key::PatchKeyNothing));
        Line::Entry(Entry {
            label: label.to_owned(),
            keys: None,
            hint: (choice == *target).then_some(said(Key::PatchCurrent)),
            disabled: None,
            command: Command::Key(id, choice),
        })
    }));
    lines
}

/// The Arrange entries when two boxes or more are selected; none
/// otherwise. Distributing takes three.
fn arrange_lines(scene: &Scene, selection: &Selection, language: Language) -> Vec<Line> {
    let boxes = arranged_boxes(scene, selection).len();
    if boxes < 2 {
        return Vec::new();
    }
    let mut lines = vec![
        Line::Separator,
        Line::Section(text(Key::PatchArrange, language)),
    ];
    lines.extend(ARRANGEMENTS.iter().map(|(arrange, label)| {
        let needed = boxes_needed(*arrange);
        blocked(
            entry(text(*label, language), None, Command::Arrange(*arrange)),
            (boxes < needed).then(|| {
                fill(
                    Key::PatchSelectBoxes,
                    language,
                    &[("count", &needed.to_string())],
                )
            }),
        )
    }));
    lines
}

fn group_lines(document: &RoutingDocument, group: GroupId, language: Language) -> Vec<Line> {
    let Some(found) = document.editor.groups.iter().find(|g| g.id == group) else {
        return Vec::new();
    };
    let said = |key| text(key, language);
    let mut lines = vec![
        entry(
            said(Key::LabelRename),
            Some(RENAME_KEYS),
            Command::RenameGroup(group),
        ),
        entry(
            said(if found.collapsed {
                Key::PatchExpand
            } else {
                Key::PatchCollapse
            }),
            Some(COLLAPSE_KEYS),
            Command::Collapse(group),
        ),
        entry(
            said(Key::PatchUngroup),
            Some(UNGROUP_KEYS),
            Command::Ungroup(group),
        ),
    ];
    lines.extend(swatches(
        found.color,
        |c| Command::GroupColor(group, c),
        language,
    ));
    lines
}

fn link_lines(
    document: &RoutingDocument,
    selection: &Selection,
    link: ConnectionId,
    language: Language,
) -> Vec<Line> {
    let said = |key| text(key, language);
    let links: Vec<ConnectionId> = if selection.has_link(link) {
        selection.links().iter().copied().collect()
    } else {
        vec![link]
    };
    let muted = document.connection(link).is_some_and(|c| c.muted);
    let at_unity = links
        .iter()
        .filter_map(|id| document.connection(*id))
        .all(|c| c.gain.to_bits() == 1.0_f32.to_bits());
    let (mute_one, mute_many) = if muted {
        (Key::PatchUnmute, Key::PatchUnmuteLinks)
    } else {
        (Key::SimpleMute, Key::PatchMuteLinks)
    };
    let mut menu = vec![
        blocked(
            entry(
                said(Key::PatchResetGain),
                Some(UNITY_KEYS),
                Command::ResetLinkGain,
            ),
            at_unity.then(|| said(Key::PatchAtUnity).to_owned()),
        ),
        entry(
            counted(mute_one, mute_many, links.len(), language),
            Some(MUTE_KEYS),
            Command::MuteLinks(!muted),
        ),
    ];
    menu.extend(tap_lines(document, &links, language));
    menu.push(duplicate_line(document, &links, language));
    menu.push(Line::Separator);
    menu.push(entry(
        counted(
            Key::PatchRemove,
            Key::PatchRemoveLinks,
            links.len(),
            language,
        ),
        Some(REMOVE_KEYS),
        Command::RemoveSelection,
    ));
    menu
}

/// The line of entry `index`, counting the separators and the titles: its
/// place among what the menu scrolls.
fn line_of(lines: &[Line], index: usize) -> Option<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| matches!(line, Line::Entry(_)))
        .map(|(place, _)| place)
        .nth(index)
}

/// The entry at `index`, counted among entries.
pub(super) fn entry_at(lines: &[Line], index: usize) -> Option<&Entry> {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Entry(entry) => Some(entry),
            _ => None,
        })
        .nth(index)
}

/// The indices of the available entries.
fn available(lines: &[Line]) -> Vec<usize> {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Entry(entry) => Some(entry.disabled.is_none()),
            _ => None,
        })
        .enumerate()
        .filter_map(|(index, available)| available.then_some(index))
        .collect()
}

/// The entry `key` (up, down, home or end) moves the highlight to from
/// `from`, over the available entries.
pub(super) fn highlight_step(lines: &[Line], from: Option<usize>, key: &str) -> Option<usize> {
    let available = available(lines);
    let (first, last) = (available.first().copied(), available.last().copied());
    match (key, from) {
        ("home", _) | ("down", None) => first,
        ("end", _) | ("up", None) => last,
        ("down", Some(at)) => available.iter().copied().find(|i| *i > at).or(first),
        ("up", Some(at)) => available.iter().rev().copied().find(|i| *i < at).or(last),
        _ => from,
    }
}

impl PatchbayView {
    /// The menu open, if one is.
    #[cfg(test)]
    pub(super) fn open_menu(&self) -> Option<OpenMenu> {
        self.menu
    }

    /// Whether a menu is open.
    #[cfg(test)]
    pub(crate) fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    /// The focus of the open menu.
    #[cfg(test)]
    pub(crate) fn menu_focus_handle(&self) -> gpui::FocusHandle {
        self.menu_focus.clone()
    }

    /// The lines of the open menu.
    pub(super) fn menu_lines(&self) -> Vec<Line> {
        self.menu.map_or_else(Vec::new, |open| {
            lines(
                &self.document,
                &self.scene,
                &self.selection,
                open.target,
                !self.clipboard.is_empty(),
                &self.playback,
                locale::current(),
            )
        })
    }

    /// Open the menu of `target` at `at` (window coordinates), with the
    /// focus in it.
    fn open_menu_at(
        &mut self,
        target: MenuTarget,
        at: gpui::Point<Pixels>,
        from_keys: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.read_playback(target, cx);
        self.menus += 1;
        self.menu_scroll = ScrollHandle::new();
        self.menu = Some(OpenMenu {
            target,
            at,
            highlighted: None,
            serial: self.menus,
        });
        if from_keys {
            let lines = self.menu_lines();
            if let Some(open) = self.menu.as_mut() {
                open.highlighted = highlight_step(&lines, None, "home");
            }
        }
        self.pending_focus = Some(self.menu_focus.clone());
        cx.notify();
    }

    /// A right click: the menu of what is under the pointer, selected
    /// alone first unless it already is.
    pub(super) fn right_down(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.loaded || self.prompt.is_some() {
            return;
        }
        let local = self.local(event.position);
        if self.in_minimap(local) {
            return;
        }
        self.cancel_gesture();
        let at = self.canvas_at(event.position);
        let hit = self.scene.hit(at, self.camera().canvas_length(HIT_SLOP));
        let target = match hit {
            Some(Hit::Node(item) | Hit::Port { item, .. }) => {
                if !self.selection.has_item(item) {
                    self.selection.set([item], []);
                }
                match item {
                    Item::Node(node) => MenuTarget::Node(node),
                    Item::Group(group) => MenuTarget::Group(group),
                    Item::Sink(sink) => MenuTarget::Sink(sink),
                }
            }
            Some(Hit::Wire { to, .. }) => {
                self.selection.set([Item::Sink(to)], []);
                MenuTarget::Sink(to)
            }
            Some(Hit::Link(link)) => {
                if !self.selection.has_link(link) {
                    self.selection.set([], [link]);
                }
                MenuTarget::Link(link)
            }
            Some(Hit::Frame(group)) => {
                self.selection.click(&self.scene, hit, false);
                MenuTarget::Group(group)
            }
            None => MenuTarget::Background(snap_point(at)),
        };
        cx.stop_propagation();
        self.open_menu_at(target, event.position, false, cx);
    }

    /// Shift+F10 or the Menu key: the menu of the selection, at its first
    /// box, or of the background at the centre of the view.
    pub(super) fn open_menu_from_keys(&mut self, cx: &mut Context<'_, Self>) {
        let camera = self.camera();
        let first_item = self.selection.items().iter().next().copied();
        let first_link = self.selection.links().iter().next().copied();
        let (target, local) = match (first_item, first_link) {
            (Some(item), _) => {
                let target = match item {
                    Item::Node(node) => MenuTarget::Node(node),
                    Item::Group(group) => MenuTarget::Group(group),
                    Item::Sink(sink) => MenuTarget::Sink(sink),
                };
                let corner = self.scene.node(item).map(|n| n.rect.center());
                (target, corner.map(|p| camera.to_screen(p)))
            }
            (None, Some(link)) => (MenuTarget::Link(link), None),
            (None, None) => (MenuTarget::Background(self.centre()), None),
        };
        let local = local.unwrap_or_else(|| {
            openrecord_domain::audio_routing::node_editor::geometry::point(
                camera.view.width * 0.5,
                camera.view.height * 0.5,
            )
        });
        let origin = self
            .bounds
            .get()
            .map_or(gpui::Point::default(), |b| b.origin);
        let at = gpui::point(origin.x + gpui::px(local.x), origin.y + gpui::px(local.y));
        self.open_menu_at(target, at, true, cx);
    }

    /// Close the menu; give the focus back to the graph when `refocus`.
    pub(super) fn close_menu(&mut self, refocus: bool, cx: &mut Context<'_, Self>) {
        if self.menu.take().is_some() {
            if refocus {
                self.pending_focus = Some(self.focus.clone());
            }
            cx.notify();
        }
    }

    /// Close the menu if what it is about is gone from the routing.
    pub(super) fn retain_menu(&mut self) {
        let Some(open) = self.menu else {
            return;
        };
        let alive = match open.target {
            MenuTarget::Node(node) => self.document.contains(node),
            MenuTarget::Group(group) => self.document.editor.groups.iter().any(|g| g.id == group),
            MenuTarget::Link(link) => self.document.connection(link).is_some(),
            MenuTarget::Sink(sink) => self.scene.node(Item::Sink(sink)).is_some(),
            MenuTarget::Background(_) => true,
        };
        if !alive {
            self.menu = None;
            self.pending_focus = Some(self.focus.clone());
        }
    }

    /// Run `command` from the menu, which closes first.
    pub(super) fn run_menu_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_menu(true, cx);
        match command {
            Command::RenameNode(node) => self.open_rename_node(node, window, cx),
            Command::MuteNode(node, muted) => self.request_edit(
                move |draft| {
                    edit::node_mute_command(draft, node, muted)
                        .map(Some)
                        .map_err(|e| e.to_string())
                },
                false,
                cx,
            ),
            Command::Group => self.group(cx),
            Command::RemoveSelection => self.delete_selection(cx),
            Command::NodeColor(node, color) => self.request_edit(
                move |draft| {
                    edit::node_color_command(draft, node, color)
                        .map(Some)
                        .map_err(|e| e.to_string())
                },
                false,
                cx,
            ),
            Command::ClearNodeColor(node) => self.request_edit(
                move |draft| {
                    edit::clear_node_color_command(draft, node)
                        .map(Some)
                        .map_err(|e| e.to_string())
                },
                false,
                cx,
            ),
            Command::Key(sidechain, target) => self.request_edit(
                move |draft| {
                    edit::sidechain_command(draft, sidechain, target)
                        .map(Some)
                        .map_err(|e| e.to_string())
                },
                false,
                cx,
            ),
            Command::PlayOn(bus, choice) => self.play_on(bus, choice, cx),
            Command::Unwire(from, sink) => self.unwire(from, sink, cx),
            Command::RenameGroup(group) => self.open_rename_group(group, window, cx),
            Command::Collapse(group) => self.toggle_collapse(vec![group], cx),
            Command::Ungroup(group) => self.change_groups(vec![group], edit::ungroup_command, cx),
            Command::GroupColor(group, color) => self.change_groups(
                vec![group],
                move |draft, group| edit::group_color_command(draft, group, color),
                cx,
            ),
            Command::ResetLinkGain => self.step_link_gain(None, cx),
            Command::MuteLinks(muted) => self.set_links_muted(muted, cx),
            Command::LinkTap(tap) => self.set_links_tap(tap, cx),
            Command::DuplicateLinks => self.duplicate_links(cx),
            Command::Arrange(arrange) => self.arrange(arrange, cx),
            Command::AddNode(at) => self.open_add(at, window, cx),
            Command::Paste => self.paste(cx),
            Command::Fit => self.fit(cx),
        }
    }

    /// Mute or unmute every selected link, as one undo step.
    fn set_links_muted(&mut self, muted: bool, cx: &mut Context<'_, Self>) {
        let links: Vec<_> = self.selection.links().iter().copied().collect();
        self.request_edit(
            move |draft| {
                let mut commands = Vec::new();
                for id in links {
                    if draft.connection(id).is_some_and(|c| c.muted != muted) {
                        commands.push(
                            edit::link_mute_command(draft, id, muted).map_err(|e| e.to_string())?,
                        );
                    }
                }
                Ok((!commands.is_empty()).then_some(RoutingCommand::Batch(commands)))
            },
            false,
            cx,
        );
    }

    fn hover_menu_entry(&mut self, index: usize, hovering: bool, cx: &mut Context<'_, Self>) {
        let Some(open) = self.menu.as_mut() else {
            return;
        };
        let next = if hovering {
            Some(index)
        } else if open.highlighted == Some(index) {
            None
        } else {
            return;
        };
        if open.highlighted != next {
            open.highlighted = next;
            cx.notify();
        }
    }

    fn menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(open) = self.menu else {
            return;
        };
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() && keystroke.key != "tab" {
            return;
        }
        let lines = self.menu_lines();
        match keystroke.key.as_str() {
            "up" | "down" | "home" | "end" => {
                let next = highlight_step(&lines, open.highlighted, &keystroke.key);
                if let Some(line) = next.and_then(|index| line_of(&lines, index)) {
                    self.menu_scroll.scroll_to_item(line);
                }
                if let Some(open) = self.menu.as_mut() {
                    if next.is_some() && open.highlighted != next {
                        open.highlighted = next;
                        cx.notify();
                    }
                }
            }
            "enter" | "space" => {
                let command = open
                    .highlighted
                    .and_then(|index| entry_at(&lines, index))
                    .filter(|entry| entry.disabled.is_none())
                    .map(|entry| entry.command);
                if let Some(command) = command {
                    self.run_menu_command(command, window, cx);
                }
            }
            "escape" | "tab" => self.close_menu(true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The open menu, floated over the window at where it opened.
    pub(super) fn render_menu(
        &self,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let open = self.menu?;
        let label = text(
            match open.target {
                MenuTarget::Node(_) => Key::PatchNodeActions,
                MenuTarget::Group(_) => Key::PatchGroupActions,
                MenuTarget::Link(_) => Key::PatchLinkActions,
                MenuTarget::Sink(_) => Key::PatchSinkActions,
                MenuTarget::Background(_) => Key::PatchActions,
            },
            locale::language(cx),
        );
        let serial = open.serial;
        let mut panel = menu_panel("patchbay-menu", label, palette)
            .debug_selector(|| "patchbay-menu".to_owned())
            .max_h(floating_room(window, WINDOW_MARGIN).height)
            .overflow_y_scroll()
            .track_scroll(&self.menu_scroll)
            .track_focus(&self.menu_focus)
            .key_context(MENU_CONTEXT)
            .on_action(cx.listener(|view, _: &CloseMenu, _, cx| view.close_menu(true, cx)))
            .on_key_down(cx.listener(Self::menu_key))
            .on_mouse_down_out(cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                if view.menu.is_some_and(|open| open.serial == serial) {
                    view.close_menu(false, cx);
                }
            }));
        let mut index = 0;
        for line in self.menu_lines() {
            panel = match line {
                Line::Entry(entry) => {
                    let look = MenuItemLook {
                        label: entry.label.clone().into(),
                        shortcut: entry
                            .keys
                            .map(|keys| keys.label().into())
                            .or_else(|| entry.hint.map(Into::into)),
                        disabled: entry.disabled.clone().map(Into::into),
                        highlighted: open.highlighted == Some(index),
                    };
                    let selector = format!("patchbay-menu-item-{index}");
                    let mut item = menu_item(("patchbay-menu-item", index), &look, palette)
                        .debug_selector(move || selector.clone());
                    if let Some(keys) = entry.keys {
                        item = item.aria_keyshortcuts(keys.aria());
                    }
                    if entry.disabled.is_none() {
                        let command = entry.command;
                        let hovered = index;
                        item = item
                            .on_hover(cx.listener(move |view, hovering: &bool, _, cx| {
                                view.hover_menu_entry(hovered, *hovering, cx);
                            }))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.run_menu_command(command, window, cx);
                            }));
                    }
                    index += 1;
                    panel.child(item)
                }
                Line::Separator => panel.child(menu_separator(palette)),
                Line::Section(title) => panel.child(menu_section(title, palette)),
            };
        }
        Some(
            deferred(
                anchored()
                    .position(open.at)
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(div().child(panel)),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
