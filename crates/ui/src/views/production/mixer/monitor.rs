//! The monitoring of an input's strip (TASK.md 6.5, ADR-0154): a small
//! button beside the strip's name opens a menu of the three modes, off,
//! monitor only and monitor and output.
//!
//! The button is a Tab stop; Enter or Space opens the menu with the
//! current mode highlighted and the focus in it. The arrow keys, Home
//! and End move the highlight, Enter or Space chooses, Escape or Tab
//! closes it and gives the focus back to the button. A mode the routing
//! would refuse (a loopback of the device the monitor plays on, which
//! would feed back) is shown disabled with the reason. The mode goes to
//! the routing service like every other strip edit, as one undo step;
//! the routing is read again after it, since a first monitored input may
//! bring the monitoring bus and its strip.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, Anchor, ClickEvent, Context, Div,
    KeyDownEvent, MouseDownEvent, Role, SharedString, Stateful, Toggled, Window,
};
use openrecord_domain::audio_routing::{
    monitor_feedback, monitor_recorded_by, MonitorMode, NodeRef, RoutingDocument,
};

use super::draw::{keep_focus, reachable};
use super::panel::MixerPanel;
use super::rows::{EditQueue, StripRow};
use crate::components::{ghost_button, menu_item, menu_panel, MenuItemLook};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px};

/// Gap between the button and its menu.
const MENU_OFFSET: f32 = 4.0;
/// Room the menu keeps from the window's edges.
const MENU_MARGIN: f32 = 8.0;

/// Why a monitored mode is unavailable on a loopback of the monitoring
/// device.
const FEEDBACK: Key = Key::MonitorFeedback;

/// What the menu entry of `mode` says, in `language`.
#[must_use]
pub(super) fn label(mode: MonitorMode, language: Language) -> &'static str {
    let key = match mode {
        MonitorMode::Off => Key::MonitorOff,
        MonitorMode::MonitorOnly => Key::MonitorOnly,
        MonitorMode::MonitorAndOutput => Key::MonitorAndOutput,
    };
    text(key, language)
}

/// What the button shows for `mode`, in `language`: short enough for the
/// strip's header.
#[must_use]
pub(super) fn short(mode: MonitorMode, language: Language) -> &'static str {
    let key = match mode {
        MonitorMode::Off => Key::MonitorShortOff,
        MonitorMode::MonitorOnly => Key::MonitorShortOnly,
        MonitorMode::MonitorAndOutput => Key::MonitorShortBoth,
    };
    text(key, language)
}

/// What a screen reader says of the button of the input `name`, in
/// `language`.
pub(super) fn spoken(name: &str, mode: MonitorMode, language: Language) -> SharedString {
    fill(
        Key::MonitorSpoken,
        language,
        &[("name", name), ("mode", label(mode, language))],
    )
    .into()
}

/// The open monitoring menu: the strip it belongs to and the entry the
/// keyboard or the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct MonitorMenu {
    /// The input whose strip opened it.
    pub(super) node: NodeRef,
    /// The highlighted entry, an index of [`MonitorMode::ALL`].
    pub(super) highlighted: usize,
}

/// The entry of `mode` in the menu.
fn entry_of(mode: MonitorMode) -> usize {
    MonitorMode::ALL
        .iter()
        .position(|m| *m == mode)
        .unwrap_or(0)
}

/// The highlight after `key`, or `None` for a key the menu does not move
/// with.
fn step(highlighted: usize, key: &str) -> Option<usize> {
    let last = MonitorMode::ALL.len() - 1;
    Some(match key {
        "down" => (highlighted + 1).min(last),
        "up" => highlighted.saturating_sub(1),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

impl MixerPanel {
    /// Whether the input of strip `index` must not be monitored, as far
    /// as the routing tells.
    fn feeds_back(&self, node: NodeRef) -> bool {
        let (Some(document), NodeRef::Input(id)) = (self.document.as_ref(), node) else {
            return false;
        };
        document
            .input(id)
            .is_some_and(|input| monitor_feedback(document, input).is_some())
    }

    /// Open the monitoring menu of strip `index`, or close it if it is
    /// the one open. Only an input's strip has one.
    pub(super) fn toggle_monitor_menu(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some((node, mode)) = self
            .strips
            .get(index)
            .and_then(|row| row.monitor.map(|mode| (row.node, mode)))
        else {
            return;
        };
        if self.monitor_menu.is_some_and(|menu| menu.node == node) {
            self.close_monitor_menu(true, cx);
            return;
        }
        self.monitor_menu = Some(MonitorMenu {
            node,
            highlighted: entry_of(mode),
        });
        self.pending_focus = Some(self.monitor_focus.clone());
        cx.notify();
    }

    /// Close the monitoring menu; `refocus` gives the focus back to its
    /// button.
    pub(super) fn close_monitor_menu(&mut self, refocus: bool, cx: &mut Context<'_, Self>) {
        let Some(menu) = self.monitor_menu.take() else {
            return;
        };
        if refocus {
            if let Some(row) = self.strips.iter().find(|row| row.node == menu.node) {
                self.pending_focus = Some(row.focus.monitor.clone());
            }
        }
        cx.notify();
    }

    /// A key pressed in the open monitoring menu: returns whether the
    /// menu took it.
    pub(super) fn monitor_menu_key(&mut self, key: &str, cx: &mut Context<'_, Self>) -> bool {
        let Some(menu) = self.monitor_menu else {
            return false;
        };
        match key {
            "escape" | "tab" => self.close_monitor_menu(true, cx),
            "enter" | "space" => self.choose_monitor(menu.highlighted, cx),
            _ => {
                let Some(highlighted) = step(menu.highlighted, key) else {
                    return false;
                };
                self.monitor_menu = Some(MonitorMenu {
                    highlighted,
                    ..menu
                });
                cx.notify();
            }
        }
        true
    }

    /// The pointer moved onto entry `entry` of the open menu.
    pub(super) fn hover_monitor_entry(&mut self, entry: usize, cx: &mut Context<'_, Self>) {
        if let Some(menu) = self.monitor_menu.as_mut() {
            if menu.highlighted != entry {
                menu.highlighted = entry;
                cx.notify();
            }
        }
    }

    /// Choose entry `entry` of the open menu: its mode goes to the
    /// routing and the menu closes. A mode that would feed back is not
    /// chosen; the menu stays open on it.
    pub(super) fn choose_monitor(&mut self, entry: usize, cx: &mut Context<'_, Self>) {
        let (Some(menu), Some(&mode)) = (self.monitor_menu, MonitorMode::ALL.get(entry)) else {
            return;
        };
        if mode.is_monitored() && self.feeds_back(menu.node) {
            return;
        }
        let index = self.strips.iter().position(|row| row.node == menu.node);
        self.close_monitor_menu(true, cx);
        if let Some(index) = index {
            self.change_monitor(index, mode, cx);
        }
    }

    /// Show `mode` on the input strip `index` at once and send it to the
    /// routing.
    pub(super) fn change_monitor(
        &mut self,
        index: usize,
        mode: MonitorMode,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        // A monitored mode is sent again even when shown: it brings back
        // the monitoring bus when that was removed, and changes nothing
        // otherwise.
        if row
            .monitor
            .is_none_or(|shown| shown == mode && !mode.is_monitored())
        {
            return;
        }
        row.show_monitor(mode);
        row.monitor_edits.pending = Some((mode, None));
        self.error = None;
        if !row.monitor_edits.in_flight {
            self.send_monitor_edit(index, cx);
        }
        cx.notify();
    }

    /// Send the waiting monitoring edit of strip `index`.
    fn send_monitor_edit(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(routing) = self.routing.clone() else {
            return;
        };
        let Some(row) = self.strips.get_mut(index) else {
            return;
        };
        let NodeRef::Input(input) = row.node else {
            row.monitor_edits = EditQueue::default();
            return;
        };
        let Some((mode, _)) = row.monitor_edits.pending.take() else {
            row.monitor_edits.in_flight = false;
            return;
        };
        row.monitor_edits.in_flight = true;
        let node = row.node;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    routing
                        .set_input_monitoring(input, mode)
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .await;
            this.update(cx, |panel, cx| panel.monitor_edit_done(node, result, cx))
                .ok();
        })
        .detach();
    }

    fn monitor_edit_done(
        &mut self,
        node: NodeRef,
        result: Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) {
        let index = self.strips.iter().position(|row| row.node == node);
        if let Err(error) = result {
            let language = locale::language(cx);
            let said = fill(Key::MonitorNotChanged, language, &[("error", &error)]);
            self.error = Some(said.into());
            if let Some(row) = index.and_then(|index| self.strips.get_mut(index)) {
                row.monitor_edits = EditQueue::default();
            }
            self.reload(cx);
            cx.notify();
            return;
        }
        if let Some(index) = index {
            self.send_monitor_edit(index, cx);
        }
        // A first monitored input may have brought the monitoring bus.
        self.reload(cx);
    }
}

/// That an input of `document` records what the monitor plays, in
/// `language`: with the default monitoring device, Desktop Audio does.
pub(super) fn recorded(document: &RoutingDocument, language: Language) -> Option<String> {
    let input = monitor_recorded_by(document)?;
    let slots = [("input", input.name.as_str())];
    Some(fill(Key::MonitorRecorded, language, &slots))
}

/// The monitoring button of strip `index`, beside its name like the
/// effects button, with its menu when `open`.
#[allow(clippy::too_many_arguments)]
pub(super) fn button(
    index: usize,
    row: &StripRow,
    mode: MonitorMode,
    open: Option<&MenuView>,
    keyboard: bool,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, MixerPanel>,
) -> Stateful<Div> {
    let bounds = Rc::clone(&row.monitor_button);
    let measure = canvas(
        move |laid_out, _, _| bounds.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let button = ghost_button(
        ("mixer-monitor", index),
        mode.is_monitored(),
        false,
        palette,
    )
    .flex_none()
    .h(px(line_height::CAPTION))
    .px(px(4.0))
    .text_size(px(font_size::CAPTION))
    .line_height(px(line_height::CAPTION))
    .debug_selector(move || format!("mixer-monitor-{index}"))
    .role(Role::Button)
    .aria_label(row.texts.monitor.clone())
    .aria_expanded(open.is_some())
    .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
        panel.toggle_monitor_menu(index, cx);
    }))
    .child(measure)
    .child(short(mode, locale::language(cx)));
    let button = reachable(
        keep_focus(button),
        &row.focus.monitor,
        keyboard,
        palette,
        window,
    );
    match open {
        Some(menu) => button.child(menu.render(index, &row.monitor_button, palette, cx)),
        None => button,
    }
}

/// What the open menu shows, read from the panel before drawing.
pub(super) struct MenuView {
    /// The mode shown on the strip.
    pub(super) current: MonitorMode,
    /// The highlighted entry.
    pub(super) highlighted: usize,
    /// The monitored modes would feed back.
    pub(super) feeds_back: bool,
    /// The menu's focus.
    pub(super) focus: gpui::FocusHandle,
}

impl MixerPanel {
    /// What the monitoring menu of `row` shows, when it is the one open.
    pub(super) fn menu_view(&self, row: &StripRow) -> Option<MenuView> {
        let menu = self.monitor_menu.filter(|menu| menu.node == row.node)?;
        Some(MenuView {
            current: row.monitor?,
            highlighted: menu.highlighted,
            feeds_back: self.feeds_back(row.node),
            focus: self.monitor_focus.clone(),
        })
    }
}

impl MenuView {
    /// The menu, floating above its button over what is above the mixer.
    /// A press on `button` is left to the button's click, which closes
    /// it.
    fn render(
        &self,
        index: usize,
        button: &Rc<Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
        palette: &Palette,
        cx: &mut Context<'_, MixerPanel>,
    ) -> Div {
        let button = Rc::clone(button);
        let language = locale::language(cx);
        let name = text(Key::MonitorMenuName, language);
        let mut panel = menu_panel(("mixer-monitor-menu", index), name, palette)
            .debug_selector(move || format!("mixer-monitor-menu-{index}"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|panel, event: &KeyDownEvent, _, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                let key = if modifiers.shift && event.keystroke.key == "tab" {
                    "tab"
                } else {
                    event.keystroke.key.as_str()
                };
                if panel.monitor_menu_key(key, cx) {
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
                    panel.close_monitor_menu(false, cx);
                },
            ));
        for (entry, mode) in MonitorMode::ALL.into_iter().enumerate() {
            let disabled =
                (mode.is_monitored() && self.feeds_back).then_some(text(FEEDBACK, language).into());
            let available = disabled.is_none();
            let look = MenuItemLook {
                label: label(mode, language).into(),
                shortcut: None,
                disabled,
                highlighted: self.highlighted == entry,
            };
            let mut item = menu_item(("mixer-monitor-item", entry), &look, palette)
                .debug_selector(move || format!("mixer-monitor-item-{entry}"))
                .role(Role::MenuItemRadio)
                .aria_toggled(if mode == self.current {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .on_hover(cx.listener(move |panel, hovering: &bool, _, cx| {
                    if *hovering {
                        panel.hover_monitor_entry(entry, cx);
                    }
                }));
            if available {
                item = item.on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    panel.choose_monitor(entry, cx);
                }));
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
    use super::*;

    #[test]
    fn the_keys_walk_the_three_modes_and_stop_at_the_ends() {
        assert_eq!(step(0, "down"), Some(1));
        assert_eq!(step(1, "down"), Some(2));
        assert_eq!(step(2, "down"), Some(2));
        assert_eq!(step(2, "up"), Some(1));
        assert_eq!(step(0, "up"), Some(0));
        assert_eq!(step(1, "home"), Some(0));
        assert_eq!(step(0, "end"), Some(2));
        assert_eq!(step(0, "left"), None);
        assert_eq!(entry_of(MonitorMode::MonitorAndOutput), 2);
    }

    #[test]
    fn every_mode_has_a_label_a_short_form_and_a_spoken_name() {
        let shorts = |language| -> Vec<&str> {
            MonitorMode::ALL
                .into_iter()
                .map(|mode| short(mode, language))
                .collect()
        };
        assert_eq!(shorts(Language::English), ["Mon", "Only", "Mon+"]);
        assert_eq!(shorts(Language::French), ["Ret", "Seul", "Ret+"]);
        for mode in MonitorMode::ALL {
            // The menu says in English what the routing's own name of the
            // mode says.
            assert_eq!(label(mode, Language::English), mode.to_string());
        }
        assert_eq!(
            spoken("Microphone", MonitorMode::MonitorOnly, Language::English).as_ref(),
            "Monitoring of Microphone: Monitor only (mute output)"
        );
        assert_eq!(
            spoken("Microphone", MonitorMode::MonitorOnly, Language::French).as_ref(),
            "Retour de Microphone\u{a0}: Retour seul (sortie coupée)"
        );
    }
}
