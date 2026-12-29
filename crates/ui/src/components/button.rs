//! Buttons: Primary, Secondary, Quiet and Danger, a large control each.
//!
//! Every button is glass with a specular line along its top edge and a
//! faint inner rim. Primary is lit violet with the fixed subtle glow;
//! Danger is lit red without it. Both keep white text above 4.5:1 on
//! every stop of their fill. Under the pointer a button brightens, pressed
//! it darkens.
//! A disabled button is dimmed and Enter or Space never clicks it, even
//! focused; the caller attaches no click handler to it, so the pointer
//! does nothing either.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, ElementId, FontWeight,
    Hsla, KeyDownEvent, Role, SharedString, Stateful,
};

use super::icon::{icon, IconName};
use super::panel::{halo, lift, rim};
use crate::theme::{Palette, Shared};
use crate::tokens::{
    control, elevation, font_size, glow, icon_size, line_height, px, radius, spacing, with_alpha,
    WHITE,
};

/// Button height: a large control.
const HEIGHT: f32 = control::LG;
/// Opacity of a disabled button.
const DISABLED_OPACITY: f32 = 0.45;

/// Visual weight of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Lit violet glass with the subtle glow: the main action of a view.
    Primary,
    /// Raised clear glass.
    Secondary,
    /// No fill until the pointer is over it: dismissals such as Cancel.
    Quiet,
    /// Lit red glass: an action that destroys something, once confirmed.
    Danger,
}

/// A button. The caller attaches `.on_click(...)`; a `disabled` button is
/// dimmed, shows no hover or pressed state, ignores Enter and Space, and
/// should get no click handler. Screen readers read `label` as its name.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    styled(id, kind, disabled, palette)
        .aria_label(label.clone())
        .px(px(spacing::L))
        .child(label)
}

/// [`button`] with the icon `glyph` before its label.
pub fn button_with_icon(
    id: impl Into<ElementId>,
    glyph: IconName,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let label = label.into();
    let glyph = icon(
        glyph,
        icon_size::for_control(HEIGHT),
        content_color(kind, palette),
    );
    styled(id, kind, disabled, palette)
        .aria_label(label.clone())
        .px(px(spacing::L))
        .child(glyph)
        .child(label)
}

/// A square button showing the icon `glyph` alone, for a bar short of
/// room. Its icon is its only content, so the caller gives it an
/// accessible name and a tooltip naming it.
pub fn icon_only_button(
    id: impl Into<ElementId>,
    glyph: IconName,
    kind: ButtonKind,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    styled(id, kind, disabled, palette)
        .w(px(HEIGHT))
        .child(icon(
            glyph,
            icon_size::for_control(HEIGHT),
            content_color(kind, palette),
        ))
}

/// The colour of the text and the icons on a button of `kind`, at rest.
pub fn content_color(kind: ButtonKind, palette: &Palette) -> Hsla {
    match kind {
        ButtonKind::Primary | ButtonKind::Danger => palette.shared.on_accent,
        ButtonKind::Secondary => palette.text,
        ButtonKind::Quiet => palette.text_muted,
    }
}

/// A button of `kind` with nothing in it yet.
fn styled(
    id: impl Into<ElementId>,
    kind: ButtonKind,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .role(Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS))
        .h(px(HEIGHT))
        .rounded(px(radius::MD))
        .border_1()
        .text_size(px(font_size::BODY))
        .line_height(px(line_height::BODY))
        .font_weight(FontWeight::MEDIUM);
    let shared = palette.shared;
    let styled = match kind {
        ButtonKind::Primary => lit(base, &Lit::accent(&shared), &shared, disabled),
        ButtonKind::Danger => lit(base, &Lit::danger(&shared), &shared, disabled),
        ButtonKind::Secondary => clear(base, palette, true, disabled),
        ButtonKind::Quiet => clear(base, palette, false, disabled),
    };
    finish(styled, disabled)
}

/// The fill of a lit button.
struct Lit {
    /// Upper stop at rest, and the whole fill under the pointer.
    top: Hsla,
    /// Lower stop at rest.
    bottom: Hsla,
    /// The fill while pressed.
    pressed: Hsla,
    /// The 1 px border.
    edge: Hsla,
    /// Whether the violet glow surrounds it.
    glows: bool,
}

impl Lit {
    /// Primary: violet 600 to 700.
    fn accent(shared: &Shared) -> Self {
        Self {
            top: shared.accent,
            bottom: shared.accent_bottom,
            pressed: shared.accent_bottom,
            edge: shared.accent_edge,
            glows: true,
        }
    }

    /// Danger: red 600 to 700.
    fn danger(shared: &Shared) -> Self {
        Self {
            top: shared.danger,
            bottom: shared.danger_bottom,
            pressed: shared.danger_pressed,
            edge: shared.danger_bottom,
            glows: false,
        }
    }
}

/// The specular line along the top edge of lit glass.
fn specular_edge(shared: &Shared) -> BoxShadow {
    BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset()
}

/// The faint 1 px rim just inside the border.
fn inner_rim() -> BoxShadow {
    BoxShadow::new(px(0.0), px(0.0), with_alpha(WHITE, 0.10))
        .spread_radius(px(1.0))
        .inset()
}

/// The shadows of a lit button: the specular top edge, the inner rim,
/// the drop shadow and, if it `glows`, the violet glow at its resting
/// level.
fn lit_shadows(shared: &Shared, glows: bool) -> Vec<BoxShadow> {
    let mut shadows = Vec::with_capacity(4);
    shadows.push(specular_edge(shared));
    shadows.push(inner_rim());
    shadows.push(lift(elevation::CONTROL));
    if glows {
        shadows.push(halo(shared, glow::REST));
    }
    shadows
}

/// A lit button: `fill` with white text. Under the pointer the fill turns
/// to its brighter upper stop, pressed to its darker pressed colour. Hover
/// and pressed change the fill only: a shadow list of their own would cost
/// two allocations per button on every render, and the Production view
/// renders with every preview frame.
fn lit(base: Stateful<Div>, fill: &Lit, shared: &Shared, disabled: bool) -> Stateful<Div> {
    let styled = base
        .bg(linear_gradient(
            180.0,
            linear_color_stop(fill.top, 0.0),
            linear_color_stop(fill.bottom, 1.0),
        ))
        .border_color(fill.edge)
        .text_color(shared.on_accent)
        .shadow(lit_shadows(shared, fill.glows));
    if disabled {
        return styled;
    }
    let (top, pressed) = (fill.top, fill.pressed);
    styled
        .hover(move |style| style.bg(top))
        .active(move |style| style.bg(pressed))
}

/// A clear glass button: raised (Secondary) or bare until hovered (Quiet).
fn clear(base: Stateful<Div>, palette: &Palette, raised: bool, disabled: bool) -> Stateful<Div> {
    let styled = if raised {
        base.bg(palette.raised)
            .border_color(palette.control_border)
            .text_color(palette.text)
            .shadow(vec![rim(palette.specular), lift(elevation::CONTROL)])
    } else {
        base.border_color(Hsla {
            a: 0.0,
            ..palette.border
        })
        .text_color(palette.text_muted)
    };
    if disabled {
        return styled;
    }
    let (hover, text, well) = (palette.raised_hover, palette.text, palette.well);
    // Pressed, the fill turns to the sunken well colour; the shadows stay,
    // which saves building a second list of them on every render.
    styled
        .hover(move |style| style.bg(hover).text_color(text))
        .active(move |style| style.bg(well))
}

/// Whether `event` is the unmodified Enter or Space that GPUI turns into
/// a click.
fn activates(event: &KeyDownEvent) -> bool {
    let keystroke = &event.keystroke;
    !keystroke.modifiers.modified() && matches!(keystroke.key.as_str(), "enter" | "space")
}

/// The states every button shares: a pointer cursor, or for a disabled
/// button the dimming and the guard that keeps Enter and Space from its
/// click handlers: GPUI clicks a focused element on a key up whose key
/// down was not default-prevented. Pointer presses are not stopped here:
/// stopping them in the capture phase would also keep them from the
/// "pressed outside" handlers that close menus, which run later.
fn finish(styled: Stateful<Div>, disabled: bool) -> Stateful<Div> {
    if disabled {
        styled
            .opacity(DISABLED_OPACITY)
            .capture_key_down(|event: &KeyDownEvent, window, _| {
                if activates(event) {
                    window.prevent_default();
                }
            })
    } else {
        styled.cursor_pointer()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{FocusHandle, Modifiers, MouseButton};

    use super::super::headless::{self, bounds, centre, press};
    use super::*;

    /// A button, enabled or not, focused, counting its clicks.
    fn open(disabled: bool) -> (gpui::VisualTestContext, Rc<Cell<u32>>) {
        let palette = headless::palette();
        let clicks = Rc::new(Cell::new(0));
        let counted = Rc::clone(&clicks);
        let (mut cx, host) = headless::open(None::<FocusHandle>, move |focus, _, _| {
            let Some(focus) = focus.clone() else {
                return div().into_any_element();
            };
            let counted = Rc::clone(&counted);
            div()
                .flex()
                .child(
                    button("go", "Go", ButtonKind::Primary, disabled, &palette)
                        .debug_selector(|| "button".to_owned())
                        .track_focus(&focus)
                        .on_click(move |_, _, _| counted.set(counted.get() + 1)),
                )
                .into_any_element()
        });
        let focus = host.update(&mut cx, |host, cx| {
            let focus = cx.focus_handle();
            host.state = Some(focus.clone());
            cx.notify();
            focus
        });
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.run_until_parked();
        (cx, clicks)
    }

    #[test]
    fn enter_and_space_click_an_enabled_button_once_each() {
        let (mut cx, clicks) = open(false);
        press(&mut cx, "enter");
        assert_eq!(clicks.get(), 1);
        press(&mut cx, "space");
        assert_eq!(clicks.get(), 2);
    }

    #[test]
    fn a_focused_disabled_button_ignores_enter_and_space() {
        let (mut cx, clicks) = open(true);
        press(&mut cx, "enter");
        press(&mut cx, "space");
        assert_eq!(clicks.get(), 0);
    }

    #[test]
    fn a_pointer_press_clicks_an_enabled_button_once() {
        let (mut cx, clicks) = open(false);
        let at = centre(&mut cx, "button");
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        assert_eq!(clicks.get(), 1);
    }

    #[test]
    fn a_button_is_a_large_control() {
        let (mut cx, _) = open(false);
        let button = bounds(&mut cx, "button");
        assert!((f32::from(button.size.height) - control::LG).abs() < 0.01);
        assert!(f32::from(button.size.height) >= control::MIN_TARGET);
        assert!(f32::from(button.size.width) >= control::MIN_TARGET);
    }
}
