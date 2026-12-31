//! A drop-down: one control showing the option chosen, which opens the
//! list of them all; and [`choice`], which picks between it and the
//! segmented control.
//!
//! A segmented control shows every option at once, which suits a few
//! short ones. Device names, buffer sizes or bitrates are many and long:
//! side by side they leave the panel they are in. [`choice`] draws the
//! segmented control while every option fits a narrow panel and a
//! drop-down otherwise, so a page states a choice and never its shape.
//!
//! The drop-down is one Tab stop. Closed, the arrow keys, Home and End
//! change the choice, as they do in the segmented control; Enter, Space
//! or a press opens the list. Open, the same keys move the highlight,
//! Enter or Space chooses, Escape or Tab closes it. What is open is kept
//! by the control itself, between the frames it is drawn in.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, canvas, deferred, div, point, prelude::*, App, Bounds, ClickEvent, ElementId,
    FocusHandle, FontWeight, KeyDownEvent, MouseDownEvent, Pixels, Role, ScrollHandle,
    SharedString, Window,
};

use super::focus_ring::focus_ring;
use super::icon::{chevron, icon, IconName};
use super::menu::{floating_room, menu_panel};
use super::segmented::{segment_for_key, segmented};
use super::OnChange;
use crate::theme::Palette;
use crate::tokens::{control, font_size, icon_size, line_height, px, radius, spacing};

/// The most options [`choice`] shows side by side.
const SEGMENTS: usize = 5;
/// The widest [`choice`] lets a segmented control grow, by the estimate
/// of [`segments_width`]: what a panel of the narrowest page column has.
const SEGMENTS_WIDTH: f32 = 380.0;
/// A generous width of one character of body text.
const CHARACTER: f32 = 7.5;
/// Narrowest and widest a closed drop-down is drawn; it gives way to its
/// row's width before the latter.
const MIN_WIDTH: f32 = 104.0;
const MAX_WIDTH: f32 = 360.0;
/// Height of an option in the list.
const OPTION_HEIGHT: f32 = control::MD;
/// Tallest the list is drawn before it scrolls.
const LIST_HEIGHT: f32 = 320.0;
/// Gap between the control and its list.
const LIST_OFFSET: f32 = 4.0;
/// Room the list keeps from the window's edges.
const LIST_MARGIN: f32 = 8.0;

/// About how wide a segmented control over `options` is.
fn segments_width(options: &[SharedString]) -> f32 {
    options
        .iter()
        .map(|label| {
            let characters = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
            f32::from(characters) * CHARACTER + 2.0 * (spacing::M + 2.0) + 2.0
        })
        .sum()
}

/// Whether `options` are few and short enough to stand side by side.
fn fits_segments(options: &[SharedString]) -> bool {
    options.len() <= SEGMENTS && segments_width(options) <= SEGMENTS_WIDTH
}

/// How a [`Choice`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Side by side while they fit, in a drop-down otherwise.
    Fitting,
    /// A drop-down, whatever the options.
    DropDown,
}

/// One option among several, as built by [`choice`] and [`select`].
#[derive(IntoElement)]
pub struct Choice {
    id: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    focus: FocusHandle,
    ringed: bool,
    palette: Palette,
    on_select: OnChange<usize>,
    label: Option<SharedString>,
    shape: Shape,
    fills: bool,
    listing: Option<Rc<Cell<bool>>>,
}

impl std::fmt::Debug for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Choice")
            .field("id", &self.id)
            .field("options", &self.options.len())
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl Choice {
    /// What a screen reader calls the choice.
    #[must_use]
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Set `listing` while the list is open. Whatever closes on a press
    /// outside it, and draws this control, lets that press close the list
    /// alone; it puts `listing` back to `false` each time it is drawn.
    #[must_use]
    pub fn telling(mut self, listing: Rc<Cell<bool>>) -> Self {
        self.listing = Some(listing);
        self
    }

    /// As a drop-down, as wide as its row whatever is chosen: for device
    /// names, one row under the other.
    #[must_use]
    pub fn filling(mut self) -> Self {
        self.fills = true;
        self
    }
}

/// A choice among `options`, with `selected` chosen: side by side when
/// they are few and short, in a drop-down otherwise. Picking another
/// option calls `on_select` with its index once. `focus` makes the
/// control a Tab stop; `ringed` draws the focus ring.
pub fn choice(
    id: impl Into<SharedString>,
    options: &[SharedString],
    selected: usize,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Choice {
    Choice {
        id: id.into(),
        options: options.to_vec(),
        selected,
        focus: focus.clone(),
        ringed,
        palette: *palette,
        on_select: on_select.clone(),
        label: None,
        shape: Shape::Fitting,
        fills: false,
        listing: None,
    }
}

/// [`choice`] always drawn as a drop-down: for lists that come from the
/// system, such as devices, whose shape should not change with what is
/// plugged in.
pub fn select(
    id: impl Into<SharedString>,
    options: &[SharedString],
    selected: usize,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_select: &OnChange<usize>,
) -> Choice {
    Choice {
        shape: Shape::DropDown,
        ..choice(id, options, selected, focus, ringed, palette, on_select)
    }
}

/// What a drop-down keeps between frames.
#[derive(Debug, Default)]
struct ListState {
    /// The option highlighted while the list is open.
    open: Option<usize>,
    scroll: ScrollHandle,
}

impl ListState {
    /// Open the list on `selected`, or close it.
    fn toggle(&mut self, selected: usize) {
        if self.open.take().is_none() {
            self.scroll.scroll_to_item(selected);
            self.open = Some(selected);
        }
    }
}

impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.shape == Shape::Fitting && fits_segments(&self.options) {
            let made = segmented(
                self.id,
                &self.options,
                self.selected,
                &self.focus,
                self.ringed,
                &self.palette,
                &self.on_select,
            );
            return match self.label {
                Some(label) => made.aria_label(label),
                None => made,
            }
            .into_any_element();
        }
        self.drop_down(window, cx).into_any_element()
    }
}

impl Choice {
    #[allow(clippy::too_many_lines)] // one control: its presses, its keys, its look
    fn drop_down(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        let count = self.options.len();
        let selected = self.selected;
        let shown = self.options.get(selected).cloned().unwrap_or_default();
        let state = window.use_keyed_state(
            ElementId::from(SharedString::from(format!("{}-state", self.id))),
            cx,
            |_, _| ListState::default(),
        );
        let open = state.read(cx).open;
        let trigger: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let measure = canvas(
            {
                let trigger = Rc::clone(&trigger);
                move |bounds, _, _| trigger.set(Some(bounds))
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let on_click = {
            let (state, on_select) = (state.clone(), self.on_select.clone());
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                // Enter and Space reach the control as a click: on an open
                // list they choose what is highlighted.
                let chosen = state.update(cx, |list, cx| {
                    let chosen = list
                        .open
                        .filter(|_| matches!(event, ClickEvent::Keyboard(_)));
                    list.toggle(selected);
                    cx.notify();
                    chosen
                });
                if let Some(index) = chosen.filter(|index| *index != selected) {
                    on_select(index, window, cx);
                }
            }
        };
        let on_key = {
            let (state, on_select) = (state.clone(), self.on_select.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let keystroke = &event.keystroke;
                let modifiers = keystroke.modifiers;
                let key = keystroke.key.as_str();
                let open = state.read(cx).open;
                if let Some(highlighted) = open {
                    if key == "escape" || key == "tab" {
                        if key == "escape" {
                            cx.stop_propagation();
                        }
                        state.update(cx, |list, cx| {
                            list.open = None;
                            cx.notify();
                        });
                        return;
                    }
                    if modifiers.modified() {
                        return;
                    }
                    if let Some(next) = segment_for_key(highlighted, count, key) {
                        cx.stop_propagation();
                        state.update(cx, |list, cx| {
                            list.open = Some(next);
                            list.scroll.scroll_to_item(next);
                            cx.notify();
                        });
                    }
                    return;
                }
                if modifiers.modified() {
                    return;
                }
                if let Some(next) = segment_for_key(selected, count, key) {
                    cx.stop_propagation();
                    if next != selected {
                        on_select(next, window, cx);
                    }
                }
            }
        };
        let hover = palette.raised;
        let mut control = div()
            .id(ElementId::from(self.id.clone()))
            .track_focus(&self.focus)
            .role(Role::ComboBox)
            .aria_value(shown.clone())
            .aria_expanded(open.is_some())
            .relative()
            .self_start()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .h(px(control::LG))
            .min_w(px(MIN_WIDTH))
            .px(px(spacing::M))
            .rounded(px(radius::MD))
            .bg(palette.well)
            .border_1()
            .border_color(palette.control_border)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .text_size(px(font_size::BODY))
            .line_height(px(line_height::BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.text)
            .on_click(on_click)
            .on_key_down(on_key)
            .child(measure)
            .child(div().flex_1().min_w_0().truncate().child(shown))
            .child(chevron(true, icon_size::SM, palette.text_muted));
        #[cfg(test)]
        {
            control = control.debug_selector(|| "select-control".to_owned());
        }
        if let Some(label) = &self.label {
            control = control.aria_label(label.clone());
        }
        if self.ringed {
            control = control.child(focus_ring(radius::MD, 1.0, &palette));
        }
        if let Some(highlighted) = open {
            if let Some(listing) = &self.listing {
                listing.set(true);
            }
            control = control.child(self.list(highlighted, &state, trigger, window, cx));
        }
        // As narrow as its row at most, and as MAX_WIDTH: each limit needs
        // an element of its own.
        let fills = self.fills;
        div().min_w_0().max_w_full().child(
            div()
                .flex()
                .when(!fills, |row| row.max_w(px(MAX_WIDTH)))
                .child(control.max_w_full().when(fills, Styled::flex_1)),
        )
    }

    /// The open list, floating under the control, or over it where there
    /// is no room under.
    fn list(
        &self,
        highlighted: usize,
        state: &gpui::Entity<ListState>,
        trigger: Rc<Cell<Option<Bounds<Pixels>>>>,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement {
        let palette = self.palette;
        let room = floating_room(window, LIST_MARGIN);
        let close = state.clone();
        let mut list = menu_panel(
            ElementId::from(SharedString::from(format!("{}-options", self.id))),
            self.label.clone().unwrap_or_default(),
            &palette,
        )
        .role(Role::ListBox)
        .w_auto()
        .min_w(px(MIN_WIDTH))
        .max_w(px(MAX_WIDTH).min(room.width))
        .max_h(px(LIST_HEIGHT).min(room.height))
        .overflow_y_scroll()
        .track_scroll(&state.read(cx).scroll)
        .cursor_default()
        .on_mouse_down_out(move |event: &MouseDownEvent, _, cx| {
            // A press on the control closes the list by its own click.
            if trigger
                .get()
                .is_some_and(|bounds| bounds.contains(&event.position))
            {
                return;
            }
            close.update(cx, |list, cx| {
                list.open = None;
                cx.notify();
            });
        });
        #[cfg(test)]
        {
            list = list.debug_selector(|| "select-list".to_owned());
        }
        let count = self.options.len();
        for (index, label) in self.options.iter().enumerate() {
            let chosen = index == self.selected;
            let (hovered, picked) = (state.clone(), state.clone());
            let on_select = self.on_select.clone();
            let mut row =
                div()
                    .id(ElementId::from((self.id.clone(), index)))
                    .role(Role::ListBoxOption)
                    .aria_label(label.clone())
                    .aria_selected(chosen)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(count)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing::S))
                    .h(px(OPTION_HEIGHT))
                    .px(px(spacing::S))
                    .rounded(px(radius::SM))
                    .cursor_pointer()
                    .text_color(palette.text)
                    .font_weight(FontWeight::NORMAL)
                    .on_hover(move |hovering: &bool, _, cx| {
                        if *hovering {
                            hovered.update(cx, |list, cx| {
                                if list.open.is_some_and(|at| at != index) {
                                    list.open = Some(index);
                                    cx.notify();
                                }
                            });
                        }
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        picked.update(cx, |list, cx| {
                            list.open = None;
                            cx.notify();
                        });
                        if !chosen {
                            on_select(index, window, cx);
                        }
                    })
                    .child(div().flex_none().w(px(icon_size::SM)).children(
                        chosen.then(|| icon(IconName::Check, icon_size::SM, palette.text)),
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(label.clone()));
            if index == highlighted {
                row = row.bg(palette.selected).aria_active_descendant();
            }
            #[cfg(test)]
            {
                row = row.debug_selector(move || format!("select-option-{index}"));
            }
            list = list.child(row);
        }
        div().absolute().top_full().left_0().child(
            deferred(
                anchored()
                    .offset(point(px(0.0), px(LIST_OFFSET)))
                    .snap_to_window_with_margin(px(LIST_MARGIN))
                    .child(list),
            )
            .with_priority(3),
        )
    }
}

#[cfg(test)]
#[path = "select_tests.rs"]
mod tests;
