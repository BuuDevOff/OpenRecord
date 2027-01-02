//! The title bar of the window, drawn by the app in its theme (owner
//! request, 2026-12-13): the brand, the tabs and, on Windows, the
//! minimize, maximize and close buttons.
//!
//! On Windows the bar marks its areas for the system hit test with
//! [`WindowControlArea`]: the system then drags the window, snaps it,
//! maximizes it on a double-click and runs the three buttons, as it does
//! for its own caption. The buttons take no listener: GPUI hands a press
//! to the app first, and a listener that stopped it would keep the system
//! from acting. On macOS the system keeps its traffic lights, the bar
//! leaves room for them and moves the window itself. On Linux the
//! compositor keeps its own title bar for now; drawing the decorations
//! there (with their resize edges) is not done.

use std::sync::{Arc, OnceLock};

use gpui::{
    div, img, prelude::*, AnyElement, App, Div, FontWeight, Hsla, Image, MouseButton, Role,
    SharedString, Stateful, Window, WindowControlArea,
};

use crate::components::pointer_tooltip;
use crate::locale::{self, text, Key};
use crate::theme::Palette;
use crate::tokens::{self, font_size, px, radius, spacing, with_alpha};

/// The name of the app beside its logo: a name, the same in every
/// language.
const BRAND: &str = "Open Record";

/// Height of the bar, in logical pixels.
pub const HEIGHT: f32 = 44.0;
/// Width of a window button, as on Windows 11.
const BUTTON_WIDTH: f32 = 46.0;
/// Room the macOS traffic lights take on the left.
const TRAFFIC_LIGHTS: f32 = 78.0;
/// Below this window width the bar shows the logo alone.
const COMPACT_BELOW: f32 = 760.0;
/// Size of the button glyphs.
const GLYPH_SIZE: f32 = 10.0;

/// The glyphs of the window buttons, in the Windows icon font.
const MINIMIZE: &str = "\u{E921}";
const MAXIMIZE: &str = "\u{E922}";
const RESTORE: &str = "\u{E923}";
const CLOSE: &str = "\u{E8BB}";

/// Whether the bar draws the window buttons: on Windows only (see the
/// module documentation).
fn draws_buttons() -> bool {
    cfg!(target_os = "windows")
}

/// What `version` is called before it is stable, such as `beta.1`; empty
/// for a stable one. What follows `+` names a build, not a version.
pub(crate) fn stage_of(version: &str) -> &str {
    let version = version.split('+').next().unwrap_or_default();
    version.split_once('-').map_or("", |(_, stage)| stage)
}

/// The badge of the stage `version` is at.
pub(crate) fn stage_badge(version: &str) -> Option<Key> {
    let stage = stage_of(version);
    if stage.starts_with("alpha") {
        Some(Key::TitleBarAlpha)
    } else if stage.starts_with("beta") {
        Some(Key::TitleBarBeta)
    } else {
        None
    }
}

/// The bar: the brand around `logo` on the left, `tabs` on the right
/// then `tools` (the notification centre's button) before the window
/// buttons. `tools` must occlude the bar under it, so that a press on it
/// does not move the window.
pub fn title_bar(
    logo: &Arc<Image>,
    tabs: impl IntoElement,
    tools: impl IntoElement,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let compact = window.viewport_size().width < px(COMPACT_BELOW);
    let language = locale::language(cx);
    let mut brand = div()
        .flex()
        .items_center()
        .gap(px(spacing::S))
        .child(img(Arc::clone(logo)).flex_none().size(px(22.0)));
    if !compact {
        brand = brand
            .child(
                div()
                    .text_size(px(font_size::TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(BRAND),
            )
            .children(
                stage_badge(env!("CARGO_PKG_VERSION"))
                    .map(|badge| chip(text(badge, language), palette.border, palette)),
            )
            .children(cfg!(debug_assertions).then(|| {
                chip(
                    text(Key::TitleBarDeveloperMode, language),
                    palette.shared.accent_edge,
                    palette,
                )
            }));
    }
    let left = if cfg!(target_os = "macos") {
        TRAFFIC_LIGHTS
    } else {
        spacing::L
    };
    let mut bar = div()
        .id("title-bar")
        .debug_selector(|| "title-bar".to_owned())
        .flex_none()
        .w_full()
        .h(px(HEIGHT))
        .bg(palette.window_plate)
        .flex()
        .items_center()
        .child(
            drag_area("title-brand")
                .h_full()
                .pl(px(left))
                .pr(px(spacing::XL))
                .flex()
                .items_center()
                .child(brand),
        )
        .child(drag_area("title-space").flex_1().h_full())
        // The tabs sit at the foot of the bar: the space above and between
        // them moves the window, and a double-click there maximizes it, as
        // on the rest of the bar. Each tab occludes it, so a click on a tab
        // only picks the tab.
        .child(
            drag_area("title-tabs")
                .flex_none()
                .h_full()
                .flex()
                .items_end()
                .child(tabs),
        )
        .child(drag_area("title-tools-gap").w(px(spacing::M)).h_full())
        .child(div().flex_none().flex().items_center().child(tools));
    if draws_buttons() {
        bar = bar
            .child(drag_area("title-gap").w(px(spacing::M)).h_full())
            .child(window_buttons(palette, window, cx));
    } else {
        bar = bar.child(div().w(px(spacing::L)));
    }
    bar
}

/// `bar`, the title bar drawn from GPUI's cache, with its areas for the
/// system marked in every frame. A cached view keeps its hitboxes but not
/// its [`WindowControlArea`]s: without these the window could not be moved,
/// minimized, maximized or closed from the second frame on.
///
/// What moves the window is under the bar, where the tabs and the tools
/// occlude it. The buttons occlude what is under them, so their areas are
/// over the bar; they block nothing.
pub(crate) fn with_system_areas(bar: AnyElement) -> Div {
    let framed = div().relative().flex_none().w_full().h(px(HEIGHT));
    if !draws_buttons() {
        return framed.child(bar);
    }
    let over = |id: &'static str, area| {
        let button = div()
            .id(id)
            .window_control_area(area)
            .w(px(BUTTON_WIDTH))
            .h_full();
        #[cfg(test)]
        let button = button.debug_selector(|| id.to_owned());
        button
    };
    framed
        .child(drag_area("system-drag").absolute().inset_0())
        .child(bar)
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .flex()
                .child(over("system-minimize", WindowControlArea::Min))
                .child(over("system-maximize", WindowControlArea::Max))
                .child(over("system-close", WindowControlArea::Close)),
        )
}

/// Height of the bar of a panel's own window, in design pixels.
const PANEL_BAR_HEIGHT: f32 = 36.0;

/// The bar of a panel in a window of its own (ADR-0315): what the panel
/// is called on the left, then `tools` before the window buttons. `tools`
/// must occlude the bar under it, as those of [`title_bar`].
pub(crate) fn panel_bar(
    title: SharedString,
    tools: impl IntoElement,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let left = if cfg!(target_os = "macos") {
        TRAFFIC_LIGHTS
    } else {
        spacing::L
    };
    let bar = div()
        .id("panel-bar")
        .flex_none()
        .h(px(PANEL_BAR_HEIGHT))
        .bg(palette.window_plate)
        .flex()
        .items_center()
        .child(
            drag_area("panel-bar-title")
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .pl(px(left))
                .flex()
                .items_center()
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                ),
        )
        .child(div().flex_none().child(tools));
    if draws_buttons() {
        bar.child(drag_area("panel-bar-gap").w(px(spacing::XS)).h_full())
            .child(window_buttons(palette, window, cx))
    } else {
        bar.child(div().w(px(spacing::M)))
    }
}

/// The bar of the installer's window (ADR-0371), which keeps its size:
/// the brand, then the minimize and close buttons.
pub(crate) fn setup_bar(
    logo: &Arc<Image>,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let font = icon_font(cx);
    let language = locale::language(cx);
    let brand = drag_area("setup-bar-brand")
        .flex_1()
        .h_full()
        .pl(px(spacing::L))
        .flex()
        .items_center()
        .gap(px(spacing::S))
        .child(img(Arc::clone(logo)).flex_none().size(px(22.0)))
        .child(
            div()
                .text_size(px(font_size::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .child(BRAND),
        );
    div()
        .id("setup-bar")
        .flex_none()
        .h(px(HEIGHT))
        .bg(palette.window_plate)
        .flex()
        .items_center()
        .child(brand)
        .child(window_button(
            ("minimize", WindowControlArea::Min),
            (MINIMIZE, text(Key::TitleBarMinimize, language)),
            font,
            (palette.raised, palette.text),
            palette,
            window,
            cx,
        ))
        .child(window_button(
            ("close", WindowControlArea::Close),
            (CLOSE, text(Key::TitleBarClose, language)),
            font,
            (
                with_alpha(tokens::CLOSE_RED, 1.0),
                with_alpha(tokens::WHITE, 1.0),
            ),
            palette,
            window,
            cx,
        ))
}

/// A small badge next to the name: the release stage, and in debug
/// builds the developer mode.
fn chip(text: &'static str, edge: Hsla, palette: &Palette) -> Div {
    div()
        .flex_none()
        .px(px(6.0))
        .rounded(px(radius::SM))
        .border_1()
        .border_color(edge)
        .text_size(px(font_size::CAPTION))
        .text_color(palette.accent_text)
        .child(text)
}

/// An empty area of the bar that moves the window.
fn drag_area(id: &'static str) -> Stateful<Div> {
    let area = div().id(id).window_control_area(WindowControlArea::Drag);
    if !cfg!(target_os = "macos") {
        return area;
    }
    area.on_mouse_down(MouseButton::Left, |event, window, _| {
        if event.click_count >= 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

/// Minimize, maximize or restore, and close, flush with the top right
/// corner so that a pointer thrown there lands on Close.
fn window_buttons(palette: &Palette, window: &mut Window, cx: &mut App) -> Div {
    let font = icon_font(cx);
    let language = locale::language(cx);
    let name = |key: Key| text(key, language);
    let maximize = if window.is_maximized() {
        (RESTORE, name(Key::TitleBarRestore))
    } else {
        (MAXIMIZE, name(Key::TitleBarMaximize))
    };
    let close_hover = with_alpha(tokens::CLOSE_RED, 1.0);
    let white = with_alpha(tokens::WHITE, 1.0);
    div()
        .flex_none()
        .h_full()
        .flex()
        .child(window_button(
            ("minimize", WindowControlArea::Min),
            (MINIMIZE, name(Key::TitleBarMinimize)),
            font,
            (palette.raised, palette.text),
            palette,
            window,
            cx,
        ))
        .child(window_button(
            ("maximize", WindowControlArea::Max),
            maximize,
            font,
            (palette.raised, palette.text),
            palette,
            window,
            cx,
        ))
        .child(window_button(
            ("close", WindowControlArea::Close),
            (CLOSE, name(Key::TitleBarClose)),
            font,
            (close_hover, white),
            palette,
            window,
            cx,
        ))
}

/// One window button: `glyph` in the icon font, named `label` for
/// screen readers (the glyph is a private-use character that reads as
/// nothing) and in its tooltip, `hover` its background and glyph colours
/// under the pointer. It takes no focus: the system's own keys do what it
/// does.
fn window_button(
    (id, area): (&'static str, WindowControlArea),
    (glyph, label): (&'static str, &'static str),
    font: &'static str,
    (hover_bg, hover_text): (Hsla, Hsla),
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let button = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .window_control_area(area)
        .occlude()
        .w(px(BUTTON_WIDTH))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .font_family(font)
        .text_size(px(GLYPH_SIZE))
        .text_color(palette.text_muted)
        .hover(move |style| style.bg(hover_bg).text_color(hover_text))
        .child(glyph);
    #[cfg(test)]
    let button = button.debug_selector(|| id.to_owned());
    pointer_tooltip(button, (id, 0_usize), label, palette, window, cx)
}

/// The system font holding the window button glyphs: Segoe Fluent Icons
/// on Windows 11, Segoe MDL2 Assets on Windows 10.
fn icon_font(cx: &App) -> &'static str {
    static FONT: OnceLock<&'static str> = OnceLock::new();
    FONT.get_or_init(|| {
        let fluent = "Segoe Fluent Icons";
        if cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|name| name == fluent)
        {
            fluent
        } else {
            "Segoe MDL2 Assets"
        }
    })
}

#[cfg(test)]
mod tests {
    use gpui::{size, Context, Modifiers, Render, TestAppContext, VisualTestContext};

    use super::*;
    use crate::locale::{Language, Locale};
    use crate::theme::ThemeSettings;

    /// The three window buttons alone.
    struct Buttons;

    impl Render for Buttons {
        fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
            let palette = ThemeSettings::default().palette();
            div()
                .h(px(HEIGHT))
                .child(window_buttons(&palette, window, cx))
        }
    }

    /// The accessibility tree of the three buttons drawn with the
    /// system languages `system`.
    fn buttons_tree(system: &[&str]) -> String {
        let mut app = TestAppContext::single();
        app.set_global(Locale::from_system_tags(system));
        let window = app.open_window(size(px(480.0), px(120.0)), |_, _| Buttons);
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.simulate_accessibility_activation();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached")
    }

    #[test]
    fn the_window_buttons_are_named_for_screen_readers() {
        let tree = buttons_tree(&["en-US"]);
        for name in ["Minimize", "Maximize", "Close"] {
            assert!(
                tree.contains(&format!("\"label\": \"{name}\"")),
                "{name} is not named: {tree}"
            );
        }
    }

    #[test]
    fn the_window_buttons_are_named_in_the_language_of_the_interface() {
        let tree = buttons_tree(&["fr-FR"]);
        for name in ["Réduire", "Agrandir", "Fermer"] {
            assert!(
                tree.contains(&format!("\"label\": \"{name}\"")),
                "{name} is not named: {tree}"
            );
        }
        assert!(!tree.contains("\"label\": \"Close\""), "{tree}");
    }

    #[test]
    fn a_window_button_says_what_it_does_under_the_pointer() {
        let mut app = TestAppContext::single();
        app.set_global(Locale::from_system_tags(["fr-FR"]));
        let window = app.open_window(size(px(480.0), px(120.0)), |_, _| Buttons);
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.simulate_accessibility_activation();
        for (button, said) in [
            ("minimize", "Réduire"),
            ("maximize", "Agrandir"),
            ("close", "Fermer"),
        ] {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            let at = cx.debug_bounds(button).expect("drawn").center();
            cx.simulate_mouse_move(at, None, Modifiers::none());
            cx.run_until_parked();
            assert!(
                cx.debug_bounds("tooltip").is_none(),
                "{button}: not at once"
            );
            cx.executor().advance_clock(tokens::motion::TOOLTIP_DELAY);
            cx.run_until_parked();
            let bubble = cx.debug_bounds("tooltip").expect("the tooltip is drawn");
            assert!(bubble.contains(&gpui::point(at.x, bubble.center().y)));
            let tree = cx
                .update(|window, _| window.debug_a11y_tree_json())
                .expect("a screen reader is attached");
            // Once as the button's name, once in the bubble.
            assert_eq!(tree.matches(said).count(), 2, "{button}: {tree}");
        }
    }

    #[test]
    fn the_badge_follows_the_version() {
        for (version, badge) in [
            ("0.9.0-alpha.4", Some(Key::TitleBarAlpha)),
            ("1.0.0-beta.1", Some(Key::TitleBarBeta)),
            ("1.0.0-beta.1+build-alpha", Some(Key::TitleBarBeta)),
            ("1.0.0-rc.1", None),
            ("1.0.0", None),
        ] {
            assert_eq!(stage_badge(version), badge, "{version}");
        }
    }

    #[test]
    fn the_badges_and_restore_are_said_in_each_language() {
        let said = |key| {
            Language::ALL
                .into_iter()
                .map(|language| text(key, language))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            said(Key::TitleBarAlpha),
            ["alpha", "alpha", "alfa", "alfa", "Alpha", "альфа"]
        );
        assert_eq!(
            said(Key::TitleBarBeta),
            ["beta", "bêta", "beta", "beta", "Beta", "бета"]
        );
        assert_eq!(
            said(Key::TitleBarDeveloperMode),
            [
                "developer-mode",
                "mode-développeur",
                "modo-desenvolvedor",
                "modo-desarrollador",
                "Entwicklermodus",
                "режим-разработчика"
            ]
        );
        assert_eq!(
            said(Key::TitleBarRestore),
            [
                "Restore",
                "Restaurer",
                "Restaurar",
                "Restaurar",
                "Wiederherstellen",
                "Восстановить"
            ]
        );
    }
}
