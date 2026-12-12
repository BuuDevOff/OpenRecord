//! Themes and the user's appearance settings (TASK.md 11.2,
//! `docs/design/visual-direction.md`).
//!
//! [`ThemeSettings`] is what the Display tab edits. It resolves into a
//! [`Palette`] for the views and a [`WindowBackgroundAppearance`] for the
//! window. Settings live in memory for now: persisting them belongs to the
//! storage adapter, which does not exist yet.

use gpui::{Hsla, Pixels, WindowBackgroundAppearance};

use crate::tokens::{self, with_alpha};

/// The two Glass themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeKind {
    /// Smoked black glass ("Darker").
    DarkGlass,
    /// Frosted white glass.
    LightGlass,
}

impl ThemeKind {
    /// Every theme, in display order.
    pub const ALL: [Self; 2] = [Self::DarkGlass, Self::LightGlass];

    /// Position in [`ThemeKind::ALL`].
    pub fn index(self) -> usize {
        match self {
            Self::DarkGlass => 0,
            Self::LightGlass => 1,
        }
    }

    /// User-facing name.
    pub fn label(self) -> &'static str {
        match self {
            Self::DarkGlass => "Dark Glass",
            Self::LightGlass => "Light Glass",
        }
    }
}

/// How the desktop behind the window is treated. The OS draws the blur and
/// fixes its radius, so this is a set of steps, not a continuous value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlurLevel {
    /// Crisp see-through window.
    None,
    /// See-through with the content behind blurred (acrylic on Windows).
    Frosted,
    /// Windows 11 Mica: tinted by the wallpaper only, not by the windows
    /// behind. Falls back to [`BlurLevel::Frosted`] on other platforms.
    Mica,
}

impl BlurLevel {
    /// Every level, from none to the strongest.
    pub const ALL: [Self; 3] = [Self::None, Self::Frosted, Self::Mica];

    /// User-facing name.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Frosted => "Frosted",
            Self::Mica => "Mica",
        }
    }
}

/// A whole percentage, always within 0..=100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Percent(u8);

impl Percent {
    /// Step used by sliders and arrow keys.
    pub const STEP: u8 = 5;

    /// `value`, clamped to 100.
    pub const fn new(value: u8) -> Self {
        Self(if value > 100 { 100 } else { value })
    }

    /// The percentage as a whole number.
    pub const fn get(self) -> u8 {
        self.0
    }

    /// The percentage as a fraction of 1.
    pub fn fraction(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    /// `self` moved by `steps` slider steps, clamped to 0..=100.
    #[must_use]
    pub fn stepped(self, steps: i8) -> Self {
        let delta = i16::from(steps) * i16::from(Self::STEP);
        let value = (i16::from(self.0) + delta).clamp(0, 100);
        Self::new(u8::try_from(value).unwrap_or(100))
    }
}

/// What the Display tab edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThemeSettings {
    /// Active theme.
    pub theme: ThemeKind,
    /// Opacity of the window background tint.
    pub window_opacity: Percent,
    /// Backdrop treatment.
    pub blur: BlurLevel,
    /// Strength of the violet glow on active elements and the window edge.
    pub glow: Percent,
    /// Draw opaque surfaces instead of glass. Detecting the system
    /// "transparency off" setting automatically needs the platform adapter
    /// and is not wired yet; this switch is the manual fallback.
    pub opaque: bool,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            theme: ThemeKind::DarkGlass,
            window_opacity: Percent::new(70),
            blur: BlurLevel::Frosted,
            glow: Percent::new(45),
            opaque: false,
        }
    }
}

/// Panels that hold text never get thinner than this, whatever the window
/// opacity, so text keeps its contrast (visual direction, Accessibility).
pub const MIN_TEXT_PANEL_ALPHA: f32 = 0.45;

impl ThemeSettings {
    /// Effective opacity of the window tint: 1 in opaque mode.
    pub fn effective_opacity(&self) -> f32 {
        if self.opaque {
            1.0
        } else {
            self.window_opacity.fraction()
        }
    }

    /// The backdrop the window asks the OS for.
    pub fn background_appearance(&self) -> WindowBackgroundAppearance {
        if self.opaque {
            return WindowBackgroundAppearance::Opaque;
        }
        match self.blur {
            BlurLevel::None => WindowBackgroundAppearance::Transparent,
            BlurLevel::Frosted => WindowBackgroundAppearance::Blurred,
            BlurLevel::Mica => mica_appearance(),
        }
    }

    /// Colors resolved for the current settings.
    pub fn palette(&self) -> Palette {
        let opacity = self.effective_opacity();
        let panel = (opacity + 0.12).clamp(MIN_TEXT_PANEL_ALPHA, 1.0);
        let panel_strong = (panel + 0.15).min(1.0);
        let glow = self.glow.fraction();
        let accent = with_alpha(tokens::VIOLET_600, 1.0);
        let shared = Shared {
            accent,
            accent_hover: with_alpha(tokens::VIOLET_400, 1.0),
            on_accent: with_alpha(tokens::WHITE, 1.0),
            glow: with_alpha(tokens::VIOLET_600, 0.65 * glow),
            glow_radius: tokens::px(6.0 + 22.0 * glow),
            meter_ok: with_alpha(tokens::METER_OK, 1.0),
            meter_warn: with_alpha(tokens::METER_WARN, 1.0),
            meter_clip: with_alpha(tokens::METER_CLIP, 1.0),
        };
        match self.theme {
            ThemeKind::DarkGlass => Palette {
                window: with_alpha(tokens::INK_950, opacity),
                panel: with_alpha(tokens::INK_900, panel),
                panel_strong: with_alpha(tokens::INK_800, panel_strong),
                border: with_alpha(tokens::WHITE, 0.10),
                text: with_alpha(tokens::WHITE, 0.95),
                text_muted: with_alpha(tokens::INK_300, 1.0),
                text_faint: with_alpha(tokens::INK_400, 1.0),
                accent_text: with_alpha(tokens::VIOLET_200, 1.0),
                track: with_alpha(tokens::WHITE, 0.12),
                shared,
            },
            ThemeKind::LightGlass => Palette {
                window: with_alpha(tokens::SNOW_50, opacity),
                panel: with_alpha(tokens::WHITE, panel),
                panel_strong: with_alpha(tokens::SNOW_100, panel_strong),
                border: with_alpha(tokens::WHITE, 0.70),
                text: with_alpha(tokens::SLATE_900, 1.0),
                text_muted: with_alpha(tokens::SLATE_600, 1.0),
                text_faint: with_alpha(tokens::SLATE_400, 1.0),
                accent_text: accent,
                track: with_alpha(tokens::SLATE_900, 0.12),
                shared,
            },
        }
    }
}

#[cfg(target_os = "windows")]
fn mica_appearance() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::MicaBackdrop
}

#[cfg(not(target_os = "windows"))]
fn mica_appearance() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::Blurred
}

/// Colors that do not depend on the theme.
#[derive(Debug, Clone, Copy)]
pub struct Shared {
    /// Brand accent.
    pub accent: Hsla,
    /// Accent under the pointer.
    pub accent_hover: Hsla,
    /// Text and icons on the accent.
    pub on_accent: Hsla,
    /// Glow color, alpha scaled by the glow setting.
    pub glow: Hsla,
    /// Glow blur radius, scaled by the glow setting.
    pub glow_radius: Pixels,
    /// Audio meter, normal level.
    pub meter_ok: Hsla,
    /// Audio meter, near full scale.
    pub meter_warn: Hsla,
    /// Audio meter, clipping.
    pub meter_clip: Hsla,
}

/// Colors resolved for one theme and one set of settings.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Window background tint.
    pub window: Hsla,
    /// Glass panel.
    pub panel: Hsla,
    /// Denser glass for raised elements and secondary buttons.
    pub panel_strong: Hsla,
    /// Thin panel borders.
    pub border: Hsla,
    /// Primary text.
    pub text: Hsla,
    /// Secondary text.
    pub text_muted: Hsla,
    /// Captions and placeholders.
    pub text_faint: Hsla,
    /// Accent-colored text.
    pub accent_text: Hsla,
    /// Slider and meter tracks.
    pub track: Hsla,
    /// Theme-independent colors.
    pub shared: Shared,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_clamps_and_steps() {
        assert_eq!(Percent::new(250).get(), 100);
        assert_eq!(Percent::new(40).stepped(1).get(), 45);
        assert_eq!(Percent::new(3).stepped(-1).get(), 0);
        assert_eq!(Percent::new(98).stepped(2).get(), 100);
        assert!((Percent::new(25).fraction() - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn opaque_mode_wins_over_opacity_and_blur() {
        let settings = ThemeSettings {
            window_opacity: Percent::new(10),
            opaque: true,
            ..ThemeSettings::default()
        };
        assert_eq!(
            settings.background_appearance(),
            WindowBackgroundAppearance::Opaque
        );
        assert!((settings.palette().window.a - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn blur_levels_map_to_window_backdrops() {
        let with_blur = |blur| ThemeSettings {
            blur,
            ..ThemeSettings::default()
        };
        assert_eq!(
            with_blur(BlurLevel::None).background_appearance(),
            WindowBackgroundAppearance::Transparent
        );
        assert_eq!(
            with_blur(BlurLevel::Frosted).background_appearance(),
            WindowBackgroundAppearance::Blurred
        );
        let mica = with_blur(BlurLevel::Mica).background_appearance();
        if cfg!(target_os = "windows") {
            assert_eq!(mica, WindowBackgroundAppearance::MicaBackdrop);
        } else {
            assert_eq!(mica, WindowBackgroundAppearance::Blurred);
        }
    }

    #[test]
    fn window_opacity_drives_the_window_tint() {
        for theme in ThemeKind::ALL {
            let settings = ThemeSettings {
                theme,
                window_opacity: Percent::new(30),
                ..ThemeSettings::default()
            };
            assert!((settings.palette().window.a - 0.30).abs() < 1e-6);
        }
    }

    #[test]
    fn text_panels_keep_a_minimum_density() {
        let clear = ThemeSettings {
            window_opacity: Percent::new(0),
            ..ThemeSettings::default()
        };
        let palette = clear.palette();
        assert!(palette.window.a.abs() < f32::EPSILON);
        assert!((palette.panel.a - MIN_TEXT_PANEL_ALPHA).abs() < 1e-6);
        assert!(palette.panel_strong.a > palette.panel.a);
    }

    #[test]
    fn glow_scales_with_its_setting() {
        let off = ThemeSettings {
            glow: Percent::new(0),
            ..ThemeSettings::default()
        }
        .palette();
        let full = ThemeSettings {
            glow: Percent::new(100),
            ..ThemeSettings::default()
        }
        .palette();
        assert!(off.shared.glow.a.abs() < f32::EPSILON);
        assert!(full.shared.glow.a > 0.6);
        assert!(full.shared.glow_radius > off.shared.glow_radius);
    }

    #[test]
    fn light_glass_uses_dark_text() {
        let light = ThemeSettings {
            theme: ThemeKind::LightGlass,
            ..ThemeSettings::default()
        }
        .palette();
        let dark = ThemeSettings::default().palette();
        assert!(light.text.l < 0.3);
        assert!(dark.text.l > 0.7);
    }
}
