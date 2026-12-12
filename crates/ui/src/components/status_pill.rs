//! Status dots and pills: the tone of a state at a glance.
//!
//! Red stays a functional signal (failures), never decoration, and violet
//! means live, as in the rest of the Glass UI
//! (`docs/design/visual-direction.md`).

use gpui::{div, prelude::*, BoxShadow, Div, FontWeight, Hsla, SharedString};

use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Diameter of a status dot, in logical pixels.
const DOT: f32 = 8.0;
/// Height of a status pill.
const PILL_HEIGHT: f32 = 20.0;

/// How a state reads at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusTone {
    /// Idle or offline: nothing is happening.
    Neutral,
    /// Live: lit violet with a faint glow.
    Accent,
    /// In transition and worth watching: connecting, reconnecting.
    Warning,
    /// Failed.
    Danger,
}

impl StatusTone {
    /// The colour of this tone in `palette`.
    pub fn color(self, palette: &Palette) -> Hsla {
        match self {
            Self::Neutral => palette.text_faint,
            Self::Accent => palette.shared.accent_hover,
            Self::Warning => palette.shared.meter_warn,
            Self::Danger => palette.shared.meter_clip,
        }
    }
}

/// A small round dot in the colour of `tone`. The live tone glows.
pub fn status_dot(tone: StatusTone, palette: &Palette) -> Div {
    let dot = div()
        .flex_none()
        .size(px(DOT))
        .rounded_full()
        .bg(tone.color(palette));
    if tone == StatusTone::Accent {
        dot.shadow(vec![BoxShadow::new(px(0.0), px(0.0), palette.shared.glow)
            .blur_radius(palette.shared.glow_radius)])
    } else {
        dot
    }
}

/// A rounded chip holding a status dot and `label`.
pub fn status_pill(label: impl Into<SharedString>, tone: StatusTone, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .h(px(PILL_HEIGHT))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .bg(palette.raised)
        .border_1()
        .border_color(palette.border)
        .text_size(px(font_size::CAPTION))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.text_muted)
        .child(status_dot(tone, palette))
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ThemeKind, ThemeSettings};

    #[test]
    fn tones_map_to_functional_colours_in_both_themes() {
        for theme in ThemeKind::ALL {
            let palette = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            assert_eq!(StatusTone::Neutral.color(&palette), palette.text_faint);
            assert_eq!(
                StatusTone::Accent.color(&palette),
                palette.shared.accent_hover
            );
            assert_eq!(
                StatusTone::Warning.color(&palette),
                palette.shared.meter_warn
            );
            assert_eq!(
                StatusTone::Danger.color(&palette),
                palette.shared.meter_clip
            );
            // Red is reserved for failures: no other tone uses it.
            for tone in [StatusTone::Neutral, StatusTone::Accent, StatusTone::Warning] {
                assert_ne!(tone.color(&palette), palette.shared.meter_clip);
            }
        }
    }
}
