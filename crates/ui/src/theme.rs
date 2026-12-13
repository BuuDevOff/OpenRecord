//! Themes and the user's appearance settings (TASK.md 11.2,
//! `docs/design/visual-direction.md`).
//!
//! [`ThemeSettings`] is what the Appearance page of Settings edits. It resolves into a
//! [`Palette`] for the views and a [`WindowBackgroundAppearance`] for the
//! window, and is kept through the preferences port as
//! [`AppearancePreferences`].

use gpui::{Global, Hsla, Pixels, Rgba, WindowBackgroundAppearance};
use openrecord_application::ports::preferences::{
    AppearancePreferences, AppearanceTheme, BackdropMaterial,
};

use crate::tokens::{self, with_alpha};

/// The two Glass themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeKind {
    /// Graphite glass ("Darker"): black lifted towards grey.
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

/// The material the OS blurs the backdrop with. The OS draws the blur at a
/// radius it fixes; [`ThemeSettings::blur`] adds frosting on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlurMaterial {
    /// The content behind the window, blurred (acrylic on Windows).
    Acrylic,
    /// Windows 11 Mica: tinted by the wallpaper only, not by the windows
    /// behind. Falls back to [`BlurMaterial::Acrylic`] on other platforms.
    Mica,
}

impl BlurMaterial {
    /// Every material, in display order.
    pub const ALL: [Self; 2] = [Self::Acrylic, Self::Mica];

    /// User-facing name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Acrylic => "Acrylic",
            Self::Mica => "Mica",
        }
    }
}

/// A whole percentage, always within 0..=100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Percent(u8);

impl Percent {
    /// Step used by sliders and arrow keys: one whole percent.
    pub const STEP: u8 = 1;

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

/// What the Appearance page of Settings edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThemeSettings {
    /// Active theme.
    pub theme: ThemeKind,
    /// Opacity of the window background tint.
    pub window_opacity: Percent,
    /// Background blur intensity. 0 is a crisp see-through window; above
    /// it the OS blurs the backdrop and a frost veil, denser as the value
    /// grows, diffuses it further.
    pub blur: Percent,
    /// What the OS blurs the backdrop with.
    pub material: BlurMaterial,
    /// Strength of the violet glow around active controls.
    pub glow: Percent,
    /// Strength of the coloured lights behind the glass and of the
    /// reflections on its edges.
    pub light: Percent,
    /// Draw opaque surfaces instead of glass. Detecting the system
    /// "transparency off" setting automatically needs the platform adapter
    /// and is not wired yet; this switch is the manual fallback.
    pub opaque: bool,
    /// Draw the preview canvases opaque, so the desktop never shows
    /// through them whatever the window opacity. On by default.
    pub opaque_canvases: bool,
    /// Glass panels catch a light from where the pointer is
    /// (`components::pointer_sheen`), besides their fixed sheen. Off by
    /// default.
    pub pointer_sheen: bool,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            theme: ThemeKind::DarkGlass,
            window_opacity: Percent::new(70),
            blur: Percent::new(60),
            material: BlurMaterial::Acrylic,
            glow: Percent::new(20),
            light: Percent::new(50),
            opaque: false,
            opaque_canvases: true,
            pointer_sheen: false,
        }
    }
}

impl ThemeSettings {
    /// The settings `saved` describes. Percentages above 100 are clamped.
    #[must_use]
    pub fn from_preferences(saved: AppearancePreferences) -> Self {
        Self {
            theme: match saved.theme {
                AppearanceTheme::Dark => ThemeKind::DarkGlass,
                AppearanceTheme::Light => ThemeKind::LightGlass,
            },
            window_opacity: Percent::new(saved.window_opacity),
            blur: Percent::new(saved.blur),
            material: match saved.material {
                BackdropMaterial::Acrylic => BlurMaterial::Acrylic,
                BackdropMaterial::Mica => BlurMaterial::Mica,
            },
            glow: Percent::new(saved.glow),
            light: Percent::new(saved.light),
            opaque: saved.opaque,
            opaque_canvases: saved.opaque_canvases,
            pointer_sheen: saved.pointer_sheen,
        }
    }

    /// The settings as the preferences port keeps them.
    #[must_use]
    pub fn to_preferences(self) -> AppearancePreferences {
        AppearancePreferences {
            theme: match self.theme {
                ThemeKind::DarkGlass => AppearanceTheme::Dark,
                ThemeKind::LightGlass => AppearanceTheme::Light,
            },
            window_opacity: self.window_opacity.get(),
            blur: self.blur.get(),
            material: match self.material {
                BlurMaterial::Acrylic => BackdropMaterial::Acrylic,
                BlurMaterial::Mica => BackdropMaterial::Mica,
            },
            glow: self.glow.get(),
            light: self.light.get(),
            opaque: self.opaque,
            opaque_canvases: self.opaque_canvases,
            pointer_sheen: self.pointer_sheen,
        }
    }
}

/// The current appearance settings, as a GPUI global. The shell owns the
/// settings and updates this global; views observe it to redraw.
#[derive(Debug, Clone, Copy)]
pub struct Appearance {
    /// The settings.
    pub settings: ThemeSettings,
}

impl Global for Appearance {}

/// Panels that hold text never get thinner than this, whatever the window
/// opacity, so text keeps its contrast (visual direction, Accessibility).
/// At this density every text colour keeps 4.5:1, and borders and the
/// focus ring 3:1, over any backdrop (the contrast sweep in the tests).
/// The default window opacity (70 %) gives panels 0.82, above it.
pub const MIN_TEXT_PANEL_ALPHA: f32 = 0.80;

/// Density of the frost veil at full blur intensity.
pub const MAX_FROST_ALPHA: f32 = 0.35;

/// Opacity of the violet fill of a selected row, as in the scene list of
/// Production.
const SELECTED_ALPHA: f32 = 0.22;

/// `top` (alpha `top_alpha`) composited over `bottom` (alpha
/// `bottom_alpha`), both 0xRRGGBB: the single color that looks the same
/// over any backdrop.
fn over(top: u32, top_alpha: f32, bottom: u32, bottom_alpha: f32) -> Hsla {
    let channel =
        |hex: u32, shift: u32| f32::from(u8::try_from((hex >> shift) & 0xFF).unwrap_or(0)) / 255.0;
    let alpha = top_alpha + bottom_alpha * (1.0 - top_alpha);
    let mix = |shift| {
        if alpha <= f32::EPSILON {
            0.0
        } else {
            (channel(top, shift) * top_alpha
                + channel(bottom, shift) * bottom_alpha * (1.0 - top_alpha))
                / alpha
        }
    };
    Rgba {
        r: mix(16),
        g: mix(8),
        b: mix(0),
        a: alpha.clamp(0.0, 1.0),
    }
    .into()
}

impl ThemeSettings {
    /// Effective opacity of the window tint: 1 in opaque mode.
    pub fn effective_opacity(&self) -> f32 {
        if self.opaque {
            1.0
        } else {
            self.window_opacity.fraction()
        }
    }

    /// Density of the frost veil: 0 without blur and in opaque mode.
    pub fn frost_alpha(&self) -> f32 {
        if self.opaque {
            0.0
        } else {
            MAX_FROST_ALPHA * self.blur.fraction()
        }
    }

    /// The backdrop the window asks the OS for.
    pub fn background_appearance(&self) -> WindowBackgroundAppearance {
        if self.opaque {
            return WindowBackgroundAppearance::Opaque;
        }
        if self.blur.get() == 0 {
            return WindowBackgroundAppearance::Transparent;
        }
        match self.material {
            BlurMaterial::Acrylic => WindowBackgroundAppearance::Blurred,
            BlurMaterial::Mica => mica_appearance(),
        }
    }

    /// Colors resolved for the current settings.
    pub fn palette(&self) -> Palette {
        let opacity = self.effective_opacity();
        let frost = self.frost_alpha();
        let panel = (opacity + 0.12).clamp(MIN_TEXT_PANEL_ALPHA, 1.0);
        let panel_strong = (panel + 0.15).min(1.0);
        let glow = self.glow.fraction();
        let light = self.light.fraction();
        let accent = with_alpha(tokens::VIOLET_600, 1.0);
        let shared = Shared {
            accent,
            accent_hover: with_alpha(tokens::VIOLET_400, 1.0),
            accent_top: with_alpha(tokens::VIOLET_500, 1.0),
            accent_bottom: with_alpha(tokens::VIOLET_700, 1.0),
            accent_edge: with_alpha(tokens::VIOLET_400, 0.55),
            accent_rim: with_alpha(tokens::WHITE, 0.30),
            on_accent: with_alpha(tokens::WHITE, 1.0),
            glow: with_alpha(tokens::VIOLET_600, 0.55 * glow),
            glow_radius: tokens::px(4.0 + 14.0 * glow),
            drop: with_alpha(tokens::BLACK, 0.40),
            danger: with_alpha(tokens::RED_600, 1.0),
            danger_bottom: with_alpha(tokens::RED_700, 1.0),
            danger_pressed: with_alpha(tokens::RED_800, 1.0),
            knob_top: with_alpha(tokens::WHITE, 1.0),
            knob_bottom: with_alpha(tokens::PEARL_300, 1.0),
            meter_ok: with_alpha(tokens::METER_OK, 1.0),
            meter_warn: with_alpha(tokens::METER_WARN, 1.0),
            meter_clip: with_alpha(tokens::METER_CLIP, 1.0),
        };
        match self.theme {
            ThemeKind::DarkGlass => {
                let well = with_alpha(tokens::BLACK, 0.30);
                let (canvas, canvas_deep) = canvas_stops(self.opaque_canvases, well);
                Palette {
                    // The veil is the tint itself: more blur makes the glass
                    // denser, never greyer.
                    window: over(tokens::TINT_950, frost, tokens::TINT_950, opacity),
                    panel: with_alpha(tokens::GRAPHITE_800, panel),
                    panel_strong: with_alpha(tokens::GRAPHITE_700, panel_strong),
                    border: with_alpha(tokens::WHITE, 0.10),
                    control_border: with_alpha(tokens::WHITE, 0.50),
                    text: with_alpha(tokens::WHITE, 0.95),
                    text_muted: with_alpha(tokens::INK_200, 1.0),
                    text_faint: with_alpha(tokens::INK_400, 1.0),
                    error_text: with_alpha(tokens::RED_200, 1.0),
                    accent_text: with_alpha(tokens::VIOLET_200, 1.0),
                    focus_ring: with_alpha(tokens::VIOLET_300, 1.0),
                    selected: with_alpha(tokens::VIOLET_600, SELECTED_ALPHA),
                    track: with_alpha(tokens::WHITE, 0.12),
                    well,
                    well_shade: with_alpha(tokens::BLACK, 0.55),
                    canvas,
                    canvas_deep,
                    raised: with_alpha(tokens::WHITE, 0.06),
                    raised_hover: with_alpha(tokens::WHITE, 0.10),
                    specular: with_alpha(tokens::WHITE, 0.05 + 0.14 * light),
                    sheen: with_alpha(tokens::WHITE, 0.07 * light),
                    edge: with_alpha(tokens::WHITE, 0.08),
                    knob_off: with_alpha(tokens::PEARL_500, 1.0),
                    lights: [
                        with_alpha(tokens::VIOLET_600, 0.55 * light),
                        with_alpha(tokens::INDIGO_600, 0.40 * light),
                    ],
                    shared,
                }
            }
            ThemeKind::LightGlass => {
                let well = with_alpha(tokens::SLATE_900, 0.07);
                let (canvas, canvas_deep) = canvas_stops(self.opaque_canvases, well);
                Palette {
                    window: over(tokens::WHITE, frost, tokens::MIST_100, opacity),
                    panel: with_alpha(tokens::WHITE, panel),
                    panel_strong: with_alpha(tokens::SNOW_100, panel_strong),
                    // A slate hairline: white edges vanish on white panels.
                    border: with_alpha(tokens::SLATE_900, 0.10),
                    control_border: with_alpha(tokens::SLATE_900, 0.56),
                    text: with_alpha(tokens::SLATE_900, 1.0),
                    text_muted: with_alpha(tokens::SLATE_700, 1.0),
                    text_faint: with_alpha(tokens::SLATE_400, 1.0),
                    error_text: with_alpha(tokens::RED_900, 1.0),
                    accent_text: with_alpha(tokens::VIOLET_800, 1.0),
                    // The dark theme's lighter violet reaches only 2.6:1 on
                    // white; the brand violet falls under 3:1 on a well
                    // over a bright backdrop.
                    focus_ring: with_alpha(tokens::VIOLET_700, 1.0),
                    selected: with_alpha(tokens::VIOLET_600, SELECTED_ALPHA),
                    track: with_alpha(tokens::SLATE_900, 0.12),
                    well,
                    well_shade: with_alpha(tokens::SLATE_900, 0.18),
                    canvas,
                    canvas_deep,
                    raised: with_alpha(tokens::WHITE, 0.85),
                    raised_hover: with_alpha(tokens::WHITE, 1.0),
                    specular: with_alpha(tokens::WHITE, 0.55 + 0.40 * light),
                    sheen: with_alpha(tokens::WHITE, 0.40 * light),
                    edge: with_alpha(tokens::WHITE, 0.60),
                    knob_off: with_alpha(tokens::WHITE, 1.0),
                    lights: [
                        with_alpha(tokens::VIOLET_400, 0.45 * light),
                        with_alpha(tokens::ORCHID_300, 0.40 * light),
                    ],
                    shared,
                }
            }
        }
    }
}

/// The two stops of a preview canvas: the program's black when `opaque`,
/// in both themes; otherwise the theme's `well`, deepening towards ink.
fn canvas_stops(opaque: bool, well: Hsla) -> (Hsla, Hsla) {
    if opaque {
        (
            with_alpha(tokens::TINT_950, 1.0),
            with_alpha(tokens::BLACK, 1.0),
        )
    } else {
        (well, with_alpha(tokens::INK_950, well.a * 1.6))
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
    /// Upper stop of accent gradients.
    pub accent_top: Hsla,
    /// Lower stop of accent gradients.
    pub accent_bottom: Hsla,
    /// 1 px edge around accent surfaces.
    pub accent_edge: Hsla,
    /// Specular line along the top edge of accent surfaces.
    pub accent_rim: Hsla,
    /// Text and icons on the accent.
    pub on_accent: Hsla,
    /// Glow color, alpha scaled by the glow setting.
    pub glow: Hsla,
    /// Glow blur radius, scaled by the glow setting.
    pub glow_radius: Pixels,
    /// Small drop shadows under knobs and raised controls.
    pub drop: Hsla,
    /// Upper stop of Danger buttons, and their fill under the pointer.
    pub danger: Hsla,
    /// Lower stop of Danger buttons, and their border.
    pub danger_bottom: Hsla,
    /// A Danger button while pressed.
    pub danger_pressed: Hsla,
    /// Upper stop of the pearl knob gradient.
    pub knob_top: Hsla,
    /// Lower stop of the pearl knob gradient.
    pub knob_bottom: Hsla,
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
    /// Thin panel borders: a decorative hairline, the panel's fill
    /// already sets it apart.
    pub border: Hsla,
    /// Outline of a control whose edge identifies it (a switch track, the
    /// well of a segmented control, a readout): 3:1 against the surface
    /// around it over any backdrop (WCAG 2.2 non-text contrast, 1.4.11).
    pub control_border: Hsla,
    /// Primary text.
    pub text: Hsla,
    /// Secondary text.
    pub text_muted: Hsla,
    /// Captions and placeholders.
    pub text_faint: Hsla,
    /// Validation errors and invalid field borders. Red is a functional
    /// signal, never decoration; it keeps WCAG AA contrast (4.5:1) on the
    /// panels of its theme.
    pub error_text: Hsla,
    /// Accent-colored text.
    pub accent_text: Hsla,
    /// Keyboard focus ring. Keeps 3:1 contrast against the window and
    /// panels of its theme, so a focused control stands out (WCAG 2.x
    /// non-text contrast).
    pub focus_ring: Hsla,
    /// Fill of a selected row in a list, a menu or a rail: a violet tint
    /// that shows on dark and light glass alike. Text on it uses `text`
    /// or `text_muted`; `text_faint` falls under 4.5:1 on it in Light
    /// Glass.
    pub selected: Hsla,
    /// Meter tracks.
    pub track: Hsla,
    /// Sunken wells: slider rails, switch tracks, segmented controls.
    pub well: Hsla,
    /// Inner shade along the top of a well.
    pub well_shade: Hsla,
    /// Top-left stop of a preview canvas, under the program.
    pub canvas: Hsla,
    /// Bottom-right stop of a preview canvas, deeper towards ink.
    pub canvas_deep: Hsla,
    /// Raised glass: secondary buttons and chips.
    pub raised: Hsla,
    /// Raised glass under the pointer.
    pub raised_hover: Hsla,
    /// Specular line a glass surface catches along its top edge.
    pub specular: Hsla,
    /// Start of the diagonal sheen across glass panels.
    pub sheen: Hsla,
    /// The window's 1 px outline.
    pub edge: Hsla,
    /// Knob of a switch that is off.
    pub knob_off: Hsla,
    /// The two coloured lights behind the glass, alpha scaled by the
    /// light setting.
    pub lights: [Hsla; 2],
    /// Theme-independent colors.
    pub shared: Shared,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_clamps_and_steps() {
        assert_eq!(Percent::new(250).get(), 100);
        assert_eq!(Percent::new(40).stepped(1).get(), 41);
        assert_eq!(Percent::new(0).stepped(-1).get(), 0);
        assert_eq!(Percent::new(95).stepped(10).get(), 100);
        assert_eq!(Percent::new(3).stepped(-10).get(), 0);
        assert!((Percent::new(25).fraction() - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn settings_survive_the_preferences_round_trip() {
        let settings = ThemeSettings {
            theme: ThemeKind::LightGlass,
            window_opacity: Percent::new(85),
            blur: Percent::new(0),
            material: BlurMaterial::Mica,
            glow: Percent::new(35),
            light: Percent::new(100),
            opaque: true,
            opaque_canvases: false,
            pointer_sheen: true,
        };
        for each in [settings, ThemeSettings::default()] {
            let saved = each.to_preferences();
            assert!(saved.is_valid());
            assert_eq!(ThemeSettings::from_preferences(saved), each);
        }
        let out_of_range = AppearancePreferences {
            glow: 200,
            ..settings.to_preferences()
        };
        assert_eq!(
            ThemeSettings::from_preferences(out_of_range).glow,
            Percent::new(100)
        );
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
    fn blur_intensity_and_material_map_to_window_backdrops() {
        let with = |blur, material| ThemeSettings {
            blur: Percent::new(blur),
            material,
            ..ThemeSettings::default()
        };
        assert_eq!(
            with(0, BlurMaterial::Acrylic).background_appearance(),
            WindowBackgroundAppearance::Transparent
        );
        assert_eq!(
            with(0, BlurMaterial::Mica).background_appearance(),
            WindowBackgroundAppearance::Transparent
        );
        assert_eq!(
            with(5, BlurMaterial::Acrylic).background_appearance(),
            WindowBackgroundAppearance::Blurred
        );
        let mica = with(100, BlurMaterial::Mica).background_appearance();
        if cfg!(target_os = "windows") {
            assert_eq!(mica, WindowBackgroundAppearance::MicaBackdrop);
        } else {
            assert_eq!(mica, WindowBackgroundAppearance::Blurred);
        }
    }

    #[test]
    fn blur_intensity_thickens_the_frost_veil() {
        let at = |blur| ThemeSettings {
            blur: Percent::new(blur),
            window_opacity: Percent::new(30),
            ..ThemeSettings::default()
        };
        assert!(at(0).frost_alpha().abs() < f32::EPSILON);
        assert!((at(100).frost_alpha() - MAX_FROST_ALPHA).abs() < 1e-6);
        let mut last = 0.0;
        for blur in [0, 25, 50, 75, 100] {
            let window = at(blur).palette().window;
            assert!(window.a >= last, "the veil only adds density");
            last = window.a;
        }
        // 30 % tint under a 35 % veil: 1 - 0.7 × 0.65.
        assert!((last - 0.545).abs() < 1e-4);
        // On the dark glass the veil is the tint itself: denser, never
        // lighter.
        let (clear, frosted) = (at(0).palette().window, at(100).palette().window);
        assert!((frosted.l - clear.l).abs() < 1e-4);
        assert!(frosted.a > clear.a);
        let opaque = ThemeSettings {
            opaque: true,
            ..at(100)
        };
        assert!(opaque.frost_alpha().abs() < f32::EPSILON);
    }

    #[test]
    fn window_opacity_drives_the_window_tint() {
        for theme in ThemeKind::ALL {
            let settings = ThemeSettings {
                theme,
                window_opacity: Percent::new(30),
                blur: Percent::new(0),
                ..ThemeSettings::default()
            };
            assert!((settings.palette().window.a - 0.30).abs() < 1e-6);
        }
    }

    #[test]
    fn dark_glass_is_black_tinted_glass() {
        let window = ThemeSettings {
            blur: Percent::new(0),
            ..ThemeSettings::default()
        }
        .palette()
        .window;
        // RGB 10, 8, 10 whatever the opacity: only the density changes.
        let rgba = Rgba::from(window);
        let channel = |value: f32| (value * 255.0).round();
        assert_eq!(
            (channel(rgba.r), channel(rgba.g), channel(rgba.b)),
            (10.0, 8.0, 10.0)
        );
    }

    #[test]
    fn canvases_are_opaque_by_default_and_follow_their_switch() {
        for theme in ThemeKind::ALL {
            let at = |opaque_canvases| {
                ThemeSettings {
                    theme,
                    window_opacity: Percent::new(20),
                    opaque_canvases,
                    ..ThemeSettings::default()
                }
                .palette()
            };
            assert!(ThemeSettings::default().opaque_canvases);
            let solid = at(true);
            assert!((solid.canvas.a - 1.0).abs() < f32::EPSILON, "{theme:?}");
            assert!(
                (solid.canvas_deep.a - 1.0).abs() < f32::EPSILON,
                "{theme:?}"
            );
            let glass = at(false);
            assert!(
                glass.canvas.a < 1.0 && glass.canvas_deep.a < 1.0,
                "{theme:?}"
            );
            assert_eq!(glass.canvas, glass.well);
        }
    }

    #[test]
    fn text_panels_keep_a_minimum_density() {
        let clear = ThemeSettings {
            window_opacity: Percent::new(0),
            blur: Percent::new(0),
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
        assert!(full.shared.glow.a > 0.5);
        assert!(full.shared.glow_radius > off.shared.glow_radius);
        // The default glow is fixed and light: a faint halo, not a bloom.
        let default = ThemeSettings::default().palette().shared;
        assert!(default.glow.a < 0.15, "glow alpha {}", default.glow.a);
        assert!(default.glow_radius <= tokens::px(8.0));
    }

    #[test]
    fn light_scales_the_lights_and_reflections() {
        for theme in ThemeKind::ALL {
            let at = |light| {
                ThemeSettings {
                    theme,
                    light: Percent::new(light),
                    ..ThemeSettings::default()
                }
                .palette()
            };
            let (off, full) = (at(0), at(100));
            assert!(off.lights.iter().all(|light| light.a.abs() < f32::EPSILON));
            assert!(off.sheen.a.abs() < f32::EPSILON);
            assert!(full.lights.iter().all(|light| light.a > 0.3));
            assert!(full.specular.a > off.specular.a);
            // A surface always keeps a faint rim, even with the lights off.
            assert!(off.specular.a > 0.0);
        }
    }

    /// WCAG 2.x relative luminance of an opaque sRGB color
    /// (<https://www.w3.org/TR/WCAG22/#dfn-relative-luminance>).
    fn luminance(color: Hsla) -> f32 {
        let rgba = Rgba::from(color);
        let linear = |c: f32| {
            if c <= 0.040_45 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b)
    }

    /// WCAG 2.x contrast ratio between two opaque colors.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        let (light, dark) = if a > b { (a, b) } else { (b, a) };
        (light + 0.05) / (dark + 0.05)
    }

    /// The opaque colors text sits on in `theme`: the panel base, the
    /// raised panel base and the window base.
    fn opaque_bases(theme: ThemeKind) -> [Hsla; 3] {
        let base = |hex| tokens::with_alpha(hex, 1.0);
        match theme {
            ThemeKind::DarkGlass => [
                base(tokens::GRAPHITE_800),
                base(tokens::GRAPHITE_700),
                base(tokens::TINT_950),
            ],
            ThemeKind::LightGlass => [
                base(tokens::WHITE),
                base(tokens::SNOW_100),
                base(tokens::MIST_100),
            ],
        }
    }

    #[test]
    fn error_text_keeps_aa_contrast_in_both_themes() {
        for theme in ThemeKind::ALL {
            let palette = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            for base in opaque_bases(theme) {
                let ratio = contrast(palette.error_text, base);
                assert!(ratio >= 4.5, "{theme:?}: error text at {ratio:.2}:1");
            }
        }
        // The meter red alone would fail on light glass, hence RED_900.
        let meter_red = tokens::with_alpha(tokens::METER_CLIP, 1.0);
        assert!(contrast(meter_red, tokens::with_alpha(tokens::WHITE, 1.0)) < 3.0);
    }

    #[test]
    fn focus_ring_stands_out_in_both_themes() {
        for theme in ThemeKind::ALL {
            let palette = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            for base in opaque_bases(theme) {
                let ratio = contrast(palette.focus_ring, base);
                assert!(ratio >= 3.0, "{theme:?}: focus ring at {ratio:.2}:1");
            }
        }
    }

    /// WCAG 2.2 non-text contrast (1.4.11): the ring keeps 3:1 against
    /// what it is drawn on, a glass panel or a control's well (on a panel
    /// or straight on the window), at window opacities of 0, 50 and
    /// 100 %, glass or opaque, over each opaque base.
    #[test]
    fn focus_ring_stands_out_on_panels_and_wells() {
        for theme in ThemeKind::ALL {
            for opaque in [false, true] {
                for opacity in [0, 50, 100] {
                    let palette = ThemeSettings {
                        theme,
                        opaque,
                        window_opacity: Percent::new(opacity),
                        ..ThemeSettings::default()
                    }
                    .palette();
                    for base in opaque_bases(theme) {
                        let panel = flatten(palette.panel, base);
                        let surfaces = [
                            ("panel", panel),
                            ("well on a panel", flatten(palette.well, panel)),
                            ("well", flatten(palette.well, base)),
                        ];
                        for (name, surface) in surfaces {
                            let ring = flatten(palette.focus_ring, surface);
                            let ratio = contrast(ring, surface);
                            assert!(
                                ratio >= 3.0,
                                "{theme:?}, opaque {opaque}, opacity {opacity}: \
                                 ring on {name} at {ratio:.2}:1"
                            );
                        }
                    }
                }
            }
        }
    }

    /// `top`, translucent, seen over the opaque `base`.
    fn flatten(top: Hsla, base: Hsla) -> Hsla {
        let (top, base) = (Rgba::from(top), Rgba::from(base));
        let mix = |t: f32, b: f32| t * top.a + b * (1.0 - top.a);
        Hsla::from(Rgba {
            r: mix(top.r, base.r),
            g: mix(top.g, base.g),
            b: mix(top.b, base.b),
            a: 1.0,
        })
    }

    #[test]
    fn selected_rows_show_and_keep_their_text_readable() {
        for theme in ThemeKind::ALL {
            let palette = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            for base in opaque_bases(theme) {
                let fill = flatten(palette.selected, base);
                let text = contrast(palette.text_muted, fill);
                assert!(text >= 4.5, "{theme:?}: muted text at {text:.2}:1");
                let tint = contrast(fill, base);
                assert!(tint > 1.1, "{theme:?}: selection at {tint:.2}:1");
            }
        }
    }

    #[test]
    fn faint_text_keeps_aa_contrast_on_panels() {
        for theme in ThemeKind::ALL {
            let palette = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            let [panel, ..] = opaque_bases(theme);
            let ratio = contrast(palette.text_faint, panel);
            assert!(ratio >= 4.5, "{theme:?}: faint text at {ratio:.2}:1");
        }
    }

    /// What can show through a see-through window: every colour of an
    /// 8 x 8 x 8 grid over the sRGB cube (which holds black, white and
    /// the saturated primaries and secondaries), with black, white and
    /// the primaries named again so that the sweep never loses them.
    fn backdrops() -> Vec<Hsla> {
        let level = |step: u8| f32::from(step) / 7.0;
        let mut colors: Vec<Hsla> = (0..8_u8)
            .flat_map(|r| (0..8_u8).flat_map(move |g| (0..8_u8).map(move |b| (r, g, b))))
            .map(|(r, g, b)| {
                Hsla::from(Rgba {
                    r: level(r),
                    g: level(g),
                    b: level(b),
                    a: 1.0,
                })
            })
            .collect();
        colors.extend(
            [
                tokens::BLACK,
                tokens::WHITE,
                0x00FF_0000,
                0x0000_FF00,
                0x0000_00FF,
            ]
            .map(|hex| tokens::with_alpha(hex, 1.0)),
        );
        colors
    }

    /// The lowest contrast of one colour of the palette on one surface.
    struct Worst {
        ratio: f32,
        backdrop: Hsla,
    }

    /// WCAG 2.2 text contrast (1.4.3) and non-text contrast (1.4.11)
    /// over any backdrop. With the window at 0 % opacity, panels sit at
    /// their floor ([`MIN_TEXT_PANEL_ALPHA`]); blur off and at its limit
    /// ([`MAX_FROST_ALPHA`]), the window tint lies between the backdrop
    /// and the panels. Over every backdrop, through the tint, on a panel,
    /// a raised panel and a well on a panel: text, muted text, accent
    /// text and error text keep 4.5:1; control outlines and the focus
    /// ring keep 3:1. The panel hairline (`border`) is decorative and
    /// faint text is not covered (it is used for captions on solid
    /// panels; `faint_text_keeps_aa_contrast_on_panels`). Text drawn
    /// straight on the window, without a panel, is not covered either.
    /// `cargo test -p openrecord-ui --lib contrast_sweep -- --nocapture`
    /// prints the lowest ratio of each pair.
    #[test]
    fn white_text_keeps_four_and_a_half_to_one_on_every_lit_fill() {
        // Primary buttons and the segmented thumb (violet 600 to 700, 700
        // pressed), Danger buttons (red 600 to 700, 800 pressed): opaque
        // fills, so the backdrop does not matter.
        let shared = ThemeSettings::default().palette().shared;
        let fills = [
            shared.accent,
            shared.accent_bottom,
            shared.danger,
            shared.danger_bottom,
            shared.danger_pressed,
        ];
        for fill in fills {
            let ratio = contrast(shared.on_accent, fill);
            assert!(ratio >= 4.5, "white on {fill:?}: {ratio:.2}");
        }
    }

    #[test]
    fn contrast_sweep_over_any_backdrop() {
        let backdrops = backdrops();
        for theme in ThemeKind::ALL {
            let mut worst: Vec<(&str, &str, Worst)> = Vec::new();
            for blur in [0, 100] {
                let settings = ThemeSettings {
                    theme,
                    window_opacity: Percent::new(0),
                    blur: Percent::new(blur),
                    ..ThemeSettings::default()
                };
                let palette = settings.palette();
                assert!((palette.panel.a - MIN_TEXT_PANEL_ALPHA).abs() < 1e-6);
                let required = [
                    ("text", palette.text, 4.5),
                    ("text_muted", palette.text_muted, 4.5),
                    ("accent_text", palette.accent_text, 4.5),
                    ("error_text", palette.error_text, 4.5),
                    ("control_border", palette.control_border, 3.0),
                    ("focus_ring", palette.focus_ring, 3.0),
                ];
                for backdrop in &backdrops {
                    let tinted = flatten(palette.window, *backdrop);
                    let panel = flatten(palette.panel, tinted);
                    let surfaces = [
                        ("panel", panel),
                        ("panel_strong", flatten(palette.panel_strong, tinted)),
                        ("well", flatten(palette.well, panel)),
                    ];
                    for (surface_name, surface) in surfaces {
                        for (color_name, color, minimum) in required {
                            let ratio = contrast(flatten(color, surface), surface);
                            assert!(
                                ratio >= minimum,
                                "{theme:?}, blur {blur}: {color_name} on {surface_name} \
                                 at {ratio:.2}:1 over {backdrop:?}"
                            );
                            let entry = worst
                                .iter_mut()
                                .find(|(c, s, _)| *c == color_name && *s == surface_name);
                            match entry {
                                Some((_, _, low)) if ratio < low.ratio => {
                                    *low = Worst {
                                        ratio,
                                        backdrop: *backdrop,
                                    };
                                }
                                Some(_) => {}
                                None => worst.push((
                                    color_name,
                                    surface_name,
                                    Worst {
                                        ratio,
                                        backdrop: *backdrop,
                                    },
                                )),
                            }
                        }
                    }
                }
            }
            println!("{theme:?}, {} backdrops, lowest ratios:", backdrops.len());
            for (color, surface, low) in &worst {
                let rgb = Rgba::from(low.backdrop);
                println!(
                    "  {color:<14} on {surface:<12} {:.2}:1 (backdrop {:.0} {:.0} {:.0})",
                    low.ratio,
                    rgb.r * 255.0,
                    rgb.g * 255.0,
                    rgb.b * 255.0
                );
            }
        }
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
