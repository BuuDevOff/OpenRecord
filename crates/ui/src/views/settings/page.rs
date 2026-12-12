//! Building blocks of the Settings pages: the page column, its header,
//! notes, lists of facts, and keyboard focus for their controls.

use std::collections::HashMap;

use gpui::{
    div, prelude::*, App, Div, FocusHandle, FontWeight, KeyDownEvent, Role, SharedString, Stateful,
};

use super::SettingsView;
use crate::components::{glass_panel, section_header, OnChange};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Widest a page grows, so lines stay readable on wide windows.
pub(super) const MAX_WIDTH: f32 = 720.0;
/// Width of the keyboard focus ring.
const RING_WIDTH: f32 = 2.0;
/// Gap between a control's border and its focus ring.
const RING_GAP: f32 = 1.0;
/// Border width of the controls that take a ring.
pub(super) const CONTROL_BORDER: f32 = 1.0;
/// How far a focus ring reaches outside its control: containers that clip
/// leave this much room around their content.
pub(super) const RING_ROOM: f32 = RING_GAP + RING_WIDTH;

/// The column a page is laid out in.
pub(super) fn column() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::L))
        .w_full()
        .max_w(px(MAX_WIDTH))
}

/// The title of a page and the line that says what it covers.
pub(super) fn page_header(
    title: impl Into<SharedString>,
    summary: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .child(
            div()
                .text_size(px(font_size::HEADING))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(font_size::BODY))
                .text_color(palette.text_muted)
                .child(summary.into()),
        )
}

/// A page header with the page's main action on its right.
pub(super) fn header_with_action(header: Div, action: impl IntoElement) -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(spacing::L))
        .child(header.flex_1().min_w_0())
        .child(action)
}

/// A caption in faint text.
pub(super) fn note(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(text.into())
}

/// A message saying something failed, announced to screen readers.
pub(super) fn error_note(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(Role::Alert)
        .text_size(px(font_size::BODY))
        .text_color(palette.error_text)
        .child(text.into())
}

/// A panel titled `title` listing `facts`, one per line.
pub(super) fn fact_list(title: &'static str, facts: &[&'static str], palette: &Palette) -> Div {
    let mut list = div().flex().flex_col().gap(px(spacing::S));
    for fact in facts {
        list = list.child(
            div()
                .flex()
                .gap(px(spacing::S))
                .child(div().flex_none().text_color(palette.text_faint).child("•"))
                .child(div().flex_1().min_w_0().child(*fact)),
        );
    }
    glass_panel(palette)
        .child(section_header(title, None, palette))
        .child(list)
}

/// Focus handles of the controls of the Settings pages, kept between
/// frames so focus stays where it is. A handle is named by a kind and a
/// number (a destination identifier, a catalog index).
#[derive(Debug, Default)]
pub(super) struct FocusPool {
    handles: HashMap<(&'static str, u64), FocusHandle>,
}

impl FocusPool {
    /// The handle named `kind` and `index`, a tab stop, created on first
    /// use.
    pub(super) fn get(&mut self, kind: &'static str, index: u64, cx: &mut App) -> FocusHandle {
        self.handles
            .entry((kind, index))
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// The handle named `kind` and `index`, if a control has used it.
    #[cfg(debug_assertions)]
    pub(super) fn existing(&self, kind: &str, index: u64) -> Option<FocusHandle> {
        self.handles
            .iter()
            .find(|((name, number), _)| *name == kind && *number == index)
            .map(|(_, handle)| handle.clone())
    }
}

impl SettingsView {
    /// `element` reachable with Tab, ringed while the keyboard has moved
    /// focus to it. `radius` is its corner radius. GPUI turns Enter and
    /// Space on a focused element into a click, so its click handler
    /// serves the keyboard too.
    pub(super) fn focusable(
        &self,
        element: Stateful<Div>,
        focus: &FocusHandle,
        radius: f32,
        palette: &Palette,
    ) -> Stateful<Div> {
        self.ringed(
            element.track_focus(focus),
            focus,
            radius,
            CONTROL_BORDER,
            palette,
        )
    }

    /// `choices`, a segmented control showing option `selected` of
    /// `count`, made one Tab stop and ringed like the other controls.
    /// Left and Up pick the option before, Right and Down the one after,
    /// as in a radio group; picking calls `on_select`. The shared
    /// segmented control takes no keyboard focus of its own.
    pub(super) fn choice_group(
        &self,
        id: &'static str,
        choices: Div,
        (selected, count): (usize, usize),
        focus: &FocusHandle,
        palette: &Palette,
        on_select: OnChange<usize>,
    ) -> Stateful<Div> {
        let group = div()
            .id(id)
            .self_start()
            .role(Role::RadioGroup)
            .track_focus(focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                if keystroke.modifiers.modified() {
                    return;
                }
                let target = match keystroke.key.as_str() {
                    "left" | "up" => selected.checked_sub(1),
                    "right" | "down" => Some(selected + 1).filter(|next| *next < count),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(index) = target {
                    on_select(index, window, cx);
                }
            })
            .child(choices);
        // The well of the segmented control draws its own border, inside
        // this group.
        self.ringed(group, focus, radius::MD, 0.0, palette)
    }

    /// `element` with a focus ring while the keyboard has moved focus to
    /// `focus`. `border` is the width of the element's own border.
    fn ringed(
        &self,
        element: Stateful<Div>,
        focus: &FocusHandle,
        radius: f32,
        border: f32,
        palette: &Palette,
    ) -> Stateful<Div> {
        if self.visible_focus.as_ref() == Some(focus) {
            element
                .relative()
                .child(focus_ring(radius, border, palette))
        } else {
            element
        }
    }
}

/// The keyboard focus ring of a control with corner radius `radius`: a
/// band in the focus colour just outside its border, concentric with its
/// corners. It is a child laid over the control rather than a style: a
/// border colour alone barely changes on a primary button or a switch
/// that is on, whose border is violet already, and a spread shadow would
/// show through translucent glass. `border` is the width of the control's
/// own border.
pub(super) fn focus_ring(radius: f32, border: f32, palette: &Palette) -> Div {
    // Offsets count from inside the control's border.
    let outset = px(-(border + RING_ROOM));
    div()
        .absolute()
        .top(outset)
        .left(outset)
        .right(outset)
        .bottom(outset)
        .rounded(px(radius + RING_ROOM))
        .border_2()
        .border_color(palette.focus_ring)
}
