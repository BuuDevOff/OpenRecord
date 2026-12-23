//! The name and colour of a mixer strip (ADR-0182): the strip's name is
//! a button that opens a menu to rename the strip or give it a colour.
//!
//! - A click, Enter or Space on the name opens the menu: Rename… (F2),
//!   then the seven colours of the patchbay's menu (ADR-0169), the one in
//!   use marked; an input's strip also offers No colour, the neutral
//!   colour of an input. The arrow keys, Home and End move the highlight,
//!   Enter or Space chooses, Escape or Tab closes the menu and gives the
//!   focus back to the name.
//! - F2 or a double click on the name, or Rename… in the menu, puts a
//!   field in its place with the name selected. Enter renames the node
//!   (a track's name is the name the next recording gives that track),
//!   Escape leaves the name as it was; a name the routing would refuse
//!   keeps the field open, with the reason.
//!
//! Every change goes to the routing service as one undo step, in order
//! and one at a time, on the background executor; the strips are read
//! again once the last one is through.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, Anchor, Bounds, ClickEvent, Context, Div,
    Entity, FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent, MouseDownEvent, Pixels, Role,
    ScrollHandle, Subscription, Toggled, Window,
};
use openrecord_domain::audio_routing::defaults::{MASTER_COLOR, TRACK_COLORS};
use openrecord_domain::audio_routing::limits::{is_valid_name, MAX_NAME_CHARS};
use openrecord_domain::audio_routing::node_editor::edit::{
    clear_node_color_command, node_color_command, rename_node_command,
};
use openrecord_domain::audio_routing::{NodeRef, Rgb, RoutingCommand, RoutingDocument};

use super::draw::{keep_focus, reachable};
use super::panel::MixerPanel;
use super::rows::StripRow;
use crate::components::{
    floating_room, ghost_button, menu_item, menu_panel, menu_section, menu_separator, FieldState,
    MenuItemLook, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, spacing};

/// The colours a node or a group can take, by name: the default track
/// colours and the Master bus's. The patchbay's menus offer the same.
pub(super) const SWATCHES: [(Key, Rgb); 7] = [
    (Key::ColourBlue, TRACK_COLORS[0]),
    (Key::ColourGreen, TRACK_COLORS[1]),
    (Key::ColourAmber, TRACK_COLORS[2]),
    (Key::ColourRed, TRACK_COLORS[3]),
    (Key::ColourViolet, TRACK_COLORS[4]),
    (Key::ColourCyan, TRACK_COLORS[5]),
    (Key::ColourSilver, MASTER_COLOR),
];

/// The entry that leaves an input or a processor without a colour of its
/// own.
pub(super) const NO_COLOR: Key = Key::ColourNone;

/// What a refused name says.
pub(super) const BAD_LABEL: Key = Key::LabelBadName;

/// Whether `error` is what a refused name says, in any language.
fn is_bad_label(error: Option<&str>) -> bool {
    error.is_some_and(|error| {
        Language::ALL
            .iter()
            .any(|language| error == text(BAD_LABEL, *language))
    })
}

/// Bytes the field keeps: more than a valid name, so a paste that is too
/// long is refused with the reason rather than cut to a valid one.
const FIELD_BYTES: usize = MAX_NAME_CHARS * 4 + 16;
/// Gap between the name and its menu.
const MENU_OFFSET: f32 = 4.0;
/// Room the menu keeps from the window's edges.
const MENU_MARGIN: f32 = 8.0;
/// Size of the colour dot beside the name.
const DOT: f32 = 6.0;

/// An entry of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    /// Rename the strip's node.
    Rename,
    /// Give it colour `n` of [`SWATCHES`].
    Color(usize),
    /// Leave an input without a colour of its own.
    NoColor,
}

/// The entries of the menu of `node`'s strip, in order.
pub(super) fn entries(node: NodeRef) -> Vec<Entry> {
    let mut entries = vec![Entry::Rename];
    entries.extend((0..SWATCHES.len()).map(Entry::Color));
    if matches!(node, NodeRef::Input(_) | NodeRef::Processor(_)) {
        entries.push(Entry::NoColor);
    }
    entries
}

/// The line of entry `index` in the menu: a separator and a title come
/// after the first.
fn line_of(index: usize) -> usize {
    if index == 0 {
        0
    } else {
        index + 2
    }
}

/// The highlight after `key` over `count` entries, or `None` for a key
/// the menu does not move with.
fn step(highlighted: usize, count: usize, key: &str) -> Option<usize> {
    let last = count.saturating_sub(1);
    Some(match key {
        "down" => (highlighted + 1).min(last),
        "up" => highlighted.saturating_sub(1),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

/// A change on its way to the routing.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// A new name, checked.
    Rename(NodeRef, String),
    /// A colour, or none.
    Color(NodeRef, Option<Rgb>),
}

impl Change {
    /// The command for `draft`; `None` when it changes nothing or the
    /// node is gone.
    fn command(&self, draft: &RoutingDocument) -> Option<RoutingCommand> {
        match self {
            Self::Rename(node, name) => {
                let current = match *node {
                    NodeRef::Input(id) => draft.input(id).map(|i| i.name.as_str()),
                    NodeRef::Bus(id) => draft.bus(id).map(|b| b.name.as_str()),
                    NodeRef::Track(id) => draft.track(id).map(|t| t.name.as_str()),
                    NodeRef::Processor(id) => draft.processor(id).map(|p| p.name.as_str()),
                };
                if current == Some(name.as_str()) {
                    return None;
                }
                rename_node_command(draft, *node, name).ok()
            }
            Self::Color(node, color) => {
                if draft.color(*node) == *color {
                    return None;
                }
                match color {
                    Some(color) => node_color_command(draft, *node, *color).ok(),
                    None => clear_node_color_command(draft, *node).ok(),
                }
            }
        }
    }
}

/// The open menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Menu {
    /// The node whose strip opened it.
    pub(super) node: NodeRef,
    /// The highlighted entry, an index of [`entries`].
    pub(super) highlighted: usize,
}

/// The open rename field.
pub(super) struct Field {
    /// The node it renames.
    pub(super) node: NodeRef,
    pub(super) input: Entity<TextInput>,
    _events: Subscription,
}

/// The names' and colours' menu, field and changes of the panel.
pub(super) struct LabelState {
    pub(super) menu: Option<Menu>,
    /// The menu's focus while it is open.
    focus: FocusHandle,
    /// How far the menu is scrolled.
    scroll: ScrollHandle,
    /// Where the name that opened the menu was laid out in the last
    /// frame: a press on it is left to its own click.
    button: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(super) field: Option<Field>,
    queue: VecDeque<Change>,
    in_flight: bool,
}

impl LabelState {
    pub(super) fn new(cx: &mut gpui::App) -> Self {
        Self {
            menu: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            button: Rc::default(),
            field: None,
            queue: VecDeque::new(),
            in_flight: false,
        }
    }

    /// Whether a change is on its way.
    pub(super) fn busy(&self) -> bool {
        self.in_flight || !self.queue.is_empty()
    }
}

impl MixerPanel {
    fn label_row(&self, node: NodeRef) -> Option<&StripRow> {
        self.strips.iter().find(|row| row.node == node)
    }

    /// Open the menu of strip `index`'s name, or close it if it is the
    /// one open.
    pub(super) fn toggle_label_menu(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(node) = self.strips.get(index).map(|row| row.node) else {
            return;
        };
        if self.label.menu.is_some_and(|menu| menu.node == node) {
            self.close_label_menu(true, cx);
            return;
        }
        self.label.menu = Some(Menu {
            node,
            highlighted: 0,
        });
        self.label.scroll = ScrollHandle::new();
        self.pending_focus = Some(self.label.focus.clone());
        cx.notify();
    }

    /// Close the menu; `refocus` gives the focus back to the name.
    pub(super) fn close_label_menu(&mut self, refocus: bool, cx: &mut Context<'_, Self>) {
        let Some(menu) = self.label.menu.take() else {
            return;
        };
        if refocus {
            if let Some(row) = self.label_row(menu.node) {
                self.pending_focus = Some(row.focus.label.clone());
            }
        }
        cx.notify();
    }

    /// A key pressed in the open menu: returns whether the menu took it.
    fn label_menu_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(menu) = self.label.menu else {
            return false;
        };
        let count = entries(menu.node).len();
        match key {
            "escape" | "tab" => self.close_label_menu(true, cx),
            "enter" | "space" => self.choose_label_entry(menu.highlighted, window, cx),
            "f2" => self.choose_label_entry(0, window, cx),
            _ => {
                let Some(highlighted) = step(menu.highlighted, count, key) else {
                    return false;
                };
                self.label.scroll.scroll_to_item(line_of(highlighted));
                self.label.menu = Some(Menu {
                    highlighted,
                    ..menu
                });
                cx.notify();
            }
        }
        true
    }

    fn hover_label_entry(&mut self, entry: usize, cx: &mut Context<'_, Self>) {
        if let Some(menu) = self.label.menu.as_mut() {
            if menu.highlighted != entry {
                menu.highlighted = entry;
                cx.notify();
            }
        }
    }

    /// Choose entry `entry` of the open menu.
    pub(super) fn choose_label_entry(
        &mut self,
        entry: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(menu) = self.label.menu else {
            return;
        };
        let Some(chosen) = entries(menu.node).get(entry).copied() else {
            return;
        };
        match chosen {
            Entry::Rename => {
                self.close_label_menu(false, cx);
                if let Some(index) = self.strips.iter().position(|row| row.node == menu.node) {
                    self.start_rename(index, window, cx);
                }
            }
            Entry::Color(n) => {
                self.close_label_menu(true, cx);
                self.push_label_change(Change::Color(menu.node, Some(SWATCHES[n].1)), cx);
            }
            Entry::NoColor => {
                self.close_label_menu(true, cx);
                self.push_label_change(Change::Color(menu.node, None), cx);
            }
        }
    }

    /// Put a field with the name of strip `index` in place of its name,
    /// the name selected.
    pub(super) fn start_rename(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((node, name)) = self
            .strips
            .get(index)
            .map(|row| (row.node, row.name.clone()))
        else {
            return;
        };
        self.label.menu = None;
        let field_name = text(Key::LabelFieldName, locale::language(cx));
        let input = cx.new(|cx| {
            TextInput::plain(field_name, field_name, FIELD_BYTES, cx)
                .with_text(&name)
                .with_all_selected()
        });
        let events =
            cx.subscribe_in(
                &input,
                window,
                |panel, _, event: &TextInputEvent, _, cx| match event {
                    TextInputEvent::Submitted => panel.submit_rename(cx),
                    TextInputEvent::Cancelled => panel.stop_rename(cx),
                    TextInputEvent::Changed => panel.clear_label_error(cx),
                },
            );
        self.pending_focus = Some(input.read(cx).focus_handle(cx));
        self.label.field = Some(Field {
            node,
            input,
            _events: events,
        });
        cx.notify();
    }

    /// Close the field without renaming, and focus the name again.
    pub(super) fn stop_rename(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = self.label.field.take() else {
            return;
        };
        if let Some(row) = self.label_row(field.node) {
            self.pending_focus = Some(row.focus.label.clone());
        }
        if is_bad_label(self.error.as_deref()) {
            self.error = None;
        }
        cx.notify();
    }

    fn clear_label_error(&mut self, cx: &mut Context<'_, Self>) {
        if is_bad_label(self.error.as_deref()) {
            self.error = None;
            if let Some(field) = &self.label.field {
                let input = field.input.clone();
                input.update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            }
            cx.notify();
        }
    }

    /// Rename the field's node to the name typed, trimmed. A name the
    /// routing would refuse keeps the field open, with the reason.
    pub(super) fn submit_rename(&mut self, cx: &mut Context<'_, Self>) {
        let Some(field) = &self.label.field else {
            return;
        };
        let name = field.input.read(cx).text().trim().to_owned();
        if !is_valid_name(&name) {
            let input = field.input.clone();
            input.update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
            self.error = Some(text(BAD_LABEL, locale::language(cx)).into());
            cx.notify();
            return;
        }
        let node = field.node;
        self.stop_rename(cx);
        self.push_label_change(Change::Rename(node, name), cx);
    }

    fn push_label_change(&mut self, change: Change, cx: &mut Context<'_, Self>) {
        self.error = None;
        self.label.queue.push_back(change);
        if !self.label.in_flight {
            self.send_label_change(cx);
        }
        cx.notify();
    }

    /// Send the next change, or read the routing again once none is
    /// left.
    fn send_label_change(&mut self, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            self.label.queue.clear();
            return;
        };
        let Some(change) = self.label.queue.pop_front() else {
            self.label.in_flight = false;
            self.reload(cx);
            return;
        };
        self.label.in_flight = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    routing
                        .edit_with(|draft| change.command(draft))
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |panel, cx| {
                if let Err(error) = result {
                    let language = locale::language(cx);
                    let said = fill(Key::LabelNotChanged, language, &[("error", &error)]);
                    panel.error = Some(said.into());
                }
                panel.send_label_change(cx);
            })
            .ok();
        })
        .detach();
    }

    /// What the name of `row` draws: its field while renamed, its menu
    /// while open.
    pub(super) fn label_view(&self, row: &StripRow) -> LabelView {
        let field = self
            .label
            .field
            .as_ref()
            .filter(|field| field.node == row.node)
            .map(|field| field.input.clone());
        let menu = self
            .label
            .menu
            .filter(|menu| menu.node == row.node)
            .map(|menu| MenuView {
                highlighted: menu.highlighted,
                current: self
                    .document
                    .as_ref()
                    .and_then(|document| document.color(row.node)),
                focus: self.label.focus.clone(),
                scroll: self.label.scroll.clone(),
                button: Rc::clone(&self.label.button),
            });
        LabelView { field, menu }
    }
}

/// What the name of one strip draws.
pub(super) struct LabelView {
    field: Option<Entity<TextInput>>,
    menu: Option<MenuView>,
}

/// What the open menu shows, read from the panel before drawing.
struct MenuView {
    highlighted: usize,
    /// The node's colour as the routing was last read.
    current: Option<Rgb>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    button: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// The name of strip `index` with its colour dot (`dot`): a button that
/// opens its menu, or the field that renames it.
#[allow(clippy::too_many_arguments)]
pub(super) fn name(
    index: usize,
    row: &StripRow,
    dot: Hsla,
    view: LabelView,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Div {
    let slot = div().flex().flex_1().min_w(px(0.0));
    if let Some(input) = view.field {
        return slot
            .debug_selector(move || format!("mixer-label-field-{index}"))
            .child(input);
    }
    let open = view.menu.is_some();
    let mut button = ghost_button(("mixer-label", index), open, false, palette)
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .gap(px(spacing::XS))
        .h(px(line_height::CAPTION))
        .px(px(2.0))
        .debug_selector(move || format!("mixer-label-{index}"))
        .role(Role::Button)
        .aria_label(row.texts.label.clone())
        .aria_expanded(open)
        .aria_keyshortcuts("F2")
        .on_click(cx.listener(move |panel, event: &ClickEvent, window, cx| {
            if event.click_count() >= 2 {
                panel.start_rename(index, window, cx);
            } else {
                panel.toggle_label_menu(index, cx);
            }
        }))
        .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, window, cx| {
            let modifiers = event.keystroke.modifiers;
            if event.keystroke.key == "f2"
                && !(modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift)
            {
                panel.start_rename(index, window, cx);
                cx.stop_propagation();
            }
        }))
        .child(div().flex_none().size(px(DOT)).rounded_full().bg(dot))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(font_size::CAPTION))
                .line_height(px(line_height::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text)
                .child(row.name.clone()),
        );
    if let Some(menu) = view.menu {
        let bounds = Rc::clone(&menu.button);
        button = button
            .child(
                canvas(
                    move |laid_out, _, _| bounds.set(Some(laid_out)),
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(menu.render(index, row.node, palette, window, cx));
    }
    slot.child(reachable(
        keep_focus(button),
        &row.focus.label,
        keyboard,
        palette,
        window,
    ))
}

impl MenuView {
    /// What `entry` says in `language`, its shortcut, and for a colour
    /// whether it is the one in use.
    fn entry_look(
        &self,
        entry: Entry,
        language: Language,
    ) -> (&'static str, Option<&'static str>, Option<bool>) {
        match entry {
            Entry::Rename => (text(Key::LabelRename, language), Some("F2"), None),
            Entry::Color(n) => (
                text(SWATCHES[n].0, language),
                None,
                Some(self.current == Some(SWATCHES[n].1)),
            ),
            Entry::NoColor => (text(NO_COLOR, language), None, Some(self.current.is_none())),
        }
    }

    /// The menu, floating above the name over what is above the mixer.
    fn render(
        self,
        index: usize,
        node: NodeRef,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, MixerPanel>,
    ) -> Div {
        let button = Rc::clone(&self.button);
        let language = locale::language(cx);
        let said = |key| text(key, language);
        let mut panel = menu_panel(
            ("mixer-label-menu", index),
            said(Key::LabelMenuName),
            palette,
        )
        .debug_selector(move || format!("mixer-label-menu-{index}"))
        .max_h(floating_room(window, MENU_MARGIN).height)
        .overflow_y_scroll()
        .track_scroll(&self.scroll)
        .track_focus(&self.focus)
        .on_key_down(cx.listener(|panel, event: &KeyDownEvent, window, cx| {
            let modifiers = event.keystroke.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            let key = if modifiers.shift && event.keystroke.key == "tab" {
                "tab"
            } else {
                event.keystroke.key.as_str()
            };
            if panel.label_menu_key(key, window, cx) {
                cx.stop_propagation();
            }
        }))
        .on_mouse_down_out(cx.listener(
            move |panel, event: &MouseDownEvent, _: &mut Window, cx| {
                if button
                    .get()
                    .is_some_and(|button| button.contains(&event.position))
                {
                    return;
                }
                panel.close_label_menu(false, cx);
            },
        ));
        for (number, entry) in entries(node).into_iter().enumerate() {
            let (label, shortcut, current) = self.entry_look(entry, language);
            if number == 1 {
                panel = panel
                    .child(menu_separator(palette))
                    .child(menu_section(said(Key::ColourSection), palette));
            }
            let look = MenuItemLook {
                label: label.into(),
                shortcut: shortcut.map(Into::into),
                disabled: None,
                highlighted: self.highlighted == number,
            };
            let mut item = menu_item(("mixer-label-item", number), &look, palette)
                .debug_selector(move || format!("mixer-label-item-{number}"))
                .on_hover(cx.listener(move |panel, hovering: &bool, _, cx| {
                    if *hovering {
                        panel.hover_label_entry(number, cx);
                    }
                }))
                .on_click(cx.listener(move |panel, _: &ClickEvent, window, cx| {
                    panel.choose_label_entry(number, window, cx);
                }));
            item = match current {
                Some(current) => item.role(Role::MenuItemRadio).aria_toggled(if current {
                    Toggled::True
                } else {
                    Toggled::False
                }),
                None => item.role(Role::MenuItem).aria_keyshortcuts("F2"),
            };
            if let (Entry::Color(n), Some(_)) = (entry, current) {
                item = item.child(
                    div()
                        .absolute()
                        .right(px(spacing::S))
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .size(px(DOT + 2.0))
                                .rounded_full()
                                .bg(super::rows::swatch(SWATCHES[n].1)),
                        ),
                );
            }
            panel = panel.child(item);
        }
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.0), px(-MENU_OFFSET)))
                    .snap_to_window_with_margin(px(MENU_MARGIN))
                    .child(panel),
            )
            .with_priority(2),
        )
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{default_document, NodeRef};

    use super::*;

    #[test]
    fn an_input_s_menu_ends_on_no_colour_and_a_track_s_does_not() {
        let document = default_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let track = NodeRef::Track(document.tracks[0].id);
        assert_eq!(entries(input).len(), 1 + SWATCHES.len() + 1);
        assert_eq!(entries(input).last(), Some(&Entry::NoColor));
        assert_eq!(entries(track).len(), 1 + SWATCHES.len());
        assert_eq!(entries(track)[0], Entry::Rename);
    }

    #[test]
    fn the_colour_names_are_said_in_english_and_in_french() {
        let names = |language| -> Vec<&str> {
            SWATCHES
                .iter()
                .map(|(key, _)| text(*key, language))
                .collect()
        };
        assert_eq!(
            names(Language::English),
            ["Blue", "Green", "Amber", "Red", "Violet", "Cyan", "Silver"]
        );
        assert_eq!(
            names(Language::French),
            ["Bleu", "Vert", "Ambre", "Rouge", "Violet", "Cyan", "Argent"]
        );
        assert_eq!(text(NO_COLOR, Language::English), "No colour");
        assert_eq!(text(NO_COLOR, Language::French), "Sans couleur");
        assert!(is_bad_label(Some(text(BAD_LABEL, Language::French))));
        assert!(is_bad_label(Some(text(BAD_LABEL, Language::English))));
        assert!(!is_bad_label(Some("Something else.")));
        assert!(!is_bad_label(None));
    }

    #[test]
    fn the_keys_walk_the_entries_and_stop_at_the_ends() {
        assert_eq!(step(0, 9, "down"), Some(1));
        assert_eq!(step(8, 9, "down"), Some(8));
        assert_eq!(step(0, 9, "up"), Some(0));
        assert_eq!(step(4, 9, "home"), Some(0));
        assert_eq!(step(0, 9, "end"), Some(8));
        assert_eq!(step(0, 9, "left"), None);
    }

    #[test]
    fn a_change_that_changes_nothing_sends_no_command() {
        let mut document = default_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let name = document.tracks[0].name.clone();
        assert_eq!(Change::Rename(track, name).command(&document), None);
        let color = document.tracks[0].color;
        assert_eq!(Change::Color(track, Some(color)).command(&document), None);
        let input = NodeRef::Input(document.inputs[0].id);
        assert_eq!(Change::Color(input, None).command(&document), None);
        // A real change applies, and a bus or a track keeps a colour.
        let command = Change::Rename(track, "Voice".into())
            .command(&document)
            .expect("a rename");
        command.apply(&mut document).expect("applies");
        assert_eq!(document.tracks[0].name, "Voice");
        assert_eq!(Change::Color(track, None).command(&document), None);
    }

    #[test]
    fn the_field_keeps_more_than_a_valid_name() {
        // Every character of a valid name may take 4 bytes.
        const _: () = assert!(FIELD_BYTES > MAX_NAME_CHARS * 4);
        assert!(!is_valid_name(&"x".repeat(MAX_NAME_CHARS + 1)));
    }
}
