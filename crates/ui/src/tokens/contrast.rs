//! WCAG 2.2 contrast of every text colour and every identifying control
//! colour of the palette on every surface it is drawn on, in both themes,
//! opaque and as glass at the default settings over 27 backdrops.
//!
//! Text needs 4.5:1 (success criterion 1.4.3; the type scale has no text
//! large enough for 3:1, so every text colour is held to 4.5:1); control
//! outlines, the focus ring and the knob of a switch need 3:1 (1.4.11).
//! `theme.rs` adds the sweep at the thinnest panels over 517 backdrops.
//! `cargo test -p openrecord-ui --lib tokens::contrast -- --nocapture`
//! prints the lowest ratio of each pair.

use gpui::{Hsla, Rgba};

use crate::theme::{Palette, ThemeKind, ThemeSettings};
use crate::tokens::with_alpha;

/// WCAG 2.2 minimum for text (1.4.3, level AA).
const TEXT: f32 = 4.5;
/// WCAG 2.2 minimum for the parts that identify a control and its state
/// (1.4.11, level AA).
const CONTROL: f32 = 3.0;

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
    /// The bare window: the title bar and page headers.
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
        let panel = over(palette.panel, window);
        let strong = over(palette.panel_strong, window);
        match self {
            Self::Window => window,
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

/// One colour of the palette, the surfaces it is drawn on and the ratio
/// it needs there.
struct Pair {
    name: &'static str,
    color: fn(&Palette) -> Hsla,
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

/// Every pair the views draw. Captions, accent and error text sit on
/// panels; the bare window carries only the title bar and page headers,
/// in primary and muted text.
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
        on: PANELS,
        minimum: TEXT,
    },
    Pair {
        name: "error_text",
        color: |p| p.error_text,
        on: PANELS,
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
        let backdrops = if settings.opaque {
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
