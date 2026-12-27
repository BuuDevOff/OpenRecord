//! Where one is in a short sequence: a bar and a name for each step, lit up
//! to the current one.

use gpui::{div, prelude::*, Role, Stateful};

use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, spacing};

/// Thickness of a step's bar.
const BAR: f32 = 3.0;

/// The steps called `names`, of which `at` is the current one. `said` is
/// what a screen reader says of them.
pub fn steps(
    names: &[&'static str],
    at: usize,
    said: String,
    palette: &Palette,
) -> Stateful<gpui::Div> {
    div()
        .id("steps")
        .role(Role::Status)
        .aria_label(said)
        .flex()
        .gap(px(spacing::S))
        .children(names.iter().enumerate().map(|(place, name)| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().h(px(BAR)).rounded_full().bg(if place <= at {
                    palette.shared.accent
                } else {
                    palette.track
                }))
                .child(
                    div()
                        .truncate()
                        .text_size(px(font_size::LABEL))
                        .line_height(px(line_height::LABEL))
                        .text_color(if place == at {
                            palette.text
                        } else {
                            palette.text_muted
                        })
                        .child(*name),
                )
        }))
}
