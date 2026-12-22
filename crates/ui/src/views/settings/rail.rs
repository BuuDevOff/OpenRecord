//! The category rail on the left of the Settings tab: one row per
//! category, the selected one raised and marked by a vertical streak of
//! violet light, like the active tab. With the rail focused, Up and Down
//! move through the categories and Home and End jump to the ends.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnimationExt, BoxShadow, Div, ElementId,
    FocusHandle, FontWeight, Hsla, KeyDownEvent, Role,
};

use super::category::SettingsCategory;
use super::page::CONTROL_BORDER;
use crate::components::{focus_ring, glass_panel, motion, OnChange};
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Width of the rail.
pub(super) const WIDTH: f32 = 208.0;
/// Height of a row.
const ROW_HEIGHT: f32 = 32.0;
/// Gap between rows.
const ROW_GAP: f32 = 2.0;
/// How far the streak stops short of the top and bottom of its row.
const STREAK_INSET: f32 = 7.0;

/// The category a key moves the selection to, or `None` for keys the rail
/// ignores.
pub(super) fn category_for_key(current: SettingsCategory, key: &str) -> Option<SettingsCategory> {
    match key {
        "up" => Some(current.prev()),
        "down" => Some(current.next()),
        "home" => Some(SettingsCategory::FIRST),
        "end" => Some(SettingsCategory::LAST),
        _ => None,
    }
}

/// The rail, with `selected` highlighted, ringed if `ringed`. Picking a
/// category, by click or key, calls `on_select`.
pub(super) fn rail(
    selected: SettingsCategory,
    focus: &FocusHandle,
    ringed: bool,
    palette: &Palette,
    on_select: &OnChange<SettingsCategory>,
    language: Language,
) -> impl IntoElement {
    let on_key = on_select.clone();
    let mut rail = glass_panel(palette)
        .id("settings-rail")
        .role(Role::TabList)
        .aria_label(text(Key::SettingsRail, language))
        .track_focus(focus)
        // It fills the column under the search field.
        .flex_1()
        .min_h_0()
        .w(px(WIDTH))
        .gap(px(ROW_GAP))
        .p(px(spacing::S))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            if let Some(next) = category_for_key(selected, &event.keystroke.key) {
                cx.stop_propagation();
                if next != selected {
                    on_key(next, window, cx);
                }
            }
        });
    for category in SettingsCategory::ALL {
        rail = rail.child(row(
            category,
            category == selected,
            palette,
            on_select,
            language,
        ));
    }
    if ringed {
        rail = rail.child(focus_ring(radius::LG, CONTROL_BORDER, palette));
    }
    rail
}

/// One row of the rail.
fn row(
    category: SettingsCategory,
    is_selected: bool,
    palette: &Palette,
    on_select: &OnChange<SettingsCategory>,
    language: Language,
) -> impl IntoElement {
    let on_select = on_select.clone();
    let row = div()
        .id(ElementId::named_usize("settings-category", category.index()))
        .role(Role::Tab)
        .aria_label(category.label_in(language))
        .aria_selected(is_selected)
        .relative()
        .flex()
        .items_center()
        .h(px(ROW_HEIGHT))
        .px(px(spacing::M))
        .rounded(px(radius::MD))
        .text_size(px(font_size::BODY))
        // One weight for every state, so selecting never shifts the text.
        .font_weight(FontWeight::MEDIUM)
        .on_click(move |_, window, cx| on_select(category, window, cx))
        .child(category.label_in(language));
    if is_selected {
        // The highlight fades in and the streak grows from its middle when
        // the category is picked.
        let selected = palette.selected;
        let streak = streak(palette).with_animation(
            ("settings-streak", category.index()),
            motion::entrance(motion::ENTER),
            |streak, at| {
                let inset = STREAK_INSET + (1.0 - at) * (ROW_HEIGHT / 2.0 - STREAK_INSET);
                streak.top(px(inset)).bottom(px(inset))
            },
        );
        row.text_color(palette.text)
            .child(streak)
            .with_animation(
                ("settings-pick", category.index()),
                motion::entrance(motion::ENTER),
                move |row, at| row.bg(selected.opacity(at)),
            )
            .into_any_element()
    } else {
        let (text, hover) = (palette.text, palette.raised);
        row.cursor_pointer()
            .text_color(palette.text_muted)
            .hover(move |style| style.text_color(text).bg(hover))
            .into_any_element()
    }
}

/// A 2 px vertical streak of light along the left edge of the selected
/// row, brightest at its centre: the active tab's underline, turned
/// upright.
fn streak(palette: &Palette) -> Div {
    let core = palette.shared.accent_hover;
    let faded = Hsla { a: 0.0, ..core };
    let half = |from: Hsla, to: Hsla| {
        div().flex_1().w_full().bg(linear_gradient(
            180.0,
            linear_color_stop(from, 0.0),
            linear_color_stop(to, 1.0),
        ))
    };
    div()
        .absolute()
        .left_0()
        .top(px(STREAK_INSET))
        .bottom(px(STREAK_INSET))
        .w(px(2.0))
        .flex()
        .flex_col()
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
            .blur_radius(palette.shared.glow_radius)])
        .child(half(faded, core))
        .child(half(core, faded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_keys_move_through_the_rail_and_stop_at_its_ends() {
        use SettingsCategory::{Accounts, Appearance, Destinations, General, Updates};
        assert_eq!(category_for_key(Accounts, "down"), Some(Destinations));
        assert_eq!(category_for_key(Accounts, "up"), Some(Appearance));
        assert_eq!(category_for_key(Appearance, "up"), Some(General));
        assert_eq!(category_for_key(General, "up"), Some(General));
        assert_eq!(category_for_key(Updates, "down"), Some(Updates));
        assert_eq!(category_for_key(Destinations, "home"), Some(General));
        assert_eq!(category_for_key(Destinations, "end"), Some(Updates));
        assert_eq!(category_for_key(Destinations, "left"), None);
        assert_eq!(category_for_key(Destinations, "tab"), None);
        assert_eq!(category_for_key(Destinations, "a"), None);
    }
}
