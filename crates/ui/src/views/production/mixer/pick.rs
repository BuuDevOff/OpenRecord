//! The menus of the audio devices in the mixer (ADR-0427): a list of
//! choices under titles, opened from a strip, from the listening line or
//! from the header's Add button, all three alike.
//!
//! What can be chosen is listed when the menu opens, on the background
//! executor: until then the menu says it is reading. The arrow keys, Home
//! and End move the highlight, Enter or Space chooses, Escape or Tab
//! closes the menu and gives the focus back to its button.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, Anchor, App, Bounds, ClickEvent, Context,
    Div, FocusHandle, KeyDownEvent, MouseDownEvent, Pixels, Role, ScrollHandle, SharedString,
    Toggled, Window,
};

use crate::components::{
    floating_room, icon, menu_caption, menu_item, menu_panel, menu_section, menu_separator,
    IconName, MenuItemLook,
};
use crate::theme::Palette;
use crate::tokens::{icon_size, px, spacing};

/// Width of a menu: the name of a device, and that it is not connected.
const WIDTH: f32 = 320.0;
/// Gap between the button and its menu.
const OFFSET: f32 = 4.0;
/// Room the menu keeps from the window's edges.
const MARGIN: f32 = 8.0;
/// Highest a menu is before it scrolls: a computer may have many devices.
const MAX_HEIGHT: f32 = 420.0;

/// Where a menu's button was laid out in the last frame: a press on it is
/// left to its own click, which closes the menu.
pub(super) type ButtonBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

/// A line of a menu.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Line<A> {
    /// The title of the lines under it.
    Section(SharedString),
    /// A sentence, such as why there is nothing to choose.
    Note(SharedString),
    /// A thin line between two groups.
    Separator,
    /// A choice.
    Pick(Pick<A>),
}

/// A choice of a menu.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pick<A> {
    /// What it says.
    pub(super) label: SharedString,
    /// Whether it is the one in use; `None` for an action.
    pub(super) checked: Option<bool>,
    /// Why it cannot be chosen.
    pub(super) disabled: Option<SharedString>,
    /// What it does.
    pub(super) action: A,
}

impl<A> Line<A> {
    /// A choice among others, `checked` when it is the one in use.
    pub(super) fn choice(label: impl Into<SharedString>, checked: bool, action: A) -> Self {
        Self::Pick(Pick {
            label: label.into(),
            checked: Some(checked),
            disabled: None,
            action,
        })
    }

    /// An action.
    pub(super) fn act(label: impl Into<SharedString>, action: A) -> Self {
        Self::Pick(Pick {
            label: label.into(),
            checked: None,
            disabled: None,
            action,
        })
    }

    fn pick(&self) -> Option<&Pick<A>> {
        match self {
            Self::Pick(pick) => Some(pick),
            _ => None,
        }
    }
}

/// What a key or a press did to an open menu.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Did<A> {
    /// The highlight moved, or a choice that cannot be made was pressed.
    Stayed,
    /// The menu closes; the focus goes back to its button.
    Closed,
    /// This is done, and the menu closes.
    Chose(A),
}

/// An open menu.
pub(super) struct PickMenu<A> {
    lines: Vec<Line<A>>,
    /// The highlighted line, a [`Line::Pick`] while there is one.
    highlighted: usize,
    /// The keyboard or the pointer moved the highlight: lines that come
    /// later leave it where it is.
    moved: bool,
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
}

impl<A: Clone + PartialEq + 'static> PickMenu<A> {
    /// A menu of `lines`, the choice in use highlighted.
    pub(super) fn new(lines: Vec<Line<A>>, cx: &mut App) -> Self {
        let mut menu = Self {
            lines: Vec::new(),
            highlighted: 0,
            moved: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        };
        menu.set(lines);
        menu
    }

    /// Show `lines` instead, once they are read.
    pub(super) fn set(&mut self, lines: Vec<Line<A>>) {
        let kept = self.moved.then(|| self.current().cloned()).flatten();
        let at = |wanted: &dyn Fn(&Pick<A>) -> bool| {
            lines
                .iter()
                .position(|line| line.pick().is_some_and(wanted))
        };
        self.highlighted = kept
            .and_then(|kept| at(&|pick| pick.action == kept.action))
            .or_else(|| at(&|pick| pick.checked == Some(true)))
            .or_else(|| at(&|_| true))
            .unwrap_or(0);
        self.lines = lines;
    }

    fn current(&self) -> Option<&Pick<A>> {
        self.lines.get(self.highlighted).and_then(Line::pick)
    }

    /// The lines shown.
    #[cfg(test)]
    pub(super) fn lines(&self) -> &[Line<A>] {
        &self.lines
    }

    /// The highlight goes to the next pick in the direction of `key`.
    fn step(&mut self, key: &str) -> bool {
        let picks: Vec<usize> = (0..self.lines.len())
            .filter(|index| self.lines[*index].pick().is_some())
            .collect();
        let Some(last) = picks.len().checked_sub(1) else {
            return false;
        };
        let now = picks
            .iter()
            .position(|index| *index == self.highlighted)
            .unwrap_or(0);
        let next = match key {
            "down" => (now + 1).min(last),
            "up" => now.saturating_sub(1),
            "home" => 0,
            "end" => last,
            _ => return false,
        };
        self.highlighted = picks[next];
        self.moved = true;
        self.scroll.scroll_to_item(self.highlighted);
        true
    }

    /// What `key` does, or `None` for a key the menu does not take.
    pub(super) fn key(&mut self, key: &str) -> Option<Did<A>> {
        match key {
            "escape" | "tab" => Some(Did::Closed),
            "enter" | "space" => Some(self.choose(self.highlighted)),
            _ => self.step(key).then_some(Did::Stayed),
        }
    }

    /// What a press on line `index` does.
    fn choose(&self, index: usize) -> Did<A> {
        match self.lines.get(index).and_then(Line::pick) {
            Some(pick) if pick.disabled.is_none() => Did::Chose(pick.action.clone()),
            _ => Did::Stayed,
        }
    }

    /// The menu named `name`, floating over or under its button at
    /// `button`, on the side with more room. `did` gets what a key or a press did;
    /// `None` when a press outside closes the menu, the focus staying
    /// where that press put it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render<V: 'static>(
        &self,
        selector: &'static str,
        name: &'static str,
        button: &ButtonBounds,
        palette: &Palette,
        window: &Window,
        cx: &mut Context<'_, V>,
        menu_of: fn(&mut V) -> Option<&mut Self>,
        did: fn(&mut V, Option<Did<A>>, &mut Window, &mut Context<'_, V>),
    ) -> Div {
        let button = Rc::clone(button);
        let middle = window.viewport_size().height / 2.0;
        let up = button.get().is_none_or(|button| button.center().y > middle);
        let room = floating_room(window, MARGIN).height.min(px(MAX_HEIGHT));
        let mut panel = menu_panel(selector, name, palette)
            .debug_selector(move || selector.to_owned())
            .w(px(WIDTH))
            .max_h(room)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                let done = menu_of(view).and_then(|menu| menu.key(event.keystroke.key.as_str()));
                if done.is_some() {
                    did(view, done, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let on_button = button
                        .get()
                        .is_some_and(|button| button.contains(&event.position));
                    if !on_button {
                        did(view, None, window, cx);
                    }
                }),
            );
        for (index, line) in self.lines.iter().enumerate() {
            panel = match line {
                Line::Section(title) => panel.child(menu_section(title.clone(), palette)),
                Line::Note(text) => panel.child(menu_caption(text.clone(), palette)),
                Line::Separator => panel.child(menu_separator(palette)),
                Line::Pick(pick) => {
                    let look = MenuItemLook {
                        label: pick.label.clone(),
                        shortcut: None,
                        disabled: pick.disabled.clone(),
                        highlighted: self.highlighted == index,
                    };
                    let item = menu_item((selector, index), &look, palette)
                        .debug_selector(move || format!("{selector}-{index}"))
                        .on_hover(cx.listener(move |view, hovering: &bool, _, cx| {
                            let Some(menu) = menu_of(view).filter(|_| *hovering) else {
                                return;
                            };
                            if menu.highlighted != index {
                                menu.highlighted = index;
                                menu.moved = true;
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                            let done = menu_of(view).map(|menu| menu.choose(index));
                            if done.is_some() {
                                did(view, done, window, cx);
                            }
                        }));
                    panel.child(match pick.checked {
                        Some(checked) => item
                            .role(Role::MenuItemRadio)
                            .aria_toggled(if checked {
                                Toggled::True
                            } else {
                                Toggled::False
                            })
                            .pr(px(spacing::XL + spacing::XS))
                            .when(checked, |item| item.child(tick(palette))),
                        None => item.role(Role::MenuItem),
                    })
                }
            };
        }
        let (corner, gap) = if up {
            (Anchor::BottomLeft, -OFFSET)
        } else {
            (Anchor::TopLeft, OFFSET)
        };
        let place = div().absolute().left_0();
        let place = if up { place.top_0() } else { place.bottom_0() };
        place.child(
            deferred(
                anchored()
                    .anchor(corner)
                    .offset(point(px(0.0), px(gap)))
                    .snap_to_window_with_margin(px(MARGIN))
                    .child(panel),
            )
            .with_priority(2),
        )
    }
}

/// The mark of the choice in use.
fn tick(palette: &Palette) -> Div {
    div()
        .absolute()
        .right(px(spacing::S))
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .child(icon(IconName::Check, icon_size::SM, palette.accent_text))
}

/// A layer that notes where a menu's button is laid out.
pub(super) fn note_bounds(button: &ButtonBounds) -> impl IntoElement {
    let button = Rc::clone(button);
    canvas(
        move |laid_out, _, _| button.set(Some(laid_out)),
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}
