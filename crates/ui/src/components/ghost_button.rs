//! Quiet button: a compact control with no fill until the pointer is over
//! it, for secondary actions inside panels (close, hide, manage) and for
//! toggles that open a surface; and the square icon button built on it.

use gpui::{div, prelude::*, Div, ElementId, FontWeight, Hsla, Role, Stateful};

use super::icon::{icon, IconName};
use super::panel::rim;
use crate::theme::Palette;
use crate::tokens::{control, font_size, icon_size, line_height, px, radius, spacing};

/// Height of a quiet button, in logical pixels: a medium control.
pub const GHOST_HEIGHT: f32 = control::MD;

/// Line box of a quiet button's label, and of text set on the same row.
///
/// GPUI rounds the default line box (font size times the golden ratio) to
/// whole pixels: 19 px for the 12 px label. Centred in the 28 px button it
/// starts on a half pixel, layout rounding moves it to the pixel above,
/// and its baseline lands 1 px above the 11 px captions beside it
/// (measured on Windows at 100 %). An even line box centres on a whole
/// pixel, so both baselines meet: the body line box of the type scale.
pub const GHOST_LINE_HEIGHT: f32 = line_height::BODY;

/// A quiet button. It has no label argument: the caller adds children.
///
/// - `selected` marks the surface it opens as open: accent text on raised
///   glass with the accent edge.
/// - `disabled` dims it and drops the hover state; the caller should then
///   attach no click handler.
///
/// The caller attaches `.on_click(...)` and the accessibility properties.
pub fn ghost_button(
    id: impl Into<ElementId>,
    selected: bool,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let clear = Hsla {
        a: 0.0,
        ..palette.border
    };
    let base = div()
        .id(id)
        .role(Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS + 2.0))
        .h(px(GHOST_HEIGHT))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .border_1()
        .text_size(px(font_size::LABEL))
        .line_height(px(GHOST_LINE_HEIGHT))
        // One weight in every state, so selecting never shifts the layout.
        .font_weight(FontWeight::MEDIUM);

    let styled = if selected {
        base.bg(palette.raised)
            .border_color(palette.shared.accent_edge)
            .text_color(palette.accent_text)
            .shadow(vec![rim(palette.specular)])
    } else {
        base.border_color(clear).text_color(palette.text_muted)
    };

    if disabled {
        return styled.opacity(0.45);
    }
    let hover_bg = palette.raised_hover;
    // A selected button keeps its accent text under the pointer.
    let hover_text = if selected {
        palette.accent_text
    } else {
        palette.text
    };
    styled
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg).text_color(hover_text))
}

/// A square quiet button showing the icon `name`, a medium control: the
/// icon at the size that fits it, accent while `selected` (the surface it
/// opens is open). Its icon is its only content, so the caller gives it
/// an accessible name and a tooltip saying the same.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: IconName,
    selected: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let color = if selected {
        palette.accent_text
    } else {
        palette.text_muted
    };
    let button = ghost_button(id, selected, false, palette)
        .w(px(GHOST_HEIGHT))
        .px(px(0.0))
        .child(icon(name, icon_size::for_control(GHOST_HEIGHT), color));
    #[cfg(test)]
    let button = button.debug_selector(|| "icon-button".to_owned());
    button
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::FocusHandle;

    use super::super::headless::{self, bounds, press};
    use super::*;

    #[test]
    fn an_icon_button_is_a_square_medium_control() {
        let palette = headless::palette();
        let (mut cx, _) = headless::open((), move |(), _, _| {
            div()
                .flex()
                .child(icon_button("more", IconName::More, false, &palette))
                .into_any_element()
        });
        let button = bounds(&mut cx, "icon-button");
        assert!((f32::from(button.size.height) - control::MD).abs() < 0.01);
        assert!((f32::from(button.size.width) - control::MD).abs() < 0.01);
        assert!(f32::from(button.size.width) >= control::MIN_TARGET);
        assert!((icon_size::for_control(GHOST_HEIGHT) - icon_size::MD).abs() < f32::EPSILON);
    }

    #[test]
    fn enter_clicks_a_focused_icon_button_once() {
        let palette = headless::palette();
        let clicks = Rc::new(Cell::new(0_u32));
        let counted = Rc::clone(&clicks);
        let (mut cx, host) = headless::open(None::<FocusHandle>, move |focus, _, _| {
            let Some(focus) = focus.clone() else {
                return div().into_any_element();
            };
            let counted = Rc::clone(&counted);
            div()
                .flex()
                .child(
                    icon_button("more", IconName::More, false, &palette)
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
        press(&mut cx, "enter");
        assert_eq!(clicks.get(), 1);
    }
}
