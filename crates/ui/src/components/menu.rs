//! Menus: a floating glass panel of commands, for context menus and the
//! menus behind quiet buttons.
//!
//! GPUI 0.3 has no menu widget and no per-element native context menu
//! (only the application menu bar and the dock menu), so a view builds
//! its menus from these pieces and floats them with `deferred` and
//! `anchored`. The view owns what is open and which entry is
//! highlighted; these functions only draw.
//!
//! A disabled entry stays readable and says why under its label, as
//! disabled controls do elsewhere (`docs/design/visual-direction.md`).

use gpui::{
    div, prelude::*, size, BoxShadow, Div, ElementId, FontWeight, Hsla, Pixels, Role, SharedString,
    Size, Stateful, Window,
};

use super::panel::rim;
use crate::locale::{self, fill, Key};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Width of a menu, in logical pixels.
const MENU_WIDTH: f32 = 248.0;
/// Height of a one-line menu entry.
const MENU_ITEM_HEIGHT: f32 = 28.0;
/// Line box of the text of an entry: even, so it centres on a whole pixel
/// in the 28 px entry (see `GHOST_LINE_HEIGHT`).
const LINE_HEIGHT: f32 = 20.0;
/// Height of a section label.
const SECTION_HEIGHT: f32 = 24.0;

/// The fill of a menu: the strong panel tone laid over the window tone
/// made opaque. A menu floats over other text, so nothing may show
/// through it, whatever the window's opacity.
pub fn menu_fill(palette: &Palette) -> Hsla {
    Hsla {
        a: 1.0,
        ..palette.window
    }
    .blend(palette.panel_strong)
}

/// The floating panel holding a menu's entries, opaque. It blocks the
/// pointer from what lies under it. The caller adds the entries, focus, keyboard
/// handling and `on_mouse_down_out`.
pub fn menu_panel(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let lift = BoxShadow::new(px(0.0), px(8.0), palette.shared.drop).blur_radius(px(24.0));
    div()
        .id(id)
        .role(Role::Menu)
        .aria_label(label)
        .occlude()
        .w(px(MENU_WIDTH))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .p(px(spacing::XS))
        .rounded(px(radius::MD))
        .bg(menu_fill(palette))
        .border_1()
        .border_color(palette.border)
        .shadow(vec![rim(palette.specular), lift])
        .text_size(px(font_size::BODY))
        .line_height(px(LINE_HEIGHT))
}

/// The largest what floats in `window` can be drawn, `margin` away from
/// each edge: a panel's own window (ADR-0315) can be smaller than what
/// opens in it, which then scrolls.
pub fn floating_room(window: &Window, margin: f32) -> Size<Pixels> {
    let viewport = window.viewport_size();
    let edges = px(2.0 * margin);
    size(
        (viewport.width - edges).max(px(0.0)),
        (viewport.height - edges).max(px(0.0)),
    )
}

/// What one entry shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItemLook {
    /// What the entry does, in sentence case.
    pub label: SharedString,
    /// Its shortcut as the user reads it, such as `Ctrl+Z`.
    pub shortcut: Option<SharedString>,
    /// Why it is unavailable; `None` when it is available.
    pub disabled: Option<SharedString>,
    /// Whether the pointer or the keyboard is on it.
    pub highlighted: bool,
}

/// One entry of a menu. The caller attaches the click and hover handlers
/// to an available entry, and none to a disabled one.
pub fn menu_item(
    id: impl Into<ElementId>,
    look: &MenuItemLook,
    palette: &Palette,
) -> Stateful<Div> {
    let available = look.disabled.is_none();
    let label_color = if available {
        palette.text
    } else {
        palette.text_faint
    };
    // Faint text drops under 4.5:1 on the selected fill in Light Glass.
    let hint_color = if look.highlighted {
        palette.text_muted
    } else {
        palette.text_faint
    };
    let mut line = div()
        .flex()
        .items_center()
        .gap(px(spacing::S))
        .h(px(MENU_ITEM_HEIGHT))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_color(label_color)
                .child(look.label.clone()),
        );
    if let Some(shortcut) = &look.shortcut {
        line = line.child(
            div()
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .text_color(hint_color)
                .child(shortcut.clone()),
        );
    }
    // The caller sets `aria_keyshortcuts`, which names keys differently
    // from the label shown.
    let mut item = div()
        .id(id)
        .role(Role::MenuItem)
        .aria_label(look.label.clone())
        .flex()
        .flex_col()
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .font_weight(FontWeight::NORMAL)
        .child(line);
    if let Some(reason) = &look.disabled {
        item = item
            .aria_description(fill(
                Key::MenuUnavailable,
                locale::current(),
                &[("reason", reason.as_ref())],
            ))
            .pb(px(spacing::XS + 2.0))
            .child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(16.0))
                    .text_color(palette.text_faint)
                    .child(reason.clone()),
            );
    } else {
        item = item.cursor_pointer();
    }
    if look.highlighted {
        item.bg(palette.selected)
    } else {
        item
    }
}

/// A thin line between groups of entries.
pub fn menu_separator(palette: &Palette) -> Div {
    div()
        .flex_none()
        .h(px(1.0))
        .mx(px(spacing::S))
        .my(px(spacing::XS - 2.0))
        .bg(palette.border)
}

/// The title of a group of entries.
pub fn menu_section(title: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_end()
        .h(px(SECTION_HEIGHT))
        .px(px(spacing::S))
        .pb(px(2.0))
        .text_size(px(font_size::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.text_muted)
        .child(title.into())
}

/// A note at the end of a menu, in faint caption text.
pub fn menu_caption(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex_none()
        .px(px(spacing::S))
        .py(px(spacing::XS))
        .text_size(px(font_size::CAPTION))
        .line_height(px(16.0))
        .text_color(palette.text_faint)
        .child(text.into())
}

#[cfg(test)]
mod tests {
    use gpui::{size, Context, Render, TestAppContext, VisualTestContext, Window};

    use super::*;
    use crate::locale::{Language, LanguageChoice};
    use crate::theme::{ThemeKind, ThemeSettings};

    /// One disabled entry alone.
    struct Disabled;

    impl Render for Disabled {
        fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
            let look = MenuItemLook {
                label: "Export".into(),
                shortcut: None,
                disabled: Some("aucune scène".into()),
                highlighted: false,
            };
            div().child(menu_item(
                "entry",
                &look,
                &ThemeSettings::default().palette(),
            ))
        }
    }

    #[test]
    fn a_disabled_entry_says_why_in_the_language_of_the_interface() {
        let mut app = TestAppContext::single();
        let window = app.open_window(size(px(320.0), px(120.0)), |_, _| Disabled);
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::French), cx));
        cx.simulate_accessibility_activation();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached");
        assert!(
            tree.contains("Indisponible\u{a0}: aucune scène"),
            "not said in French: {tree}"
        );
        cx.update(|_, cx| locale::choose(LanguageChoice::Fixed(Language::English), cx));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached");
        assert!(tree.contains("Unavailable: aucune scène"), "{tree}");
    }

    #[test]
    fn menus_are_opaque_in_every_theme() {
        for theme in [ThemeKind::DarkGlass, ThemeKind::LightGlass] {
            let settings = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            };
            let fill = menu_fill(&settings.palette());
            assert!((fill.a - 1.0).abs() < f32::EPSILON, "{theme:?}");
        }
    }
}
