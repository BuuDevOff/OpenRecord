//! The layout menu behind the Layout button of the transport bar: reset
//! the layout, save it, show a saved one, show or hide each rail, and move
//! the mixer to the other dock. The rails' entries repeat the transport
//! bar's buttons, which a narrow window leaves out.
//!
//! It opens above the button, takes the focus, and follows the keys of
//! the other menus: the arrows, Home and End move the highlight, Enter or
//! Space runs the entry, Escape and Tab close it and give the focus back
//! to the button. A press outside closes it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, deferred, div, point, prelude::*, Anchor, Bounds, Context, Div, FocusHandle,
    KeyDownEvent, MouseDownEvent, Pixels, SharedString, WeakEntity, Window,
};
use openrecord_application::ports::workspace::{MixerDock, MAX_SAVED_LAYOUTS};

use super::super::ProductionView;
use super::Workspace;
use crate::components::{menu_item, menu_panel, menu_section, menu_separator, MenuItemLook};
use crate::theme::Palette;
use crate::tokens::px;

/// Gap between the button and the menu.
const OFFSET: f32 = 6.0;
/// Room kept between the menu and the window's edges.
const WINDOW_MARGIN: f32 = 8.0;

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
        let full = self.names.len() >= MAX_SAVED_LAYOUTS;
        let dock = match self.dock {
            MixerDock::Bottom => "Dock the mixer on the right",
            MixerDock::Right => "Dock the mixer under the preview",
        };
        let on_key = production.clone();
        let on_out = production.clone();
        let button = Rc::clone(button);
        let mut panel = menu_panel("layout-menu", "Layout", palette)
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
                    view.close_layout_menu(window, cx);
                });
            });
        for (index, command) in commands(self.names.len()).enumerate() {
            let (label, hint): (SharedString, Option<SharedString>) = match command {
                MenuCommand::Reset => ("Reset layout".into(), None),
                MenuCommand::Save => (
                    "Save layout".into(),
                    full.then_some("Replaces the oldest".into()),
                ),
                MenuCommand::Apply(at) => (self.names[at].clone(), None),
                MenuCommand::LeftRail if self.left_shown => ("Hide the scenes panel".into(), None),
                MenuCommand::LeftRail => ("Show the scenes panel".into(), None),
                MenuCommand::RightRail if self.right_shown => {
                    ("Hide the channels panel".into(), None)
                }
                MenuCommand::RightRail => ("Show the channels panel".into(), None),
                MenuCommand::Dock => (dock.into(), None),
            };
            match command {
                MenuCommand::Apply(0) => {
                    panel = panel.child(menu_section("Saved layouts", palette));
                }
                MenuCommand::LeftRail => panel = panel.child(menu_separator(palette)),
                _ => {}
            }
            let look = MenuItemLook {
                label,
                shortcut: hint,
                disabled: None,
                highlighted: self.highlighted == Some(index),
            };
            let on_hover = production.clone();
            let on_click = production.clone();
            panel = panel.child(
                menu_item(("layout-menu-item", index), &look, palette)
                    .on_hover(move |hovering: &bool, _, cx| {
                        let _ = on_hover.update(cx, |view, cx| {
                            view.hover_layout_entry(index, *hovering, cx);
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let _ = on_click.update(cx, |view, cx| {
                            view.run_layout_command(command, window, cx);
                        });
                    }),
            );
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
}

impl ProductionView {
    /// Open the layout menu, or close it.
    pub(in crate::views::production) fn toggle_layout_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.workspace.menu.is_some() {
            self.close_layout_menu(window, cx);
            return;
        }
        self.workspace.menu = Some(LayoutMenu::default());
        let focus = self.workspace.focus.menu.clone();
        // The menu is drawn by the next frame; it takes the focus then.
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
        self.redraw_workspace(cx);
    }

    /// Close the layout menu and give the focus back to its button.
    /// Returns whether it was open.
    pub(in crate::views::production) fn close_layout_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if self.workspace.menu.take().is_none() {
            return false;
        }
        if self.workspace.focus.menu.is_focused(window) {
            self.workspace.focus.layout_button.focus(window, cx);
        }
        self.redraw_workspace(cx);
        true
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
        if keystroke.modifiers.modified() && keystroke.key != "tab" {
            return;
        }
        let count = commands(self.workspace.state.saved.len()).count();
        match keystroke.key.as_str() {
            "up" | "down" | "home" | "end" => {
                cx.stop_propagation();
                let next = step(menu.highlighted, &keystroke.key, count);
                if next != menu.highlighted {
                    self.workspace.menu = Some(LayoutMenu { highlighted: next });
                    self.redraw_workspace(cx);
                }
            }
            "enter" | "space" => {
                cx.stop_propagation();
                let command = menu
                    .highlighted
                    .and_then(|at| commands(self.workspace.state.saved.len()).nth(at));
                if let Some(command) = command {
                    self.run_layout_command(command, window, cx);
                }
            }
            "tab" => {
                cx.stop_propagation();
                self.close_layout_menu(window, cx);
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
            self.workspace.menu = Some(LayoutMenu { highlighted: next });
            self.redraw_workspace(cx);
        }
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
