//! Buttons.

use gpui::{div, prelude::*, BoxShadow, Div, ElementId, FontWeight, SharedString, Stateful};

use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Visual weight of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Violet, glowing: the main action of a view.
    Primary,
    /// Dense glass.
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
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS))
        .h(px(32.0))
        .px(px(spacing::L))
        .rounded(px(radius::MD))
        .text_size(px(font_size::BODY))
        .font_weight(FontWeight::MEDIUM)
        .child(label.into());

    let styled = match kind {
        ButtonKind::Primary => {
            let hover = palette.shared.accent_hover;
            let styled = base
                .bg(palette.shared.accent)
                .text_color(palette.shared.on_accent)
                .shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
                    .blur_radius(palette.shared.glow_radius)]);
            if disabled {
                styled
            } else {
                styled.hover(move |style| style.bg(hover))
            }
        }
        ButtonKind::Secondary => {
            let hover = palette.panel;
            let styled = base
                .bg(palette.panel_strong)
                .border_1()
                .border_color(palette.border)
                .text_color(palette.text);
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
