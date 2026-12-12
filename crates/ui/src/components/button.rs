//! Buttons.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, BoxShadow, Div, ElementId, FontWeight,
    SharedString, Stateful,
};

use super::panel::rim;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Button height, in logical pixels.
const HEIGHT: f32 = 34.0;

/// Visual weight of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Lit violet glass: the main action of a view.
    Primary,
    /// Raised clear glass.
    Secondary,
}

/// A button. The caller attaches `.on_click(...)`; a `disabled` button is
/// dimmed, shows no hover state and should get no click handler.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    disabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    let shared = palette.shared;
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS))
        .h(px(HEIGHT))
        .px(px(spacing::L))
        .rounded(px(radius::MD))
        .border_1()
        .text_size(px(font_size::BODY))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into());

    let styled = match kind {
        ButtonKind::Primary => {
            let lit = linear_gradient(
                180.0,
                linear_color_stop(shared.accent_hover, 0.0),
                linear_color_stop(shared.accent, 1.0),
            );
            let styled = base
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(shared.accent_top, 0.0),
                    linear_color_stop(shared.accent_bottom, 1.0),
                ))
                .border_color(shared.accent_edge)
                .text_color(shared.on_accent)
                .shadow(vec![
                    BoxShadow::new(px(0.0), px(1.0), shared.accent_rim).inset(),
                    BoxShadow::new(px(0.0), px(1.0), shared.drop).blur_radius(px(2.0)),
                    BoxShadow::new(px(0.0), px(0.0), shared.glow).blur_radius(shared.glow_radius),
                ]);
            if disabled {
                styled
            } else {
                styled.hover(move |style| style.bg(lit))
            }
        }
        ButtonKind::Secondary => {
            let hover = palette.raised_hover;
            let styled = base
                .bg(palette.raised)
                .border_color(palette.border)
                .text_color(palette.text)
                .shadow(vec![rim(palette.specular)]);
            if disabled {
                styled
            } else {
                styled.hover(move |style| style.bg(hover))
            }
        }
    };

    if disabled {
        styled.opacity(0.45)
    } else {
        styled.cursor_pointer()
    }
}
