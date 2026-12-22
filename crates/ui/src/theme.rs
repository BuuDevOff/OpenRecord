//! Themes and the user's appearance settings (TASK.md 11.2,
//! `docs/design/visual-direction.md`).
//!
//! [`ThemeSettings`] is what the Appearance page of Settings edits. It resolves into a
//! [`Palette`] for the views and a [`WindowBackgroundAppearance`] for the
//! window, and is kept through the preferences port as
//! [`AppearancePreferences`]. Its [`Contrast`] and
//! [`ThemeSettings::transparency`] follow the system's settings
//! instead (ADR-0157) and are never saved.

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

/// How strongly the palette sets text and controls apart from their
/// surfaces: the system's high-contrast setting, followed (ADR-0157).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Contrast {
    /// The Glass palette, held to WCAG AA.
    #[default]
    Standard,
    /// The high-contrast variant of the theme: opaque surfaces, no lights
    /// or glow, text held to 7:1 and outlines and the focus ring to 4.5:1
    /// (WCAG AAA for text, 1.4.6).
    High,
}

/// Whether surfaces may let the desktop through: the system's
/// transparency effects, followed (ADR-0157).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Transparency {
    /// As the Appearance page says.
    #[default]
    Standard,
    /// The user turned the system's effects off: surfaces and backdrop as
    /// with [`ThemeSettings::opaque`].
    Reduced,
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
    /// Draw opaque surfaces instead of glass, by the user's choice in Open
    /// Record; [`ThemeSettings::draws_opaque`] also counts the system's.
    pub opaque: bool,
    /// Draw the preview canvases opaque, so the desktop never shows
    /// through them whatever the window opacity. On by default.
    pub opaque_canvases: bool,
    /// Glass panels catch a light from where the pointer is
    /// (`components::pointer_sheen`), besides their fixed sheen. Off by
    /// default.
    pub pointer_sheen: bool,
    /// The system's high-contrast setting, which the shell follows
    /// (ADR-0157). Not a choice of the Appearance page and never saved:
    /// [`ThemeSettings::to_preferences`] leaves it out and
    /// [`ThemeSettings::from_preferences`] starts at
    /// [`Contrast::Standard`]. It changes the palette only, never the
    /// backdrop the window asks for.
    pub contrast: Contrast,
    /// The user turned the system's transparency effects off, which the
    /// shell follows (ADR-0157): surfaces and backdrop as with
    /// [`ThemeSettings::opaque`]. Not a choice of the Appearance page and
    /// never saved, like [`ThemeSettings::contrast`].
    pub transparency: Transparency,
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
            contrast: Contrast::Standard,
            transparency: Transparency::Standard,
        }
    }
}

impl ThemeSettings {
    /// The settings `saved` describes. Percentages above 100 are clamped;
    /// the contrast is [`Contrast::Standard`] and the transparency whole
    /// until the shell reads the system's.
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
            contrast: Contrast::Standard,
            transparency: Transparency::Standard,
        }
    }

    /// The settings as the preferences port keeps them, without the
    /// contrast and the reduced transparency, which are the system's.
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
/// opacity, so text keeps its contrast (visual direction, Accessibility);
/// where the window tint is thin they thicken further, to
/// [`MAX_BACKDROP_SHARE`]. Then every text colour keeps 4.5:1, and
/// outlines and the focus ring 3:1, on every panel over any backdrop
/// (`tokens::contrast`). The default window opacity (70 %) gives panels
/// 0.82, above it.
pub const MIN_TEXT_PANEL_ALPHA: f32 = 0.80;

/// Density of the frost veil at full blur intensity.
pub const MAX_FROST_ALPHA: f32 = 0.35;

/// Opacity of the violet fill of a selected row, as in the scene list of
/// Production.
const SELECTED_ALPHA: f32 = 0.22;

/// The most of the backdrop that may show through a panel that holds
/// text: what the window tint and the panel leave. Where the tint is thin
/// (under 35 % opacity without blur, under 18 % at the default blur),
/// panels thicken past [`MIN_TEXT_PANEL_ALPHA`] to keep to it, up to 87 %
/// with the window clear. At 20 % (an 80 % panel on a clear window) a
/// hovered raised panel over white let muted text fall to 3.71:1, error
/// text to 4.10:1 and the control outline to 2.78:1 on Dark Glass, and a
/// selected row over black let accent text fall to 4.25:1 on Light Glass.
pub const MAX_BACKDROP_SHARE: f32 = 0.13;

/// The most of the backdrop that may show under text on the bare window
/// (the title bar, page headers, page notes) and under a splitter's grip.
/// Where the window tint is thinner, those places are drawn on a plate
/// that makes up the difference ([`Palette::window_plate`]). Dark Glass
/// holds at what the default settings leave (70 % opacity, 60 % blur:
/// 23.7 %); in Light Glass the title bar's badges and, at little blur,
/// muted text fell to 4.11:1 there over black.
pub const fn max_window_share(theme: ThemeKind) -> f32 {
    match theme {
        ThemeKind::DarkGlass => 0.24,
        ThemeKind::LightGlass => 0.205,
    }
}

/// The share of the backdrop up to which Dark Glass faint text
/// (`INK_400`) keeps 4.5:1 in its own colour: about 6 % of a white
/// backdrop on a hovered raised panel.
const DARK_FAINT_HOLDS: f32 = 0.05;

/// The share of the backdrop up to which Light Glass faint text
/// (`SLATE_500`) keeps 4.5:1 in its own colour: about 8 % of a black
/// backdrop on a selected row.
const LIGHT_FAINT_HOLDS: f32 = 0.07;

/// Where `share` lies from `from` (0) to `to` (1), clamped: 0 up to
/// `from`, 1 from `to` on (within a rounding error, as a panel thickened
/// to `to` exactly gives).
fn ramp(share: f32, from: f32, to: f32) -> f32 {
    if share <= from {
        0.0
    } else if share >= to - 1e-6 {
        1.0
    } else {
        (share - from) / (to - from)
    }
}

/// `from` moved `t` of the way to `to`, alpha included; `from` or `to`
/// themselves at the ends.
fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    if t <= 0.0 {
        return from;
    }
    if t >= 1.0 {
        return to;
    }
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    Rgba {
        r: lerp(from.r, to.r),
        g: lerp(from.g, to.g),
        b: lerp(from.b, to.b),
        a: lerp(from.a, to.a),
    }
    .into()
}

/// Primary, muted and faint text of `theme` for panels that let `share`
/// of the backdrop through. Faint text keeps its token up to the share
/// where it holds 4.5:1, then moves to the muted colour, reached at
/// [`MAX_BACKDROP_SHARE`]; primary and muted text keep their tokens,
/// which hold up to it. The default settings let 4.3 % of the backdrop
/// through: there all three are their tokens. `tokens::contrast` sweeps
/// every opacity and blur.
fn text_colors(theme: ThemeKind, share: f32) -> (Hsla, Hsla, Hsla) {
    let (holds, text, muted, faint) = match theme {
        ThemeKind::DarkGlass => (
            DARK_FAINT_HOLDS,
            with_alpha(tokens::WHITE, 0.95),
            tokens::INK_200,
            tokens::INK_400,
        ),
        ThemeKind::LightGlass => (
            LIGHT_FAINT_HOLDS,
            with_alpha(tokens::SLATE_900, 1.0),
            tokens::SLATE_700,
            tokens::SLATE_500,
        ),
    };
    let muted = with_alpha(muted, 1.0);
    let faint = mix(
        with_alpha(faint, 1.0),
        muted,
        ramp(share, holds, MAX_BACKDROP_SHARE),
    );
    (text, muted, faint)
}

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
    /// Whether surfaces and the window's backdrop are opaque: the user
    /// asked Open Record for it, or the system for no transparency.
    pub fn draws_opaque(&self) -> bool {
        self.opaque || self.transparency == Transparency::Reduced
    }

    /// Effective opacity of the window tint: 1 in opaque mode.
    pub fn effective_opacity(&self) -> f32 {
        if self.draws_opaque() {
            1.0
        } else {
            self.window_opacity.fraction()
        }
    }

    /// Density of the frost veil: 0 without blur and in opaque mode.
    pub fn frost_alpha(&self) -> f32 {
        if self.draws_opaque() {
            0.0
        } else {
            MAX_FROST_ALPHA * self.blur.fraction()
        }
    }

    /// The share of the backdrop that shows through a glass panel: what
    /// the window tint and the panel over it leave. 0 in opaque mode;
    /// at most [`MAX_BACKDROP_SHARE`].
    pub fn backdrop_share(&self) -> f32 {
        if self.contrast == Contrast::High {
            // The high-contrast window is opaque.
            return 0.0;
        }
        (1.0 - self.window_alpha()) * (1.0 - self.panel_alpha())
    }

    /// Density of the window tint: the frost veil over the tint, 1 in
    /// opaque mode.
    fn window_alpha(&self) -> f32 {
        let frost = self.frost_alpha();
        frost + self.effective_opacity() * (1.0 - frost)
    }

    /// Density of glass panels: 12 points over the window opacity, never
    /// under [`MIN_TEXT_PANEL_ALPHA`], and thick enough that at most
    /// [`MAX_BACKDROP_SHARE`] of the backdrop shows through.
    fn panel_alpha(&self) -> f32 {
        let clear = 1.0 - self.window_alpha();
        let needed = if clear > MAX_BACKDROP_SHARE {
            1.0 - MAX_BACKDROP_SHARE / clear
        } else {
            0.0
        };
        (self.effective_opacity() + 0.12)
            .max(MIN_TEXT_PANEL_ALPHA)
            .max(needed)
            .min(1.0)
    }

    /// Density of the plate under text on the bare window, 0 while the
    /// window tint alone lets at most [`max_window_share`] through.
    fn plate_alpha(&self) -> f32 {
        let clear = 1.0 - self.window_alpha();
        let most = max_window_share(self.theme);
        if clear > most {
            1.0 - most / clear
        } else {
            0.0
        }
    }

    /// The backdrop the window asks the OS for.
    pub fn background_appearance(&self) -> WindowBackgroundAppearance {
        if self.draws_opaque() {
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
        match self.contrast {
            Contrast::Standard => self.glass_palette(),
            Contrast::High => high_contrast_palette(self.theme, self.opaque_canvases),
        }
    }

    /// The colors both themes of the Glass palette share.
    fn shared_colors(&self) -> Shared {
        let glow = self.glow.fraction();
        let accent = with_alpha(tokens::VIOLET_600, 1.0);
        Shared {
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
        }
    }

    /// The Glass palette of the current settings.
    fn glass_palette(&self) -> Palette {
        let opacity = self.effective_opacity();
        let frost = self.frost_alpha();
        let panel = self.panel_alpha();
        let (text, text_muted, text_faint) = text_colors(self.theme, self.backdrop_share());
        let panel_strong = (panel + 0.15).min(1.0);
        let plate = self.plate_alpha();
        let light = self.light.fraction();
        let shared = self.shared_colors();
        match self.theme {
            ThemeKind::DarkGlass => {
                let well = with_alpha(tokens::BLACK, 0.30);
                let (canvas, canvas_deep) = canvas_stops(self.opaque_canvases, well);
                Palette {
                    // The veil is the tint itself: more blur makes the glass
                    // denser, never greyer.
                    window: over(tokens::TINT_950, frost, tokens::TINT_950, opacity),
                    window_plate: with_alpha(tokens::TINT_950, plate),
                    panel: with_alpha(tokens::GRAPHITE_800, panel),
                    panel_strong: with_alpha(tokens::GRAPHITE_700, panel_strong),
                    border: with_alpha(tokens::WHITE, 0.10),
                    control_border: with_alpha(tokens::WHITE, 0.50),
                    text,
                    text_muted,
                    text_faint,
                    error_text: with_alpha(tokens::RED_200, 1.0),
                    accent_text: with_alpha(tokens::VIOLET_200, 1.0),
                    lit_edge: with_alpha(tokens::VIOLET_200, 1.0),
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
                    window_plate: with_alpha(tokens::WHITE, plate),
                    panel: with_alpha(tokens::WHITE, panel),
                    panel_strong: with_alpha(tokens::SNOW_100, panel_strong),
                    // A slate hairline: white edges vanish on white panels.
                    border: with_alpha(tokens::SLATE_900, 0.10),
                    control_border: with_alpha(tokens::SLATE_900, 0.56),
                    text,
                    text_muted,
                    text_faint,
                    error_text: with_alpha(tokens::RED_900, 1.0),
                    accent_text: with_alpha(tokens::VIOLET_800, 1.0),
                    lit_edge: with_alpha(tokens::VIOLET_800, 1.0),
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
                    knob_off: with_alpha(tokens::SLATE_400, 1.0),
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

/// The high-contrast variant of `theme` (ADR-0157): every surface opaque,
/// so no backdrop shows whatever the window opacity and blur; no coloured
/// lights, sheen or glow; one text colour for primary text and one for
/// muted and faint text, each at least 7:1 on every surface; outlines,
/// the lit edge and the focus ring at least 4.5:1; accent and Danger
/// fills under white text at least 7:1 (`tokens::contrast`).
fn high_contrast_palette(theme: ThemeKind, opaque_canvases: bool) -> Palette {
    let solid = |hex| with_alpha(hex, 1.0);
    let (accent_hover, accent_edge) = match theme {
        ThemeKind::DarkGlass => (tokens::VIOLET_300, tokens::VIOLET_300),
        ThemeKind::LightGlass => (tokens::VIOLET_700, tokens::VIOLET_800),
    };
    let shared = Shared {
        accent: solid(tokens::VIOLET_800),
        accent_hover: solid(accent_hover),
        accent_top: solid(tokens::VIOLET_700),
        accent_bottom: solid(tokens::VIOLET_800),
        accent_edge: solid(accent_edge),
        accent_rim: with_alpha(tokens::WHITE, 0.0),
        on_accent: solid(tokens::WHITE),
        glow: with_alpha(tokens::VIOLET_600, 0.0),
        glow_radius: tokens::px(0.0),
        drop: with_alpha(tokens::BLACK, 0.40),
        danger: solid(tokens::RED_800),
        danger_bottom: solid(tokens::RED_900),
        danger_pressed: solid(tokens::RED_900),
        knob_top: solid(tokens::WHITE),
        knob_bottom: solid(tokens::PEARL_300),
        meter_ok: solid(tokens::METER_OK),
        meter_warn: solid(tokens::METER_WARN),
        meter_clip: solid(tokens::METER_CLIP),
    };
    let none = |hex| with_alpha(hex, 0.0);
    match theme {
        ThemeKind::DarkGlass => {
            let well = solid(tokens::BLACK);
            let (canvas, canvas_deep) = canvas_stops(opaque_canvases, well);
            Palette {
                window: solid(tokens::BLACK),
                window_plate: none(tokens::BLACK),
                panel: solid(tokens::TINT_950),
                panel_strong: solid(tokens::GRAPHITE_800),
                border: with_alpha(tokens::WHITE, 0.55),
                control_border: solid(tokens::WHITE),
                text: solid(tokens::WHITE),
                text_muted: solid(tokens::INK_200),
                text_faint: solid(tokens::INK_200),
                error_text: solid(tokens::RED_200),
                accent_text: solid(tokens::VIOLET_200),
                lit_edge: solid(tokens::VIOLET_200),
                focus_ring: solid(tokens::VIOLET_300),
                selected: with_alpha(tokens::VIOLET_800, 0.55),
                track: with_alpha(tokens::WHITE, 0.30),
                well,
                well_shade: none(tokens::BLACK),
                canvas,
                canvas_deep,
                raised: with_alpha(tokens::WHITE, 0.10),
                raised_hover: with_alpha(tokens::WHITE, 0.16),
                specular: none(tokens::WHITE),
                sheen: none(tokens::WHITE),
                edge: with_alpha(tokens::WHITE, 0.55),
                knob_off: solid(tokens::PEARL_300),
                lights: [none(tokens::VIOLET_600), none(tokens::INDIGO_600)],
                shared,
            }
        }
        ThemeKind::LightGlass => {
            let well = with_alpha(tokens::SLATE_900, 0.07);
            let (canvas, canvas_deep) = canvas_stops(opaque_canvases, well);
            Palette {
                window: solid(tokens::WHITE),
                window_plate: none(tokens::WHITE),
                panel: solid(tokens::WHITE),
                // Menus and tooltips stay white: their outline sets them
                // apart, and a tint would take muted text under 7:1 on a
                // selected row.
                panel_strong: solid(tokens::WHITE),
                border: with_alpha(tokens::SLATE_900, 0.55),
                control_border: solid(tokens::SLATE_900),
                text: solid(tokens::SLATE_900),
                text_muted: solid(tokens::SLATE_700),
                text_faint: solid(tokens::SLATE_700),
                error_text: solid(tokens::RED_900),
                accent_text: solid(tokens::VIOLET_800),
                lit_edge: solid(tokens::VIOLET_800),
                focus_ring: solid(tokens::VIOLET_800),
                selected: with_alpha(tokens::VIOLET_600, 0.12),
                track: with_alpha(tokens::SLATE_900, 0.30),
                well,
                well_shade: none(tokens::SLATE_900),
                canvas,
                canvas_deep,
                raised: with_alpha(tokens::SLATE_900, 0.04),
                raised_hover: with_alpha(tokens::SLATE_900, 0.08),
                specular: none(tokens::WHITE),
                sheen: none(tokens::WHITE),
                edge: with_alpha(tokens::SLATE_900, 0.55),
                knob_off: solid(tokens::SLATE_700),
                lights: [none(tokens::VIOLET_400), none(tokens::ORCHID_300)],
                shared,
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
    /// Plate under what is drawn on the bare window: the title bar, the
    /// pages of Settings and the Marketplace, and the splitters. Clear, or
    /// nearly, at the default settings and denser as the window tint thins, so text
    /// there keeps 4.5:1 at any window opacity and blur.
    pub window_plate: Hsla,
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
    /// Secondary text. Brighter (Dark) or darker (Light) than its token
    /// when the panels let much of the backdrop through, so it keeps
    /// 4.5:1 on every panel at any window opacity and blur.
    pub text_muted: Hsla,
    /// Captions and placeholders, on panels only: never on the bare
    /// window. Moves towards muted, then primary text as the panels thin
    /// (like `text_muted`), so it keeps 4.5:1 on every panel at any
    /// window opacity and blur.
    pub text_faint: Hsla,
    /// Validation errors and invalid field borders. Red is a functional
    /// signal, never decoration; it keeps WCAG AA contrast (4.5:1) on the
    /// panels of its theme.
    pub error_text: Hsla,
    /// Accent-colored text.
    pub accent_text: Hsla,
    /// Outline of a lit control: a switch that is on and the fill of a
    /// slider. The violet fill itself falls under 3:1 against a panel
    /// over some backdrops (near 1:1 on Dark Glass over white); this
    /// outline keeps 3:1 against every panel over any backdrop, so the
    /// lit part shows whatever the fill does (WCAG 2.2, 1.4.11;
    /// `tokens/contrast.rs`).
    pub lit_edge: Hsla,
    /// Keyboard focus ring. Keeps 3:1 contrast against the window and
    /// panels of its theme, so a focused control stands out (WCAG 2.x
    /// non-text contrast).
    pub focus_ring: Hsla,
    /// Fill of a selected row in a list, a menu or a rail: a violet tint
    /// that shows on dark and light glass alike. Every text colour keeps
    /// 4.5:1 on it (`tokens/contrast.rs`).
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
    fn no_system_transparency_draws_as_the_opaque_choice_and_is_never_saved() {
        for theme in ThemeKind::ALL {
            let glass = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            };
            let asked = ThemeSettings {
                opaque: true,
                ..glass
            };
            let followed = ThemeSettings {
                transparency: Transparency::Reduced,
                ..glass
            };
            assert_eq!(
                followed.background_appearance(),
                WindowBackgroundAppearance::Opaque
            );
            assert_eq!(
                format!("{:?}", followed.palette()),
                format!("{:?}", asked.palette())
            );
            assert!(followed.backdrop_share().abs() < f32::EPSILON);
            // With the effects on, the glass is the one there was before,
            // and the user's own choice is not touched.
            assert_ne!(
                glass.background_appearance(),
                WindowBackgroundAppearance::Opaque
            );
            assert_eq!(followed.to_preferences(), glass.to_preferences());
            assert!(!followed.to_preferences().opaque);
        }
    }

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
            contrast: Contrast::Standard,
            transparency: Transparency::Standard,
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
    fn high_contrast_comes_from_the_system_and_is_never_saved() {
        let high = ThemeSettings {
            theme: ThemeKind::LightGlass,
            glow: Percent::new(80),
            contrast: Contrast::High,
            ..ThemeSettings::default()
        };
        let saved = high.to_preferences();
        assert_eq!(
            saved,
            ThemeSettings {
                contrast: Contrast::Standard,
                ..high
            }
            .to_preferences()
        );
        let restored = ThemeSettings::from_preferences(saved);
        assert_eq!(restored.contrast, Contrast::Standard);
        assert_eq!(
            restored,
            ThemeSettings {
                contrast: Contrast::Standard,
                ..high
            }
        );
        assert_eq!(ThemeSettings::default().contrast, Contrast::Standard);
    }

    #[test]
    fn high_contrast_is_opaque_and_unlit_whatever_the_glass_settings() {
        for theme in ThemeKind::ALL {
            for (opacity, blur, glow, light, opaque) in [
                (0, 0, 100, 100, false),
                (0, 100, 100, 100, false),
                (70, 60, 20, 50, false),
                (100, 0, 0, 0, true),
            ] {
                let standard = ThemeSettings {
                    theme,
                    window_opacity: Percent::new(opacity),
                    blur: Percent::new(blur),
                    glow: Percent::new(glow),
                    light: Percent::new(light),
                    opaque,
                    ..ThemeSettings::default()
                };
                let high = ThemeSettings {
                    contrast: Contrast::High,
                    ..standard
                };
                let palette = high.palette();
                let case = format!("{theme:?} {opacity} {blur} {glow} {light} {opaque}");
                for (name, color) in [
                    ("window", palette.window),
                    ("panel", palette.panel),
                    ("panel_strong", palette.panel_strong),
                    ("text", palette.text),
                    ("control_border", palette.control_border),
                    ("focus_ring", palette.focus_ring),
                ] {
                    assert!((color.a - 1.0).abs() < f32::EPSILON, "{case}: {name}");
                }
                for (name, color) in [
                    ("light 0", palette.lights[0]),
                    ("light 1", palette.lights[1]),
                    ("sheen", palette.sheen),
                    ("specular", palette.specular),
                    ("glow", palette.shared.glow),
                ] {
                    assert!(color.a.abs() < f32::EPSILON, "{case}: {name}");
                }
                assert!(high.backdrop_share().abs() < f32::EPSILON, "{case}");
                // The palette only: the window keeps the backdrop it asked
                // for, which the high-contrast window covers.
                assert_eq!(
                    high.background_appearance(),
                    standard.background_appearance(),
                    "{case}"
                );
            }
            // A dark theme stays dark and a light one light.
            let high = ThemeSettings {
                theme,
                contrast: Contrast::High,
                ..ThemeSettings::default()
            }
            .palette();
            let window = Rgba::from(high.window);
            let dark = window.r + window.g + window.b < 1.5;
            assert_eq!(dark, theme == ThemeKind::DarkGlass, "{theme:?}");
        }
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
        assert!(palette.panel.a >= MIN_TEXT_PANEL_ALPHA);
        assert!((clear.backdrop_share() - MAX_BACKDROP_SHARE).abs() < 1e-4);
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

    /// WCAG 2.2 text contrast (1.4.3) and non-text contrast (1.4.11)
    /// over any backdrop. With the window at 0 % opacity, panels let the
    /// most of the backdrop through ([`MAX_BACKDROP_SHARE`]); blur off
    /// and at its limit ([`MAX_FROST_ALPHA`]), the window tint lies
    /// between the backdrop and the panels. Over every backdrop, through
    /// the tint, on a panel, a dense panel and a well on a panel: text,
    /// muted, faint, accent and error text keep 4.5:1; control outlines,
    /// the focus ring and the outline of a lit control keep 3:1. The
    /// panel hairline (`border`) is decorative. Text drawn straight on
    /// the window, without a panel, is not covered: at 0 % opacity
    /// nothing lies between it and the backdrop. `tokens::contrast`
    /// sweeps every surface over the whole range of opacity and blur.
    /// `cargo test -p openrecord-ui --lib contrast_sweep -- --nocapture`
    /// prints the lowest ratio of each pair.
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
                assert!(palette.panel.a >= MIN_TEXT_PANEL_ALPHA);
                let required = [
                    ("text", palette.text, 4.5),
                    ("text_muted", palette.text_muted, 4.5),
                    ("text_faint", palette.text_faint, 4.5),
                    ("accent_text", palette.accent_text, 4.5),
                    ("error_text", palette.error_text, 4.5),
                    ("control_border", palette.control_border, 3.0),
                    ("focus_ring", palette.focus_ring, 3.0),
                    ("lit_edge", palette.lit_edge, 3.0),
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
    fn secondary_text_keeps_its_tokens_at_the_default_settings() {
        let defaults = ThemeSettings::default();
        assert!(defaults.backdrop_share() < DARK_FAINT_HOLDS);
        assert!(defaults.backdrop_share() < LIGHT_FAINT_HOLDS);
        let dark = defaults.palette();
        let light = ThemeSettings {
            theme: ThemeKind::LightGlass,
            ..defaults
        }
        .palette();
        let same = |a: Hsla, hex: u32| a == tokens::with_alpha(hex, 1.0);
        assert!(same(dark.text_muted, tokens::INK_200));
        assert!(same(dark.text_faint, tokens::INK_400));
        assert!(same(light.text_muted, tokens::SLATE_700));
        assert!(same(light.text_faint, tokens::SLATE_500));
    }

    #[test]
    fn faint_text_moves_to_the_muted_colour_as_the_panels_thin() {
        for theme in ThemeKind::ALL {
            let token = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            for blur in [0, 60, 100] {
                let at = |opacity| {
                    ThemeSettings {
                        theme,
                        window_opacity: Percent::new(opacity),
                        blur: Percent::new(blur),
                        ..ThemeSettings::default()
                    }
                    .palette()
                };
                // Primary and muted text keep their tokens; faint text
                // never outshines muted text, and never moves away from
                // it as the panels thin.
                let gap = |a: Hsla, b: Hsla| (a.l - b.l).abs();
                let mut previous = 0.0;
                for opacity in (0..=100).rev() {
                    let palette = at(opacity);
                    assert_eq!(palette.text, token.text);
                    assert_eq!(palette.text_muted, token.text_muted);
                    let apart = gap(palette.text_faint, palette.text_muted);
                    assert!(apart <= gap(token.text_faint, token.text_muted) + 1e-4);
                    assert!(apart >= 0.0 && (opacity == 100 || apart <= previous + 1e-4));
                    previous = apart;
                }
            }
            // With the window clear, faint text is the muted colour.
            let clear = ThemeSettings {
                theme,
                window_opacity: Percent::new(0),
                blur: Percent::new(0),
                ..ThemeSettings::default()
            }
            .palette();
            assert_eq!(clear.text_faint, clear.text_muted, "{theme:?}");
        }
    }

    #[test]
    fn panels_thicken_where_the_window_tint_is_thin() {
        for theme in ThemeKind::ALL {
            for opacity in 0..=100 {
                for blur in [0, 10, 60, 100] {
                    let settings = ThemeSettings {
                        theme,
                        window_opacity: Percent::new(opacity),
                        blur: Percent::new(blur),
                        ..ThemeSettings::default()
                    };
                    let share = settings.backdrop_share();
                    assert!(share <= MAX_BACKDROP_SHARE + 1e-6, "{opacity} % {blur} %");
                    assert!(settings.palette().panel.a >= MIN_TEXT_PANEL_ALPHA - 1e-6);
                }
            }
        }
        let at = |opacity, blur| ThemeSettings {
            window_opacity: Percent::new(opacity),
            blur: Percent::new(blur),
            ..ThemeSettings::default()
        };
        // A clear window: 87 % panels. The default settings and a clear
        // window at full blur keep the density they had.
        assert!((at(0, 0).palette().panel.a - 0.87).abs() < 1e-4);
        assert!((at(70, 60).palette().panel.a - 0.82).abs() < 1e-4);
        assert!((at(0, 100).palette().panel.a - MIN_TEXT_PANEL_ALPHA).abs() < 1e-4);
        let opaque = ThemeSettings {
            opaque: true,
            ..at(0, 0)
        };
        assert!(opaque.backdrop_share().abs() < f32::EPSILON);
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
