//! WCAG 2.2 contrast of every text colour and every identifying control
//! colour of the palette on every surface it is drawn on, in both themes:
//! opaque and as glass at the default settings over 27 backdrops, and
//! over 517 backdrops at every window opacity and blur.
//!
//! Text needs 4.5:1 (success criterion 1.4.3; the type scale has no text
//! large enough for 3:1, so every text colour is held to 4.5:1); control
//! outlines, the focus ring, the knob of a switch and the outline of a
//! lit control need 3:1 (1.4.11).
//!
//! The high-contrast palette (ADR-0157) is held higher: every text colour
//! to 7:1 (1.4.6, level AAA) and every identifying control colour to
//! 4.5:1, on every surface, the bare window included, at every window
//! opacity and blur.
//! `cargo test -p openrecord-ui --lib tokens::contrast -- --nocapture`
//! prints the lowest ratio of each pair.

use gpui::{Hsla, Rgba};

use crate::theme::{Contrast, Palette, Percent, ThemeKind, ThemeSettings};
use crate::tokens::with_alpha;

/// WCAG 2.2 minimum for text (1.4.3, level AA).
const TEXT: f32 = 4.5;
/// WCAG 2.2 minimum for the parts that identify a control and its state
/// (1.4.11, level AA).
const CONTROL: f32 = 3.0;
/// WCAG 2.2 enhanced minimum for text (1.4.6, level AAA): the
/// high-contrast palette holds every text colour to it.
const TEXT_HIGH: f32 = 7.0;
/// What the high-contrast palette holds outlines, the lit edge, the knob
/// and the focus ring to: the AA minimum for text, above 1.4.11's 3:1.
const CONTROL_HIGH: f32 = 4.5;

/// WCAG 2.2 relative luminance of an opaque sRGB colour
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

/// WCAG 2.2 contrast ratio between two opaque colours.
fn ratio(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    let (light, dark) = if a > b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

/// `top`, maybe translucent, seen over the opaque `base`.
fn over(top: Hsla, base: Hsla) -> Hsla {
    let (top, base) = (Rgba::from(top), Rgba::from(base));
    let mix = |t: f32, b: f32| t * top.a + b * (1.0 - top.a);
    Hsla::from(Rgba {
        r: mix(top.r, base.r),
        g: mix(top.g, base.g),
        b: mix(top.b, base.b),
        a: 1.0,
    })
}

/// What shows through a see-through window: the 27 colours whose
/// channels are 0, 50 % or 100 % (black, white, grey, the primaries and
/// secondaries and the colours between).
fn backdrops() -> Vec<Hsla> {
    let level = |step: u8| f32::from(step) / 2.0;
    (0..3_u8)
        .flat_map(|r| (0..3_u8).flat_map(move |g| (0..3_u8).map(move |b| (r, g, b))))
        .map(|(r, g, b)| {
            Hsla::from(Rgba {
                r: level(r),
                g: level(g),
                b: level(b),
                a: 1.0,
            })
        })
        .collect()
}

/// Where a colour is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// The bare window: the title bar, page headers and splitters, on
    /// their plate where the tint is thin.
    Window,
    /// A glass panel.
    Panel,
    /// A dense panel: menus, tooltips, the transport bar's chips.
    PanelStrong,
    /// Raised glass on a panel: secondary buttons and chips.
    Raised,
    /// Raised glass under the pointer: a hovered button or menu row.
    RaisedHover,
    /// A selected row on a panel.
    Selected,
    /// A selected row in a menu.
    SelectedStrong,
    /// A well on a panel: fields, sliders, switch tracks.
    Well,
    /// A well on a dense panel.
    WellStrong,
}

impl Surface {
    const ALL: [Self; 9] = [
        Self::Window,
        Self::Panel,
        Self::PanelStrong,
        Self::Raised,
        Self::RaisedHover,
        Self::Selected,
        Self::SelectedStrong,
        Self::Well,
        Self::WellStrong,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Panel => "panel",
            Self::PanelStrong => "panel_strong",
            Self::Raised => "raised",
            Self::RaisedHover => "raised_hover",
            Self::Selected => "selected",
            Self::SelectedStrong => "selected in a menu",
            Self::Well => "well",
            Self::WellStrong => "well in a menu",
        }
    }

    /// The opaque colour of this surface over `backdrop`.
    fn over(self, palette: &Palette, backdrop: Hsla) -> Hsla {
        let window = over(palette.window, backdrop);
        // What the views put between the tint and bare-window text.
        let plate = over(palette.window_plate, window);
        let panel = over(palette.panel, window);
        let strong = over(palette.panel_strong, window);
        match self {
            Self::Window => plate,
            Self::Panel => panel,
            Self::PanelStrong => strong,
            Self::Raised => over(palette.raised, panel),
            Self::RaisedHover => over(palette.raised_hover, panel),
            Self::Selected => over(palette.selected, panel),
            Self::SelectedStrong => over(palette.selected, strong),
            Self::Well => over(palette.well, panel),
            Self::WellStrong => over(palette.well, strong),
        }
    }
}

/// Picks one colour out of a palette.
type PaletteColor = fn(&Palette) -> Hsla;

/// One colour of the palette, the surfaces it is drawn on and the ratio
/// it needs there.
struct Pair {
    name: &'static str,
    color: PaletteColor,
    on: &'static [Surface],
    minimum: f32,
}

/// Every surface but the bare window.
const PANELS: &[Surface] = &[
    Surface::Panel,
    Surface::PanelStrong,
    Surface::Raised,
    Surface::RaisedHover,
    Surface::Selected,
    Surface::SelectedStrong,
    Surface::Well,
    Surface::WellStrong,
];

/// The wells a switch track is drawn as.
const WELLS: &[Surface] = &[Surface::Well, Surface::WellStrong];

/// Every pair the views draw. Captions (faint text) sit on panels; the
/// bare window carries the title bar with its badges, page headers and
/// notes in primary and muted text, the errors of a Settings page and the
/// splitters' grips.
const PAIRS: &[Pair] = &[
    Pair {
        name: "text",
        color: |p| p.text,
        on: &Surface::ALL,
        minimum: TEXT,
    },
    Pair {
        name: "text_muted",
        color: |p| p.text_muted,
        on: &Surface::ALL,
        minimum: TEXT,
    },
    Pair {
        name: "text_faint",
        color: |p| p.text_faint,
        on: PANELS,
        minimum: TEXT,
    },
    Pair {
        name: "accent_text",
        color: |p| p.accent_text,
        // The title bar's badges sit on the bare window.
        on: &Surface::ALL,
        minimum: TEXT,
    },
    Pair {
        name: "error_text",
        color: |p| p.error_text,
        // Settings pages put an error under their header, outside panels.
        on: &Surface::ALL,
        minimum: TEXT,
    },
    Pair {
        name: "control_border",
        color: |p| p.control_border,
        on: &Surface::ALL,
        minimum: CONTROL,
    },
    Pair {
        name: "focus_ring",
        color: |p| p.focus_ring,
        on: &Surface::ALL,
        minimum: CONTROL,
    },
    Pair {
        name: "knob_off",
        color: |p| p.knob_off,
        on: WELLS,
        minimum: CONTROL,
    },
    Pair {
        name: "lit_edge",
        color: |p| p.lit_edge,
        // The grip of a splitter being dragged is on the bare window.
        on: &Surface::ALL,
        minimum: CONTROL,
    },
];

/// The settings checked for `theme`: opaque, and glass at the default
/// window opacity and blur.
fn settings(theme: ThemeKind) -> [(&'static str, ThemeSettings); 2] {
    let glass = ThemeSettings {
        theme,
        ..ThemeSettings::default()
    };
    [
        (
            "opaque",
            ThemeSettings {
                opaque: true,
                ..glass
            },
        ),
        ("glass", glass),
    ]
}

/// The lowest ratio of one pair, and a failure line for every surface
/// and backdrop where it falls under its minimum.
fn check(pair: &Pair, theme: ThemeKind, failures: &mut Vec<String>) -> f32 {
    let mut lowest = f32::MAX;
    for (mode, settings) in settings(theme) {
        let palette = settings.palette();
        // Opaque, the backdrop does not show: one is enough.
        let backdrops = if settings.draws_opaque() {
            vec![with_alpha(0, 1.0)]
        } else {
            backdrops()
        };
        let color = (pair.color)(&palette);
        for surface in pair.on {
            for backdrop in &backdrops {
                let under = surface.over(&palette, *backdrop);
                let contrast = ratio(over(color, under), under);
                lowest = lowest.min(contrast);
                if contrast < pair.minimum {
                    let rgb = Rgba::from(*backdrop);
                    failures.push(format!(
                        "{theme:?} {mode}: {} on {} at {contrast:.2}:1 \
                         (backdrop {:.0} {:.0} {:.0}), needs {}:1",
                        pair.name,
                        surface.name(),
                        rgb.r * 255.0,
                        rgb.g * 255.0,
                        rgb.b * 255.0,
                        pair.minimum,
                    ));
                }
            }
        }
    }
    lowest
}

#[test]
fn every_text_and_control_colour_meets_wcag_aa_on_its_surfaces() {
    let mut failures = Vec::new();
    for theme in ThemeKind::ALL {
        println!("{theme:?}, lowest ratios:");
        for pair in PAIRS {
            let lowest = check(pair, theme, &mut failures);
            println!("  {:<15} {lowest:.2}:1", pair.name);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn text_on_lit_fills_meets_wcag_aa() {
    // Primary and Danger buttons, the segmented thumb and a switch that
    // is on: opaque fills, the same in both themes.
    let shared = ThemeSettings::default().palette().shared;
    let fills = [
        ("accent", shared.accent),
        ("accent_bottom", shared.accent_bottom),
        ("danger", shared.danger),
        ("danger_bottom", shared.danger_bottom),
        ("danger_pressed", shared.danger_pressed),
    ];
    for (name, fill) in fills {
        let text = ratio(shared.on_accent, fill);
        assert!(text >= TEXT, "on_accent on {name} at {text:.2}:1");
    }
    // The knob of a switch that is on, against the lit track.
    for knob in [shared.knob_top, shared.knob_bottom] {
        for track in [shared.accent_top, shared.accent_bottom] {
            let contrast = ratio(knob, track);
            assert!(contrast >= CONTROL, "knob at {contrast:.2}:1");
        }
    }
}

/// What can show through a see-through window, as in the sweep of
/// `theme.rs`: an 8 x 8 x 8 grid over the sRGB cube, then black, white and
/// the saturated primaries named again.
fn busy_backdrops() -> Vec<Hsla> {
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
            0x0000_0000,
            0x00FF_FFFF,
            0x00FF_0000,
            0x0000_FF00,
            0x0000_00FF,
        ]
        .map(|hex| with_alpha(hex, 1.0)),
    );
    colors
}

/// Glass settings in `theme` at window opacity every `opacity_step`
/// points and blur every `blur_step` from 0 to 100 %, the other settings
/// at their defaults.
fn glass_settings(theme: ThemeKind, opacity_step: usize, blur_step: usize) -> Vec<ThemeSettings> {
    (0..=100_u8)
        .step_by(opacity_step)
        .flat_map(|opacity| {
            (0..=100_u8)
                .step_by(blur_step)
                .map(move |blur| (opacity, blur))
        })
        .map(|(opacity, blur)| ThemeSettings {
            theme,
            window_opacity: Percent::new(opacity),
            blur: Percent::new(blur),
            ..ThemeSettings::default()
        })
        .collect()
}

/// The lowest ratio of each of `colors` on its surfaces over each of
/// `backdrops` at each of `settings`, and where it falls. The surfaces of
/// each setting and backdrop are composited once for every colour.
fn lowest_on(
    settings: &[ThemeSettings],
    backdrops: &[Hsla],
    colors: &[(PaletteColor, &[Surface])],
) -> Vec<(f32, String)> {
    let mut lowest = vec![(f32::MAX, String::new()); colors.len()];
    for settings in settings {
        let palette = settings.palette();
        for backdrop in backdrops {
            let unders = Surface::ALL.map(|surface| (surface, surface.over(&palette, *backdrop)));
            for ((color, on), low) in colors.iter().zip(lowest.iter_mut()) {
                let color = color(&palette);
                for (surface, under) in unders.iter().filter(|(s, _)| on.contains(s)) {
                    let contrast = ratio(over(color, *under), *under);
                    if contrast < low.0 {
                        let rgb = Rgba::from(*backdrop);
                        *low = (
                            contrast,
                            format!(
                                "on {} at {} % opacity, {} % blur, backdrop {:.0} {:.0} {:.0}",
                                surface.name(),
                                settings.window_opacity.get(),
                                settings.blur.get(),
                                rgb.r * 255.0,
                                rgb.g * 255.0,
                                rgb.b * 255.0,
                            ),
                        );
                    }
                }
            }
        }
    }
    lowest
}

/// Checks every pair on its surfaces over `backdrops` at
/// `settings` of each theme, printing the lowest ratios under `title`.
fn check_surfaces(
    title: &str,
    settings: impl Fn(ThemeKind) -> Vec<ThemeSettings>,
    backdrops: &[Hsla],
) {
    let colors: Vec<(PaletteColor, &[Surface])> =
        PAIRS.iter().map(|pair| (pair.color, pair.on)).collect();
    let mut failures = Vec::new();
    for theme in ThemeKind::ALL {
        println!("{theme:?}, {title}, lowest ratios:");
        let lowest = lowest_on(&settings(theme), backdrops, &colors);
        for (pair, (low, at)) in PAIRS.iter().zip(lowest) {
            println!("  {:<15} {low:.2}:1 {at}", pair.name);
            if low < pair.minimum {
                failures.push(format!(
                    "{theme:?}: {} at {low:.2}:1 {at}, needs {}:1",
                    pair.name, pair.minimum
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_colour_meets_wcag_aa_over_busy_backdrops() {
    // 517 backdrops, window opacity every 5 points and blur every 10.
    check_surfaces(
        "517 backdrops, opacity every 5 and blur every 10",
        |theme| glass_settings(theme, 5, 10),
        &busy_backdrops(),
    );
}

#[test]
fn every_colour_meets_wcag_aa_at_every_whole_opacity_and_blur() {
    // Every setting the sliders can take (whole percents), over the 27
    // backdrops: the lowest ratios of the sweep above all fall on black
    // or white, which these hold.
    check_surfaces(
        "27 backdrops, every opacity and blur",
        |theme| glass_settings(theme, 1, 1),
        &backdrops(),
    );
}

#[test]
fn the_plate_is_faint_at_the_default_settings_and_clear_where_nothing_shows_through() {
    for (theme, at_default, at_clear) in [
        (ThemeKind::DarkGlass, 0.0, 0.76),
        (ThemeKind::LightGlass, 0.135, 0.795),
    ] {
        let default = ThemeSettings {
            theme,
            ..ThemeSettings::default()
        };
        let plate = default.palette().window_plate.a;
        assert!((plate - at_default).abs() < 1e-3, "{theme:?}: {plate}");
        let opaque = ThemeSettings {
            opaque: true,
            ..default
        };
        assert!(opaque.palette().window_plate.a.abs() < f32::EPSILON);
        let clear = ThemeSettings {
            window_opacity: Percent::new(0),
            blur: Percent::new(0),
            ..default
        };
        let plate = clear.palette().window_plate.a;
        assert!((plate - at_clear).abs() < 1e-3, "{theme:?}: {plate}");
    }
}

#[test]
fn a_lit_control_shows_by_its_outline_where_its_fill_does_not() {
    // The violet of a switch that is on and of a slider's fill, at both
    // ends of their gradients: measured, not required. Where it falls
    // under 3:1 against the panel, the lit outline still shows the
    // control's extent (the pair `lit_edge` above holds it to 3:1).
    let colors: [(PaletteColor, &[Surface]); 4] = [
        (|p| p.shared.accent_bottom, PANELS),
        (|p| p.shared.accent_top, PANELS),
        (|p| p.shared.accent_hover, PANELS),
        (|p| p.lit_edge, PANELS),
    ];
    let names = [
        "fill accent_bottom",
        "fill accent_top",
        "fill accent_hover",
        "outline",
    ];
    for theme in ThemeKind::ALL {
        let settings = glass_settings(theme, 5, 10);
        let lowest = lowest_on(&settings, &busy_backdrops(), &colors);
        for (name, (low, at)) in names.iter().zip(&lowest) {
            println!("{theme:?}: lit {name} {low:.2}:1 {at}");
        }
        let (edge, at) = &lowest[3];
        assert!(
            *edge >= CONTROL,
            "{theme:?}: lit outline at {edge:.2}:1 {at}"
        );
    }
}

#[test]
fn the_check_catches_a_colour_that_fails() {
    // White text on the light panel must be reported.
    let pair = Pair {
        name: "white",
        color: |_| with_alpha(0x00FF_FFFF, 1.0),
        on: &[Surface::Panel],
        minimum: TEXT,
    };
    let mut failures = Vec::new();
    let lowest = check(&pair, ThemeKind::LightGlass, &mut failures);
    assert!(lowest < 1.1, "{lowest}");
    // Once opaque, and once over each of the 27 backdrops as glass.
    assert_eq!(failures.len(), 1 + backdrops().len(), "{failures:?}");
}

/// The ratio the high-contrast palette holds `pair` to.
fn high_minimum(pair: &Pair) -> f32 {
    if pair.minimum >= TEXT {
        TEXT_HIGH
    } else {
        CONTROL_HIGH
    }
}

/// The high-contrast settings of `theme`: glass at window opacity every
/// 5 points and blur every 10, and opaque.
fn high_contrast_settings(theme: ThemeKind) -> Vec<ThemeSettings> {
    let mut settings = glass_settings(theme, 5, 10);
    settings.push(ThemeSettings {
        theme,
        opaque: true,
        ..ThemeSettings::default()
    });
    settings
        .into_iter()
        .map(|settings| ThemeSettings {
            contrast: Contrast::High,
            ..settings
        })
        .collect()
}

#[test]
fn the_high_contrast_palette_meets_wcag_aaa_on_every_surface() {
    // Every pair on every surface it is drawn on, the bare window
    // included, over the 517 backdrops at every opacity and blur step:
    // the high-contrast window is opaque, so none of them shows.
    let colors: Vec<(PaletteColor, &[Surface])> =
        PAIRS.iter().map(|pair| (pair.color, pair.on)).collect();
    let mut failures = Vec::new();
    for theme in ThemeKind::ALL {
        println!("{theme:?}, high contrast, lowest ratios:");
        let lowest = lowest_on(&high_contrast_settings(theme), &busy_backdrops(), &colors);
        for (pair, (low, at)) in PAIRS.iter().zip(lowest) {
            let minimum = high_minimum(pair);
            println!("  {:<15} {low:.2}:1 {at}", pair.name);
            if low < minimum {
                failures.push(format!(
                    "{theme:?} high contrast: {} at {low:.2}:1 {at}, needs {minimum}:1",
                    pair.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn text_on_lit_fills_meets_wcag_aaa_in_high_contrast() {
    for theme in ThemeKind::ALL {
        let shared = ThemeSettings {
            theme,
            contrast: Contrast::High,
            ..ThemeSettings::default()
        }
        .palette()
        .shared;
        let fills = [
            ("accent", shared.accent),
            ("accent_top", shared.accent_top),
            ("accent_bottom", shared.accent_bottom),
            ("danger", shared.danger),
            ("danger_bottom", shared.danger_bottom),
            ("danger_pressed", shared.danger_pressed),
        ];
        for (name, fill) in fills {
            let text = ratio(shared.on_accent, fill);
            assert!(
                text >= TEXT_HIGH,
                "{theme:?}: on_accent on {name} at {text:.2}:1"
            );
        }
        for knob in [shared.knob_top, shared.knob_bottom] {
            for track in [shared.accent_top, shared.accent_bottom] {
                let contrast = ratio(knob, track);
                assert!(
                    contrast >= CONTROL_HIGH,
                    "{theme:?}: knob at {contrast:.2}:1"
                );
            }
        }
    }
}

#[test]
fn the_high_contrast_palette_is_above_the_standard_one() {
    // On the surface where each pair is weakest, the high-contrast
    // palette never does worse than the standard one at its defaults.
    for theme in ThemeKind::ALL {
        let standard = ThemeSettings {
            theme,
            ..ThemeSettings::default()
        };
        let high = ThemeSettings {
            contrast: Contrast::High,
            ..standard
        };
        for pair in PAIRS {
            let colors: [(PaletteColor, &[Surface]); 1] = [(pair.color, pair.on)];
            let (low_standard, _) = lowest_on(&[standard], &backdrops(), &colors)[0].clone();
            let (low_high, at) = lowest_on(&[high], &backdrops(), &colors)[0].clone();
            assert!(
                low_high + 0.01 >= low_standard.min(TEXT_HIGH),
                "{theme:?}: {} {low_high:.2}:1 {at}, standard {low_standard:.2}:1",
                pair.name
            );
        }
    }
}
