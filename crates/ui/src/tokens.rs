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
/// Focus ring on dark glass: 3:1 over any backdrop (the contrast sweep
/// in `theme.rs`).
pub const VIOLET_300: u32 = 0x00C4_B5FD;
/// Pale accent for text on dark glass.
pub const VIOLET_200: u32 = 0x00DD_D6FE;
/// Accent text on light glass: 4.5:1 over any backdrop, where the brand
/// violet falls under it on a well.
pub const VIOLET_800: u32 = 0x005B_21B6;

/// Near-black violet, sampled from the logo background.
pub const INK_950: u32 = 0x000B_0614;
/// Muted text on dark glass: 4.5:1 over any backdrop.
pub const INK_200: u32 = 0x00CF_CADC;
/// Faint text on dark glass, for captions and placeholders: 4.5:1 on
/// every surface it is drawn on (`tokens/contrast.rs`).
pub const INK_400: u32 = 0x00B3_B0C2;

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
/// Muted text on light glass: 4.5:1 over any backdrop.
pub const SLATE_700: u32 = 0x004A_435E;
/// Faint text on light glass, for captions and placeholders: 4.5:1 on
/// every surface it is drawn on, a selected row included
/// (`tokens/contrast.rs`).
pub const SLATE_500: u32 = 0x0057_516D;
/// Knob of a switch that is off on light glass: 3:1 against its well,
/// where a white knob vanishes (WCAG 2.2 non-text contrast, 1.4.11).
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
/// Error text on dark glass: 4.5:1 over any backdrop, where the meter
/// red falls under it on a well.
pub const RED_200: u32 = 0x00FE_CACA;
/// Error text on light glass: 4.5:1 over any backdrop, where the meter
/// red reaches only 2.8:1 on white.
pub const RED_900: u32 = 0x007F_1D1D;
/// Upper stop of Danger buttons: white on it reaches 4.8:1.
pub const RED_600: u32 = 0x00DC_2626;
/// Lower stop of Danger buttons.
pub const RED_700: u32 = 0x00B9_1C1C;
/// A Danger button while pressed.
pub const RED_800: u32 = 0x0099_1B1B;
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

/// Type scale, in logical pixels. Every size has its line box in
/// [`line_height`].
pub mod font_size {
    /// Captions, badges, metadata.
    pub const CAPTION: f32 = 11.0;
    /// Small labels: section headers, readouts, tooltips.
    pub const LABEL: f32 = 12.0;
    /// Body text and controls.
    pub const BODY: f32 = 13.0;
    /// Section titles.
    pub const TITLE: f32 = 15.0;
    /// Page headings.
    pub const HEADING: f32 = 20.0;
    /// The one heading of the installer and of the welcome.
    pub const DISPLAY: f32 = 26.0;
}

/// Line boxes of the type scale, on the 4 px grid, in logical pixels. A
/// line box on the grid centres on a whole pixel in controls whose height
/// is even, so baselines of neighbouring rows meet.
pub mod line_height {
    /// For [`super::font_size::CAPTION`].
    pub const CAPTION: f32 = 16.0;
    /// For [`super::font_size::LABEL`].
    pub const LABEL: f32 = 16.0;
    /// For [`super::font_size::BODY`].
    pub const BODY: f32 = 20.0;
    /// For [`super::font_size::TITLE`].
    pub const TITLE: f32 = 24.0;
    /// For [`super::font_size::HEADING`].
    pub const HEADING: f32 = 28.0;
    /// The one heading of the installer and of the welcome.
    pub const DISPLAY: f32 = 32.0;
}

/// Heights of controls, in logical pixels. Each is the control's hit
/// target too, never under [`control::MIN_TARGET`].
pub mod control {
    /// Switches, slider bands, compact icon buttons.
    pub const SM: f32 = 24.0;
    /// Quiet buttons and the options of a segmented control.
    pub const MD: f32 = 28.0;
    /// Buttons and the well of a segmented control.
    pub const LG: f32 = 34.0;
    /// The smallest pointer target, WCAG 2.2 success criterion 2.5.8.
    pub const MIN_TARGET: f32 = 24.0;
}

/// Icon sizes, in logical pixels: one per control height.
pub mod icon_size {
    /// In a [`super::control::SM`] control.
    pub const SM: f32 = 12.0;
    /// In a [`super::control::MD`] control, and beside body text.
    pub const MD: f32 = 16.0;
    /// In a [`super::control::LG`] control.
    pub const LG: f32 = 20.0;

    /// The icon size that fits a control `height` high.
    pub const fn for_control(height: f32) -> f32 {
        if height >= super::control::LG {
            LG
        } else if height >= super::control::MD {
            MD
        } else {
            SM
        }
    }
}

/// A drop shadow cast by a surface above what is under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elevation {
    /// Downward offset, in logical pixels.
    pub y: f32,
    /// Blur radius, in logical pixels.
    pub blur: f32,
    /// Opacity of the black shadow.
    pub alpha: f32,
}

/// Elevation levels, lowest first.
pub mod elevation {
    use super::Elevation;

    /// Controls resting on a panel: buttons, the segmented thumb.
    pub const CONTROL: Elevation = Elevation {
        y: 1.0,
        blur: 2.0,
        alpha: 0.40,
    };
    /// Knobs and thumbs held above their track.
    pub const KNOB: Elevation = Elevation {
        y: 1.0,
        blur: 3.0,
        alpha: 0.45,
    };
    /// Surfaces floating over the window: tooltips, the slider's value
    /// bubble.
    pub const OVERLAY: Elevation = Elevation {
        y: 6.0,
        blur: 16.0,
        alpha: 0.45,
    };
}

/// Strength of the violet glow of a control, as a fraction of the glow
/// the user set (`Shared::glow`): a fixed, subtle halo at rest, brighter
/// under the pointer and while pressed.
pub mod glow {
    /// At rest.
    pub const REST: f32 = 0.6;
    /// Under the pointer or the keyboard focus.
    pub const HOVER: f32 = 0.85;
    /// Pressed, or dragged.
    pub const ACTIVE: f32 = 1.0;
}

/// Durations and springs of motion.
pub mod motion {
    use std::time::Duration;

    use gpui::SpringConfig;

    /// Content taking the place of other content: a tab, a settings page.
    pub const ENTER: Duration = Duration::from_millis(220);
    /// A small piece of the interface arriving: a new row, an indicator.
    pub const ARRIVE: Duration = Duration::from_millis(180);
    /// How long the pointer rests on a control before its tooltip shows.
    pub const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
    /// The glide of slider thumbs and the segmented thumb: critically
    /// damped (no overshoot), settling in about 0.2 s.
    pub const GLIDE: SpringConfig = SpringConfig::new(900.0, 60.0, 1.0);
    /// The snap of a switch knob: critically damped, about 0.15 s.
    pub const SNAP: SpringConfig = SpringConfig::new(1600.0, 80.0, 1.0);
}

/// The keyboard focus ring (`components::focus_ring`), in logical pixels.
pub mod focus {
    /// Width of the ring's band.
    pub const RING_WIDTH: f32 = 2.0;
    /// Gap between a control's border and its ring.
    pub const RING_OFFSET: f32 = 1.0;
}

/// Whether `value` is a whole multiple of 4.
const fn on_grid(value: f32) -> bool {
    value % 4.0 == 0.0
}

/// Whether `spring` is critically damped: damping squared equals four
/// times stiffness times mass, so it settles as fast as it can without
/// overshooting its target.
const fn critically_damped(spring: gpui::SpringConfig) -> bool {
    let difference = spring.damping * spring.damping - 4.0 * spring.stiffness * spring.mass;
    difference * difference < 1e-6
}

// The scales grow, line boxes sit on the 4 px grid and hold their text,
// every control is a WCAG 2.5.8 target, icons fit their controls and the
// springs never overshoot. Checked at compile time.
const _: () = {
    assert!(spacing::XS < spacing::S && spacing::S < spacing::M);
    assert!(spacing::M < spacing::L && spacing::L < spacing::XL);
    assert!(radius::SM < radius::MD && radius::MD < radius::LG);
    assert!(font_size::CAPTION < font_size::LABEL && font_size::LABEL < font_size::BODY);
    assert!(font_size::BODY < font_size::TITLE && font_size::TITLE < font_size::HEADING);
    assert!(font_size::HEADING < font_size::DISPLAY);
    assert!(on_grid(line_height::CAPTION) && on_grid(line_height::LABEL));
    assert!(on_grid(line_height::BODY) && on_grid(line_height::TITLE));
    assert!(on_grid(line_height::HEADING));
    assert!(line_height::CAPTION >= font_size::CAPTION * 1.25);
    assert!(line_height::LABEL >= font_size::LABEL * 1.25);
    assert!(line_height::BODY >= font_size::BODY * 1.25);
    assert!(line_height::TITLE >= font_size::TITLE * 1.25);
    assert!(line_height::HEADING >= font_size::HEADING * 1.25);
    assert!(control::SM < control::MD && control::MD < control::LG);
    assert!(control::SM >= control::MIN_TARGET);
    assert!(icon_size::SM < icon_size::MD && icon_size::MD < icon_size::LG);
    assert!(icon_size::for_control(control::SM) == icon_size::SM);
    assert!(icon_size::for_control(control::MD) == icon_size::MD);
    assert!(icon_size::for_control(control::LG) == icon_size::LG);
    assert!(icon_size::SM + 2.0 * spacing::XS <= control::SM);
    assert!(icon_size::MD + 2.0 * spacing::XS <= control::MD);
    assert!(icon_size::LG + 2.0 * spacing::XS <= control::LG);
    assert!(elevation::CONTROL.blur < elevation::KNOB.blur);
    assert!(elevation::KNOB.blur < elevation::OVERLAY.blur);
    assert!(elevation::CONTROL.y <= elevation::KNOB.y && elevation::KNOB.y < elevation::OVERLAY.y);
    assert!(glow::REST < glow::HOVER && glow::HOVER < glow::ACTIVE && glow::ACTIVE <= 1.0);
    assert!(critically_damped(motion::GLIDE) && critically_damped(motion::SNAP));
    assert!(motion::ARRIVE.as_millis() < motion::ENTER.as_millis());
    assert!(motion::ENTER.as_millis() < motion::TOOLTIP_DELAY.as_millis());
};

/// `hex` (0xRRGGBB) with `alpha` clamped to 0..=1.
pub fn with_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = gpui::rgb(hex).into();
    color.a = alpha.clamp(0.0, 1.0);
    color
}

/// The design size `value`, in logical pixels at the interface scale the
/// user chose (Settings > Appearance > Display, ADR-0161): every size of
/// these tokens, and every other size a view draws through this function,
/// grows or shrinks with it. A size measured by GPUI (an element's bounds,
/// the window, the pointer) is already in logical pixels: compare it with
/// sizes from this function, and turn it back into design pixels with
/// [`design`], never pass it through here again.
pub fn px(value: f32) -> Pixels {
    gpui::px(value * ui_scale())
}

/// The interface scales the user may pick, in percent: the steps of the
/// preferences port.
pub use openrecord_application::ports::preferences::UI_SCALE_STEPS;

std::thread_local! {
    /// The interface scale of the windows of this thread: GPUI draws them
    /// all on its one foreground thread. Other threads, and each test's
    /// own thread, keep the design size.
    static UI_SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// The interface scale [`px`] multiplies design sizes by: 1 at the design
/// size.
pub fn ui_scale() -> f32 {
    UI_SCALE.with(std::cell::Cell::get)
}

/// Draw the views of this thread at `percent` of their design size from
/// now on. A value outside [`UI_SCALE_STEPS`] is taken as the nearest
/// step. The caller redraws the windows.
pub(crate) fn set_ui_scale(percent: u16) {
    let nearest = UI_SCALE_STEPS
        .iter()
        .copied()
        .min_by_key(|step| step.abs_diff(percent))
        .unwrap_or(100);
    set_ui_scale_factor(f32::from(nearest) / 100.0);
}

/// Draw the views of this thread at `factor` times their design size,
/// kept between the smallest and the largest of [`UI_SCALE_STEPS`]: a
/// step lowered to fit a window (`views::shell::display_settings::fit`).
pub(crate) fn set_ui_scale_factor(factor: f32) {
    let (low, high) = (
        f32::from(UI_SCALE_STEPS[0]) / 100.0,
        f32::from(UI_SCALE_STEPS[UI_SCALE_STEPS.len() - 1]) / 100.0,
    );
    let factor = if factor.is_finite() { factor } else { 1.0 };
    UI_SCALE.with(|scale| scale.set(factor.clamp(low, high)));
}

/// The design size of a size GPUI measured, in logical pixels: the value
/// that [`px`] turns back into `measured`.
pub fn design(measured: Pixels) -> f32 {
    f32::from(measured) / ui_scale()
}

#[cfg(test)]
mod contrast;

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

    #[test]
    fn the_interface_scale_multiplies_design_sizes_and_design_undoes_it() {
        // The test's own thread starts at the design size.
        assert!((ui_scale() - 1.0).abs() < f32::EPSILON);
        assert_eq!(px(spacing::M), gpui::px(spacing::M));
        for percent in UI_SCALE_STEPS {
            set_ui_scale(percent);
            let scale = f32::from(percent) / 100.0;
            assert!((ui_scale() - scale).abs() < 1e-6, "{percent}");
            let body = px(font_size::BODY);
            assert!((f32::from(body) - font_size::BODY * scale).abs() < 1e-4);
            assert!((design(body) - font_size::BODY).abs() < 1e-4, "{percent}");
        }
        // Between the steps, the nearest one.
        set_ui_scale(118);
        assert!((ui_scale() - 1.25).abs() < 1e-6);
        set_ui_scale(1_000);
        assert!((ui_scale() - 1.5).abs() < 1e-6);
        set_ui_scale(0);
        assert!((ui_scale() - 0.8).abs() < 1e-6);
        // A factor between the steps is kept, within the steps.
        set_ui_scale_factor(1.2);
        assert!((ui_scale() - 1.2).abs() < 1e-6);
        set_ui_scale_factor(3.0);
        assert!((ui_scale() - 1.5).abs() < 1e-6);
        set_ui_scale_factor(f32::NAN);
        assert!((ui_scale() - 1.0).abs() < 1e-6);
        set_ui_scale(100);
        assert!((ui_scale() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_grid_and_damping_checks_reject_what_they_should() {
        // The compile-time checks above rely on these two predicates.
        assert!(on_grid(16.0) && on_grid(28.0));
        assert!(!on_grid(18.0) && !on_grid(21.0));
        assert!(critically_damped(motion::GLIDE));
        assert!(!critically_damped(gpui::SpringConfig::new(
            900.0, 30.0, 1.0
        )));
    }
}
