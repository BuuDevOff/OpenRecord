//! Design tokens: the raw palette, spacing, radii and type scale of the
//! black and violet Glass UI (`docs/design/visual-direction.md`).
//!
//! Views never use raw hex values; they read a resolved
//! [`crate::theme::Palette`] built from these tokens and the user's
//! [`crate::theme::ThemeSettings`].

use gpui::{Hsla, Pixels};

/// Brand accent, from the logo.
pub const VIOLET_600: u32 = 0x007C_3AED;
/// Upper stop of accent gradients.
pub const VIOLET_500: u32 = 0x008B_5CF6;
/// Lower stop of accent gradients.
pub const VIOLET_700: u32 = 0x006D_28D9;
/// Lighter accent, used for hover and the end of accent gradients.
pub const VIOLET_400: u32 = 0x00A7_8BFA;
/// Pale accent for text on dark glass.
pub const VIOLET_200: u32 = 0x00DD_D6FE;

/// Near-black violet, sampled from the logo background.
pub const INK_950: u32 = 0x000B_0614;
/// Muted text on dark glass.
pub const INK_300: u32 = 0x00B9_B2CC;
/// Faint text on dark glass: 5:1 on a graphite panel, for captions.
pub const INK_400: u32 = 0x00A9_A6B8;

/// Black tint: the base of the dark glass, RGB 10, 8, 10 (owner request,
/// 2026-12-13). Through a see-through window it reads as a pane of
/// black-tinted glass.
pub const TINT_950: u32 = 0x000A_080A;
/// Lifted graphite for dark glass panels.
pub const GRAPHITE_800: u32 = 0x0027_272E;
/// Raised graphite for dense dark surfaces and secondary buttons.
pub const GRAPHITE_700: u32 = 0x0031_3139;

/// Light grey base of the light glass.
pub const MIST_100: u32 = 0x00E7_E6ED;

/// Slightly tinted white for raised light surfaces.
pub const SNOW_100: u32 = 0x00F1_ECFB;
/// Primary text on light glass.
pub const SLATE_900: u32 = 0x0017_1224;
/// Muted text on light glass.
pub const SLATE_600: u32 = 0x004E_4762;
/// Faint text on light glass: 5:1 on a white panel, for captions.
pub const SLATE_400: u32 = 0x006E_6884;

/// Plain white, for borders and text on the accent.
pub const WHITE: u32 = 0x00FF_FFFF;
/// Plain black, for drop shadows and the shade inside sunken tracks.
pub const BLACK: u32 = 0x0000_0000;
/// Lower stop of the pearl knobs on sliders and switches.
pub const PEARL_300: u32 = 0x00E2_DEEE;
/// Knob of a switch that is off, on dark glass.
pub const PEARL_500: u32 = 0x00A9_A6B8;
/// Cool blue-violet of the second ambient light.
pub const INDIGO_600: u32 = 0x004F_46E5;
/// Soft pink-violet of the second ambient light on light glass.
pub const ORCHID_300: u32 = 0x00E9_A8F5;
/// Functional colors for audio meters. Red is a signal, not a brand
/// color (`docs/design/visual-direction.md`).
pub const METER_OK: u32 = 0x0034_D399;
/// Meter range close to full scale.
pub const METER_WARN: u32 = 0x00FB_BF24;
/// Clipping.
pub const METER_CLIP: u32 = 0x00F8_7171;
/// Error text on light glass: 6.5:1 on white, where the meter red only
/// reaches 2.8:1.
pub const RED_700: u32 = 0x00B9_1C1C;
/// Close button under the pointer, the red Windows 11 uses there.
pub const CLOSE_RED: u32 = 0x00C4_2B1C;

/// Spacing scale, in logical pixels.
pub mod spacing {
    /// 4 px.
    pub const XS: f32 = 4.0;
    /// 8 px.
    pub const S: f32 = 8.0;
    /// 12 px.
    pub const M: f32 = 12.0;
    /// 16 px.
    pub const L: f32 = 16.0;
    /// 24 px.
    pub const XL: f32 = 24.0;
}

/// Corner radii, in logical pixels.
pub mod radius {
    /// Small controls.
    pub const SM: f32 = 6.0;
    /// Buttons, inputs, list rows.
    pub const MD: f32 = 10.0;
    /// Glass panels and cards.
    pub const LG: f32 = 14.0;
}

/// Type scale, in logical pixels.
pub mod font_size {
    /// Labels, badges, metadata.
    pub const CAPTION: f32 = 11.0;
    /// Body text and controls.
    pub const BODY: f32 = 13.0;
    /// Section titles.
    pub const TITLE: f32 = 15.0;
    /// Page headings.
    pub const HEADING: f32 = 20.0;
}

/// The keyboard focus ring (`components::focus_ring`), in logical pixels.
pub mod focus {
    /// Width of the ring's band.
    pub const RING_WIDTH: f32 = 2.0;
    /// Gap between a control's border and its ring.
    pub const RING_OFFSET: f32 = 1.0;
}

/// `hex` (0xRRGGBB) with `alpha` clamped to 0..=1.
pub fn with_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = gpui::rgb(hex).into();
    color.a = alpha.clamp(0.0, 1.0);
    color
}

/// Shorthand for logical pixels.
pub fn px(value: f32) -> Pixels {
    gpui::px(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_matches_the_visual_direction() {
        // docs/design/visual-direction.md: accent #7C3AED to #A78BFA.
        assert_eq!(Ok(VIOLET_600), u32::from_str_radix("7C3AED", 16));
        assert_eq!(Ok(VIOLET_400), u32::from_str_radix("A78BFA", 16));
    }

    #[test]
    fn with_alpha_clamps_and_keeps_the_hue() {
        let opaque = with_alpha(VIOLET_600, 2.0);
        let clear = with_alpha(VIOLET_600, -1.0);
        assert!((opaque.a - 1.0).abs() < f32::EPSILON);
        assert!(clear.a.abs() < f32::EPSILON);
        assert!((opaque.h - clear.h).abs() < f32::EPSILON);
    }

    // The scales must grow; checked at compile time.
    const _: () = {
        assert!(spacing::XS < spacing::S && spacing::S < spacing::M);
        assert!(spacing::M < spacing::L && spacing::L < spacing::XL);
        assert!(radius::SM < radius::MD && radius::MD < radius::LG);
        assert!(font_size::CAPTION < font_size::BODY);
        assert!(font_size::BODY < font_size::TITLE && font_size::TITLE < font_size::HEADING);
    };
}
