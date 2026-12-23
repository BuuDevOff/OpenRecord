//! The layout menu behind the Layout button of the transport bar: reset
//! the layout, save it, show, rename or delete a saved one, show or hide
//! each rail, and move the mixer to the other dock. The rails' entries
//! repeat the transport bar's buttons, which a narrow window leaves out.
//!
//! It opens above the button, takes the focus, and follows the keys of
//! the other menus: the arrows, Home and End move the highlight, Enter or
//! Space runs the entry, Escape and Tab close it and give the focus back
//! to the button. A press outside closes it.
//!
//! A saved layout under the highlight shows Rename and Delete. F2 renames
//! it too: a name field takes its row, Enter keeps the name (a refused one
//! keeps the field open with the reason), Escape keeps the old name. The
//! Delete or Backspace key, like the Delete button, asks first in the row:
//! Enter or the row's Delete button deletes it, Escape or Keep keeps it.
//! Closing the menu, or a press elsewhere in it, while the field is open
//! keeps a name it accepts.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, Bounds, ClickEvent, Context, Div, Entity,
    FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Role, SharedString,
    Stateful, Subscription, WeakEntity, Window,
};
use openrecord_application::ports::workspace::{MixerDock, MAX_SAVED_LAYOUTS};

use super::super::ProductionView;
use super::{state, Workspace};
use crate::components::{
    ghost_button, menu_item, menu_panel, menu_section, menu_separator, FieldState, MenuItemLook,
    TextInput, TextInputEvent,
};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// Gap between the button and the menu.
const OFFSET: f32 = 6.0;
/// Room kept between the menu and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;
/// Height of the Rename, Delete and Keep buttons inside a row: the
/// smallest target, inside the 28 px row.
const ROW_BUTTON_HEIGHT: f32 = 24.0;
/// Room kept at the end of a row for its two buttons: the name stops,
/// cut short, before them.
const ROW_BUTTONS_ROOM: f32 = 124.0;
/// Room the name field takes, in bytes: more than the longest name, so an
/// over-long paste is refused with its reason rather than cut short.
const NAME_FIELD_BYTES: usize = 1024;

/// What an entry of the layout menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::production) enum MenuCommand {
    /// Back to the default layout.
    Reset,
    /// Save the current layout under a new name.
    Save,
    /// Show the saved layout at this index.
    Apply(usize),
    /// Show or hide the scenes and sources rail.
    LeftRail,
    /// Show or hide the channels rail.
    RightRail,
    /// Move the mixer to the other dock.
    Dock,
}

/// The open layout menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::views::production) struct LayoutMenu {
    /// The entry under the pointer or the keyboard.
    pub(in crate::views::production) highlighted: Option<usize>,
    /// The saved layout, by its index among them, whose row asks whether
    /// to delete it.
    pub(in crate::views::production) confirm_delete: Option<usize>,
}

/// The name field open in place of a saved layout.
pub(super) struct LayoutRename {
    /// The saved layout renamed, by its index among them.
    index: usize,
    input: Entity<TextInput>,
    /// Why the last name was refused.
    error: Option<SharedString>,
    _subscriptions: [Subscription; 2],
}

/// The entry index of the saved layout at `saved`: after Reset and Save.
fn entry_of_saved(saved: usize) -> usize {
    saved + 2
}

/// The saved layout at entry `entry`, by its index among them.
fn saved_at_entry(entry: Option<usize>, saved: usize) -> Option<usize> {
    match commands(saved).nth(entry?)? {
        MenuCommand::Apply(index) => Some(index),
        _ => None,
    }
}

/// The entries, in order: Reset, Save, the saved layouts, the rails, the
/// dock.
fn commands(saved: usize) -> impl Iterator<Item = MenuCommand> {
    [MenuCommand::Reset, MenuCommand::Save]
        .into_iter()
        .chain((0..saved).map(MenuCommand::Apply))
        .chain([
            MenuCommand::LeftRail,
            MenuCommand::RightRail,
            MenuCommand::Dock,
        ])
}

/// The highlight after `key`, over `count` entries.
fn step(highlighted: Option<usize>, key: &str, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (key, highlighted) {
        ("home", _) | ("down", None) => 0,
        ("end", _) | ("up", None) => last,
        ("down", Some(at)) => (at + 1).min(last),
        ("up", Some(at)) => at.saturating_sub(1),
        _ => return highlighted,
    })
}

/// What the open menu shows, copied from the Production view.
pub(super) struct MenuData {
    highlighted: Option<usize>,
    confirm_delete: Option<usize>,
    /// The saved layout renamed, its field and the reason of a refusal.
    rename: Option<(usize, Entity<TextInput>, Option<SharedString>)>,
    names: Vec<SharedString>,
    dock: MixerDock,
    left_shown: bool,
    right_shown: bool,
    focus: FocusHandle,
}

impl MenuData {
    pub(super) fn new(menu: LayoutMenu, workspace: &Workspace) -> Self {
        let shown = !workspace.state.layout.preview_only;
        Self {
            highlighted: menu.highlighted,
            confirm_delete: menu.confirm_delete,
            rename: workspace
                .rename
                .as_ref()
                .map(|rename| (rename.index, rename.input.clone(), rename.error.clone())),
            names: workspace
                .state
                .saved
                .iter()
                .map(|saved| SharedString::from(saved.name.clone()))
                .collect(),
            dock: workspace.state.layout.mixer_dock,
            left_shown: shown && !workspace.state.layout.collapsed.left_rail,
            right_shown: shown && !workspace.state.layout.collapsed.right_rail,
            focus: workspace.focus.menu.clone(),
        }
    }

    /// The menu, to place as a child of its `relative()` button. A press
    /// inside `button` is left to the button's click, which closes it.
    pub(super) fn render(
        self,
        production: &WeakEntity<ProductionView>,
        button: &Rc<Cell<Option<Bounds<Pixels>>>>,
        palette: &Palette,
    ) -> Div {
        let on_key = production.clone();
        let on_out = production.clone();
        let button = Rc::clone(button);
        let mut panel = menu_panel("layout-menu", say(Key::PanelLayout), palette)
            .track_focus(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let _ = on_key.update(cx, |view, cx| view.on_layout_menu_key(event, window, cx));
            })
            .on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
                if button
                    .get()
                    .is_some_and(|button| button.contains(&event.position))
                {
                    return;
                }
                let _ = on_out.update(cx, |view, cx| {
                    view.dismiss_layout_menu(window, cx);
                });
            });
        for (index, command) in commands(self.names.len()).enumerate() {
            match command {
                MenuCommand::Apply(0) => {
                    panel = panel.child(menu_section(say(Key::PanelLayoutsSaved), palette));
                }
                MenuCommand::LeftRail => panel = panel.child(menu_separator(palette)),
                _ => {}
            }
            if let MenuCommand::Apply(at) = command {
                if let Some((_, input, error)) =
                    self.rename.as_ref().filter(|(renamed, ..)| *renamed == at)
                {
                    panel = panel.child(rename_row(input, error.as_ref(), palette));
                    continue;
                }
            }
            panel = panel.child(self.entry(index, command, production, palette));
        }
        div().absolute().top_0().right_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomRight)
                    .offset(point(px(0.0), px(-OFFSET)))
                    .snap_to_window_with_margin(px(WINDOW_MARGIN))
                    .child(panel),
            )
            .with_priority(1),
        )
    }

    /// The entry at `index`, which runs `command`.
    fn entry(
        &self,
        index: usize,
        command: MenuCommand,
        production: &WeakEntity<ProductionView>,
        palette: &Palette,
    ) -> Stateful<Div> {
        let confirming =
            matches!(command, MenuCommand::Apply(at) if self.confirm_delete == Some(at));
        let highlighted = self.highlighted == Some(index);
        let (label, shortcut) = self.label(command, confirming);
        let look = MenuItemLook {
            label,
            shortcut,
            disabled: None,
            highlighted: highlighted || confirming,
        };
        let on_hover = production.clone();
        let mut item = menu_item(("layout-menu-item", index), &look, palette).on_hover(
            move |hovering: &bool, _, cx| {
                let _ = on_hover.update(cx, |view, cx| {
                    view.hover_layout_entry(index, *hovering, cx);
                });
            },
        );
        if !confirming {
            // A row that asks whether to delete is answered by its buttons.
            let on_click = production.clone();
            item = item.on_click(move |_, window, cx| {
                let _ = on_click.update(cx, |view, cx| {
                    view.run_layout_command(command, window, cx);
                });
            });
        }
        let MenuCommand::Apply(at) = command else {
            return item;
        };
        // No buttons while a name field is open: they would drop the name
        // typed.
        if self.rename.is_some() || (!confirming && !highlighted) {
            return item;
        }
        item.relative().pr(px(ROW_BUTTONS_ROOM)).child(
            div()
                .absolute()
                .top_0()
                .right(px(spacing::XS))
                .w(px(ROW_BUTTONS_ROOM - spacing::XS))
                .h_full()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(spacing::XS))
                .children(self.saved_buttons(at, confirming, production, palette)),
        )
    }

    /// What the entry of `command` says, and its hint.
    fn label(
        &self,
        command: MenuCommand,
        confirming: bool,
    ) -> (SharedString, Option<SharedString>) {
        match command {
            MenuCommand::Apply(at) if confirming => {
                let question = say_with(Key::PanelLayoutDeleteAsk, &[("name", &self.names[at])]);
                (question.into(), None)
            }
            MenuCommand::Reset => (say(Key::PanelLayoutReset).into(), None),
            MenuCommand::Save => (
                say(Key::PanelLayoutSave).into(),
                (self.names.len() >= MAX_SAVED_LAYOUTS)
                    .then_some(say(Key::PanelLayoutReplaces).into()),
            ),
            MenuCommand::Apply(at) => (self.names[at].clone(), None),
            MenuCommand::LeftRail if self.left_shown => (say(Key::PanelHideScenes).into(), None),
            MenuCommand::LeftRail => (say(Key::PanelShowScenes).into(), None),
            MenuCommand::RightRail if self.right_shown => {
                (say(Key::PanelHideChannels).into(), None)
            }
            MenuCommand::RightRail => (say(Key::PanelShowChannels).into(), None),
            MenuCommand::Dock => match self.dock {
                MixerDock::Bottom => (say(Key::PanelDockRight).into(), None),
                MixerDock::Right => (say(Key::PanelDockBottom).into(), None),
            },
        }
    }

    /// The buttons of the saved layout at `at`: Delete and Keep while its
    /// row asks whether to delete it, else Rename and Delete.
    fn saved_buttons(
        &self,
        at: usize,
        confirming: bool,
        production: &WeakEntity<ProductionView>,
        palette: &Palette,
    ) -> [Stateful<Div>; 2] {
        let name = &self.names[at];
        let named = |key| SharedString::from(say_with(key, &[("name", name)]));
        if confirming {
            return [
                row_button(
                    "layout-delete-confirm".into(),
                    say(Key::PanelDelete),
                    named(Key::PanelDeleteName),
                    move |view, window, cx| view.delete_saved_layout(at, window, cx),
                    production,
                    palette,
                ),
                row_button(
                    "layout-delete-keep".into(),
                    say(Key::PanelKeep),
                    named(Key::PanelKeepName),
                    |view, _, cx| view.keep_saved_layout(cx),
                    production,
                    palette,
                ),
            ];
        }
        [
            row_button(
                format!("layout-rename-{at}").into(),
                say(Key::PanelRename),
                named(Key::PanelRenameName),
                move |view, window, cx| view.start_layout_rename(at, window, cx),
                production,
                palette,
            ),
            row_button(
                format!("layout-delete-{at}").into(),
                say(Key::PanelDelete),
                named(Key::PanelDeleteName),
                move |view, _, cx| view.ask_delete_saved_layout(at, cx),
                production,
                palette,
            ),
        ]
    }
}

/// A small quiet button inside a saved layout's row. Its press leaves the
/// focus on the menu and does not reach the row, whose click shows the
/// layout.
fn row_button(
    id: SharedString,
    label: &'static str,
    aria: SharedString,
    act: impl Fn(&mut ProductionView, &mut Window, &mut Context<'_, ProductionView>) + 'static,
    production: &WeakEntity<ProductionView>,
    palette: &Palette,
) -> Stateful<Div> {
    let production = production.clone();
    let selector = id.to_string();
    ghost_button(id, false, false, palette)
        .h(px(ROW_BUTTON_HEIGHT))
        .text_size(px(font_size::CAPTION))
        .role(Role::Button)
        .aria_label(aria)
        .debug_selector(move || selector)
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let _ = production.update(cx, |view, cx| act(view, window, cx));
        })
        .child(label)
}

/// The name field in place of a saved layout's row, with the reason the
/// last name was refused under it.
fn rename_row(input: &Entity<TextInput>, error: Option<&SharedString>, palette: &Palette) -> Div {
    let mut row = div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(spacing::XS))
        .debug_selector(|| "layout-rename-field".to_owned())
        .child(input.clone());
    if let Some(error) = error {
        row = row.child(
            div()
                .px(px(spacing::S))
                .text_size(px(font_size::CAPTION))
                .line_height(px(16.0))
                .text_color(palette.error_text)
                .child(error.clone()),
        );
    }
    row
}

impl ProductionView {
    /// Open the layout menu, or close it.
    pub(in crate::views::production) fn toggle_layout_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.workspace.menu.is_some() {
            self.dismiss_layout_menu(window, cx);
            return;
        }
        self.workspace.menu = Some(LayoutMenu::default());
        let focus = self.workspace.focus.menu.clone();
        // The menu is drawn by the next frame; it takes the focus then.
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.redraw_workspace(cx);
    }

    /// What Escape does to the layout menu: close the name field, keeping
    /// the old name, else stop asking whether to delete a saved layout,
    /// else close the menu. Returns whether the menu was open.
    pub(in crate::views::production) fn close_layout_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.workspace.rename.is_some() {
            self.cancel_layout_rename(window, cx);
            return true;
        }
        let asking = self
            .workspace
            .menu
            .as_mut()
            .is_some_and(|menu| menu.confirm_delete.take().is_some());
        if asking {
            self.redraw_workspace(cx);
            return true;
        }
        self.dismiss_layout_menu(window, cx)
    }

    /// Close the layout menu and give the focus back to its button. An
    /// open name field keeps a name it accepts. Returns whether the menu
    /// was open.
    pub(in crate::views::production) fn dismiss_layout_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let mut renamed = false;
        let mut field_focused = false;
        if let Some(rename) = self.workspace.rename.take() {
            field_focused = rename.input.read(cx).focus_handle(cx).is_focused(window);
            let text = rename.input.read(cx).text().to_owned();
            renamed =
                state::rename_saved(&mut self.workspace.state, rename.index, &text) == Ok(true);
        }
        let was_open = self.workspace.menu.take().is_some();
        if was_open && (field_focused || self.workspace.focus.menu.is_focused(window)) {
            self.workspace.focus.layout_button.focus(window, cx);
        }
        if renamed {
            self.workspace_changed(cx);
        } else if was_open {
            self.redraw_workspace(cx);
        }
        was_open
    }

    /// Open the name field of the saved layout at `index`, its name
    /// selected, and give it the focus.
    pub(in crate::views::production) fn start_layout_rename(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(saved) = self.workspace.state.saved.get(index) else {
            return;
        };
        let Some(menu) = self.workspace.menu.as_mut() else {
            return;
        };
        menu.confirm_delete = None;
        menu.highlighted = Some(entry_of_saved(index));
        let name = saved.name.clone();
        let input = cx.new(|cx| {
            TextInput::named(Key::PanelName, Key::PanelLayoutName, NAME_FIELD_BYTES, cx)
                .with_text(&name)
                .with_all_selected()
        });
        // `subscribe_in` answers in the window that drew the view last, and
        // a panel's own window draws it too (ADR-0315): the focus goes back
        // to the menu in this one.
        let tab = window.window_handle();
        let events = cx.subscribe(&input, move |_, _, event: &TextInputEvent, cx| {
            let event = *event;
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = tab.update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| match event {
                        TextInputEvent::Submitted => view.commit_layout_rename(window, cx),
                        TextInputEvent::Cancelled => view.cancel_layout_rename(window, cx),
                        TextInputEvent::Changed => view.clear_layout_rename_error(cx),
                    })
                });
            });
        });
        let focus = input.read(cx).focus_handle(cx);
        let blur = cx.on_focus_out(&focus, window, |view, _, window, cx| {
            // A press elsewhere in the menu takes the focus: the field
            // closes, keeping a name it accepts. GPUI also reports a
            // focus-out when the window goes to the background; the field
            // stays open then, for when the user comes back.
            if window.is_window_active() {
                view.leave_layout_rename(cx);
            }
        });
        self.workspace.rename = Some(LayoutRename {
            index,
            input,
            error: None,
            _subscriptions: [events, blur],
        });
        // The field is drawn by the next frame; it takes the focus then.
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.redraw_workspace(cx);
    }

    /// Keep the name typed. A refused name keeps the field open with the
    /// reason; an accepted one closes it and gives the focus back to the
    /// menu.
    fn commit_layout_rename(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(rename) = self.workspace.rename.as_mut() else {
            return;
        };
        let text = rename.input.read(cx).text().to_owned();
        match state::rename_saved(&mut self.workspace.state, rename.index, &text) {
            Ok(changed) => {
                self.workspace.rename = None;
                self.workspace.focus.menu.focus(window, cx);
                if changed {
                    self.workspace_changed(cx);
                } else {
                    self.redraw_workspace(cx);
                }
            }
            Err(refusal) => {
                rename.error = Some(refusal.message().into());
                rename
                    .input
                    .update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
                self.redraw_workspace(cx);
            }
        }
    }

    /// The focus left the name field: close it, keeping the name typed if
    /// it is accepted and the old one if not.
    fn leave_layout_rename(&mut self, cx: &mut Context<'_, Self>) {
        let Some(rename) = self.workspace.rename.take() else {
            return;
        };
        let text = rename.input.read(cx).text().to_owned();
        if state::rename_saved(&mut self.workspace.state, rename.index, &text) == Ok(true) {
            self.workspace_changed(cx);
        } else {
            self.redraw_workspace(cx);
        }
    }

    /// Close the name field, keeping the old name, and give the focus back
    /// to the menu.
    fn cancel_layout_rename(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.workspace.rename.take().is_some() {
            if self.workspace.menu.is_some() {
                self.workspace.focus.menu.focus(window, cx);
            }
            self.redraw_workspace(cx);
        }
    }

    /// The user changed the name: the reason of a refusal no longer holds.
    fn clear_layout_rename_error(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(rename) = self.workspace.rename.as_mut() {
            if rename.error.take().is_some() {
                rename
                    .input
                    .update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
                self.redraw_workspace(cx);
            }
        }
    }

    /// Ask, in its row, whether to delete the saved layout at `index`.
    pub(in crate::views::production) fn ask_delete_saved_layout(
        &mut self,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        if index >= self.workspace.state.saved.len() || self.workspace.rename.is_some() {
            return;
        }
        let Some(menu) = self.workspace.menu.as_mut() else {
            return;
        };
        menu.confirm_delete = Some(index);
        menu.highlighted = Some(entry_of_saved(index));
        self.redraw_workspace(cx);
    }

    /// Keep the saved layout whose row asks whether to delete it.
    fn keep_saved_layout(&mut self, cx: &mut Context<'_, Self>) {
        let asking = self
            .workspace
            .menu
            .as_mut()
            .is_some_and(|menu| menu.confirm_delete.take().is_some());
        if asking {
            self.redraw_workspace(cx);
        }
    }

    /// Delete the saved layout at `index`. The menu stays open, its
    /// highlight on the entry that takes the row.
    pub(in crate::views::production) fn delete_saved_layout(
        &mut self,
        index: usize,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if state::delete_saved(&mut self.workspace.state, index).is_none() {
            return;
        }
        let count = commands(self.workspace.state.saved.len()).count();
        if let Some(menu) = self.workspace.menu.as_mut() {
            menu.confirm_delete = None;
            menu.highlighted = Some(entry_of_saved(index).min(count - 1));
        }
        self.workspace_changed(cx);
    }

    fn on_layout_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(menu) = self.workspace.menu else {
            return;
        };
        let keystroke = &event.keystroke;
        if self.workspace.rename.is_some() {
            // The keys the name field leaves, Space among them, are
            // typing: only Tab, which leaves the field, closes the menu.
            if keystroke.key == "tab" {
                cx.stop_propagation();
                self.dismiss_layout_menu(window, cx);
            }
            return;
        }
        if keystroke.modifiers.modified() && keystroke.key != "tab" {
            return;
        }
        let saved = self.workspace.state.saved.len();
        let count = commands(saved).count();
        let saved_here = saved_at_entry(menu.highlighted, saved);
        match keystroke.key.as_str() {
            "up" | "down" | "home" | "end" => {
                cx.stop_propagation();
                let next = step(menu.highlighted, &keystroke.key, count);
                if next != menu.highlighted || menu.confirm_delete.is_some() {
                    self.workspace.menu = Some(LayoutMenu {
                        highlighted: next,
                        confirm_delete: None,
                    });
                    self.redraw_workspace(cx);
                }
            }
            "enter" | "space" => {
                cx.stop_propagation();
                if let (Some(at), Some(asked)) = (saved_here, menu.confirm_delete) {
                    if at == asked {
                        self.delete_saved_layout(at, window, cx);
                        return;
                    }
                }
                let command = menu.highlighted.and_then(|at| commands(saved).nth(at));
                if let Some(command) = command {
                    self.run_layout_command(command, window, cx);
                }
            }
            "f2" => {
                if let Some(at) = saved_here {
                    cx.stop_propagation();
                    self.start_layout_rename(at, window, cx);
                }
            }
            "delete" | "backspace" => {
                if let Some(at) = saved_here {
                    cx.stop_propagation();
                    self.ask_delete_saved_layout(at, cx);
                }
            }
            "tab" => {
                cx.stop_propagation();
                self.dismiss_layout_menu(window, cx);
            }
            _ => {}
        }
    }

    fn hover_layout_entry(&mut self, index: usize, hovering: bool, cx: &mut Context<'_, Self>) {
        let Some(menu) = self.workspace.menu else {
            return;
        };
        let next = if hovering {
            Some(index)
        } else if menu.highlighted == Some(index) {
            None
        } else {
            return;
        };
        if next != menu.highlighted {
            self.workspace.menu = Some(LayoutMenu {
                highlighted: next,
                ..menu
            });
            self.redraw_workspace(cx);
        }
    }
}

#[cfg(test)]
impl Workspace {
    /// The saved layout whose name field is open, and the reason its last
    /// name was refused.
    pub(super) fn renaming(&self) -> Option<(usize, Option<SharedString>)> {
        self.rename
            .as_ref()
            .map(|rename| (rename.index, rename.error.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_list_reset_save_the_saved_layouts_then_the_dock() {
        let all: Vec<_> = commands(2).collect();
        assert_eq!(
            all,
            [
                MenuCommand::Reset,
                MenuCommand::Save,
                MenuCommand::Apply(0),
                MenuCommand::Apply(1),
                MenuCommand::LeftRail,
                MenuCommand::RightRail,
                MenuCommand::Dock,
            ]
        );
    }

    #[test]
    fn saved_layouts_follow_reset_and_save_in_the_entries() {
        assert_eq!(entry_of_saved(0), 2);
        assert_eq!(saved_at_entry(Some(2), 2), Some(0));
        assert_eq!(saved_at_entry(Some(3), 2), Some(1));
        assert_eq!(saved_at_entry(Some(4), 2), None, "the left rail");
        assert_eq!(saved_at_entry(Some(0), 2), None, "Reset");
        assert_eq!(saved_at_entry(Some(2), 0), None);
        assert_eq!(saved_at_entry(None, 2), None);
        for saved in 0..3 {
            assert_eq!(
                commands(saved).nth(entry_of_saved(saved.saturating_sub(1))),
                Some(if saved == 0 {
                    MenuCommand::LeftRail
                } else {
                    MenuCommand::Apply(saved - 1)
                })
            );
        }
    }

    #[test]
    fn the_highlight_moves_and_stops_at_the_ends() {
        assert_eq!(step(None, "down", 3), Some(0));
        assert_eq!(step(None, "up", 3), Some(2));
        assert_eq!(step(Some(2), "down", 3), Some(2));
        assert_eq!(step(Some(0), "up", 3), Some(0));
        assert_eq!(step(Some(1), "home", 3), Some(0));
        assert_eq!(step(Some(1), "end", 3), Some(2));
        assert_eq!(step(Some(1), "x", 3), Some(1));
        assert_eq!(step(None, "down", 0), None);
    }
}
