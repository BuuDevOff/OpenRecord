//! The category rail on the left of the Settings tab: one row per
//! category, in four groups, each with its icon. A raised plate with a
//! vertical streak of violet light lies under the selected one and glides
//! to the next on a spring, or lands at once with reduced motion. With
//! the rail focused, Up and Down move through the categories and Home and
//! End jump to the ends.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnimationExt, BoxShadow, Div, ElementId,
    FocusHandle, FontWeight, Hsla, KeyDownEvent, Role, SpringAnimation, Stateful,
};

use super::category::SettingsCategory;
use super::page::CONTROL_BORDER;
use crate::components::{focus_ring, glass_panel, icon, rim, OnChange};
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, motion, px, radius, spacing};

/// Width of the rail.
pub(super) const WIDTH: f32 = 208.0;
/// What the window holds above and below the rows.
const AROUND: f32 = 122.0;

/// The heights of the rows and of the gaps between them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rows {
    height: f32,
    gap: f32,
    /// Between two groups.
    group: f32,
}

impl Rows {
    const ROOMY: Self = Self {
        height: 32.0,
        gap: 2.0,
        group: 13.0,
    };

    /// The rows of a window `height` high: closer in a low one, so that
    /// every category shows. Under the lowest, the rail scrolls.
    fn in_window(height: f32) -> Self {
        let room = height - AROUND;
        if Self::ROOMY.end() <= room {
            return Self::ROOMY;
        }
        let close = Self {
            height: 0.0,
            gap: 1.0,
            group: 5.0,
        };
        #[allow(clippy::cast_precision_loss)]
        let count = SettingsCategory::ALL.len() as f32;
        Self {
            height: ((room - close.end()) / count).floor().clamp(24.0, 32.0),
            ..close
        }
    }

    /// How far the row of `category` is from the top of the rows.
    fn top(self, category: SettingsCategory) -> f32 {
        SettingsCategory::ALL
            .into_iter()
            .take_while(|above| *above != category)
            .fold(0.0, |top, above| top + self.height + self.after(above))
    }

    /// The gap under the row of `category`.
    fn after(self, category: SettingsCategory) -> f32 {
        if category.next().starts_group() {
            self.group
        } else {
            self.gap
        }
    }

    /// The foot of the last row.
    fn end(self) -> f32 {
        self.top(SettingsCategory::LAST) + self.height
    }
}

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

/// The rail of a window `window_height` high, with `selected` highlighted,
/// ringed if `ringed`. Picking a category, by click or key, calls
/// `on_select`.
pub(super) fn rail(
    selected: SettingsCategory,
    window_height: f32,
    (focus, ringed): (&FocusHandle, bool),
    palette: &Palette,
    on_select: &OnChange<SettingsCategory>,
    language: Language,
) -> impl IntoElement {
    let on_key = on_select.clone();
    let sizes = Rows::in_window(window_height);
    let mut rows = div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .child(plate(selected, sizes, palette));
    for category in SettingsCategory::ALL {
        let row =
            row(category, category == selected, palette, on_select, language).h(px(sizes.height));
        rows = rows.child(if category == SettingsCategory::FIRST {
            row
        } else if category.starts_group() {
            row.mt(px(sizes.group))
        } else {
            row.mt(px(sizes.gap))
        });
    }
    let rail = glass_panel(palette)
        .id("settings-rail")
        .role(Role::TabList)
        .aria_label(text(Key::SettingsRail, language))
        .track_focus(focus)
        // It fills the column under the search field.
        .flex_1()
        .min_h_0()
        .w(px(WIDTH))
        .p(px(0.0))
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
        })
        .child(
            div()
                .id("settings-rail-rows")
                .size_full()
                .p(px(spacing::S))
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .child(rows),
        );
    if ringed {
        rail.child(focus_ring(radius::LG, CONTROL_BORDER, palette))
    } else {
        rail
    }
}

/// The plate under the selected row, gliding to it.
fn plate(selected: SettingsCategory, sizes: Rows, palette: &Palette) -> impl IntoElement {
    div()
        .absolute()
        .left_0()
        .right_0()
        .h(px(sizes.height))
        .rounded(px(radius::MD))
        .bg(palette.selected)
        .shadow(vec![rim(palette.specular)])
        .child(streak(palette))
        .with_spring(
            "settings-plate",
            SpringAnimation::new(motion::GLIDE).to(sizes.top(selected)),
            |plate, top: f32| plate.top(px(top)),
        )
}

/// One row of the rail.
fn row(
    category: SettingsCategory,
    is_selected: bool,
    palette: &Palette,
    on_select: &OnChange<SettingsCategory>,
    language: Language,
) -> Stateful<Div> {
    let on_select = on_select.clone();
    let mark = if is_selected {
        palette.shared.accent_hover
    } else {
        palette.text_muted
    };
    let row = div()
        .id(ElementId::named_usize("settings-category", category.index()))
        .role(Role::Tab)
        .aria_label(category.label_in(language))
        .aria_selected(is_selected)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(spacing::S + 2.0))
        .px(px(spacing::M))
        .rounded(px(radius::MD))
        .text_size(px(font_size::BODY))
        // One weight for every state, so selecting never shifts the text.
        .font_weight(FontWeight::MEDIUM)
        .on_click(move |_, window, cx| on_select(category, window, cx))
        .child(icon(category.icon(), icon_size::MD, mark))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(category.label_in(language)),
        );
    if is_selected {
        row.text_color(palette.text)
    } else {
        let (text, hover) = (palette.text, palette.raised);
        row.cursor_pointer()
            .text_color(palette.text_muted)
            .hover(move |style| style.text_color(text).bg(hover))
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
        use SettingsCategory::{Accounts, Appearance, Automation, Destinations, General, Updates};
        assert_eq!(category_for_key(Accounts, "down"), Some(Destinations));
        assert_eq!(category_for_key(Accounts, "up"), Some(Automation));
        assert_eq!(category_for_key(Appearance, "up"), Some(General));
        assert_eq!(category_for_key(General, "up"), Some(General));
        assert_eq!(category_for_key(Updates, "down"), Some(Updates));
        assert_eq!(category_for_key(Destinations, "home"), Some(General));
        assert_eq!(category_for_key(Destinations, "end"), Some(Updates));
        assert_eq!(category_for_key(Destinations, "left"), None);
        assert_eq!(category_for_key(Destinations, "tab"), None);
        assert_eq!(category_for_key(Destinations, "a"), None);
    }

    #[test]
    fn the_plate_lies_on_each_row_and_every_row_fits_a_low_window() {
        for height in [600.0, 640.0, 696.0, 720.0, 1_080.0] {
            let rows = Rows::in_window(height);
            assert!(rows.end() <= height - AROUND, "{height}: {rows:?}");
            assert!((24.0..=32.0).contains(&rows.height), "{height}: {rows:?}");
            assert!(rows.group > rows.gap);
            assert!(rows.top(SettingsCategory::FIRST).abs() < f32::EPSILON);
        }
        assert_eq!(Rows::in_window(900.0), Rows::ROOMY);
    }

    #[test]
    fn the_plate_glides_once_and_lands_at_once_with_reduced_motion() {
        use crate::components::headless;

        let palette = headless::palette();
        let (mut cx, host) = headless::open(SettingsCategory::General, move |at, _, _| {
            div()
                .relative()
                .child(plate(*at, Rows::ROOMY, &palette))
                .into_any_element()
        });
        let pick = |cx: &mut gpui::VisualTestContext, next| {
            host.update(cx, |host, cx| {
                host.state = next;
                cx.notify();
            });
        };
        assert_eq!(headless::frames(&mut cx, 30), 0, "nothing moves at rest");
        pick(&mut cx, SettingsCategory::Audio);
        assert!(headless::frames(&mut cx, 90) > 0, "the plate glides");
        assert_eq!(headless::frames(&mut cx, 60), 0, "and stops asking");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        headless::frames(&mut cx, 1);
        pick(&mut cx, SettingsCategory::General);
        assert_eq!(headless::frames(&mut cx, 60), 0, "reduced: no frame asked");
    }
}
