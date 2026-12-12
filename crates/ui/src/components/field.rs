//! A labelled form field: a caption above the control and a help or
//! error line below it.

use gpui::{div, prelude::*, Div, FontWeight, Role, SharedString};

use crate::theme::Palette;
use crate::tokens::{font_size, px, spacing};

/// The line under a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldMessage {
    /// Nothing.
    None,
    /// Guidance, in faint text.
    Help(SharedString),
    /// What is wrong with the value, in the error colour. Replaces the
    /// help text, so the field keeps its height.
    Error(SharedString),
}

impl FieldMessage {
    /// `error` if there is one, else `help`.
    pub fn error_or_help(
        error: Option<impl Into<SharedString>>,
        help: impl Into<SharedString>,
    ) -> Self {
        match error {
            Some(error) => Self::Error(error.into()),
            None => Self::Help(help.into()),
        }
    }
}

/// A field: `label` in a small medium caption, `control` under it, then
/// `message`.
pub fn field(
    label: impl Into<SharedString>,
    control: impl IntoElement,
    message: FieldMessage,
    palette: &Palette,
) -> Div {
    let label: SharedString = label.into();
    let error_id = SharedString::from(format!("field-error-{label}"));
    let column = div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.text_muted)
                .child(label),
        )
        .child(control);
    match message {
        FieldMessage::None => column,
        FieldMessage::Help(text) => column.child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(text),
        ),
        FieldMessage::Error(text) => column.child(
            div()
                .id(error_id)
                .role(Role::Alert)
                .text_size(px(font_size::CAPTION))
                .text_color(palette.error_text)
                .child(text),
        ),
    }
}
