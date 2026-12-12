//! Platform badge: a rounded tile in the platform's brand colour.
//!
//! Platforms with a Simple Icons brand mark (`crate::assets`) show the
//! mark in one colour on the Simple Icons brand colour; the others show a
//! monogram on the catalog's `brand_rgb`. The marks are trademarks of
//! their owners, used only to identify the platform a channel streams to
//! (`assets/platforms/README.md`).

use gpui::{div, prelude::*, svg, Div, FontWeight};
use openrecord_domain::platform::PlatformInfo;

use super::panel::rim;
use crate::assets::platform_mark;
use crate::tokens::{px, with_alpha, BLACK, WHITE};

/// A square badge `size` logical pixels wide for `platform`.
pub fn platform_badge(platform: &PlatformInfo, size: f32) -> Div {
    let tile = |rgb: u32| {
        div()
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px((size * 0.28).round()))
            .bg(with_alpha(rgb, 1.0))
            .shadow(vec![rim(with_alpha(WHITE, 0.25))])
    };
    if let Some(mark) = platform_mark(platform.id) {
        let ink = if mark_needs_dark_ink(mark.rgb) {
            BLACK
        } else {
            WHITE
        };
        return tile(mark.rgb).child(
            svg()
                .path(mark.path)
                .size(px((size * 0.58).round()))
                .text_color(with_alpha(ink, 1.0)),
        );
    }
    let ink = if is_light(platform.brand_rgb) {
        BLACK
    } else {
        WHITE
    };
    tile(platform.brand_rgb)
        .text_size(px((size * 0.5).round()))
        .font_weight(FontWeight::BOLD)
        .text_color(with_alpha(ink, 0.92))
        .child(monogram(platform.name))
}

/// First letter or digit of `name`, upper-cased.
fn monogram(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(String::new, |c| c.to_uppercase().collect())
}

/// Relative luminance of `rgb` (0xRRGGBB), WCAG 2.x.
fn luminance(rgb: u32) -> f32 {
    let channel = |shift: u32| {
        let value = f32::from(u8::try_from((rgb >> shift) & 0xFF).unwrap_or(0)) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// Whether `rgb` is light enough to need dark text: above this, black
/// text contrasts more than white text does.
fn is_light(rgb: u32) -> bool {
    luminance(rgb) > 0.179
}

/// Whether a brand mark on `rgb` must be drawn in black. Marks are
/// graphics, for which WCAG 2.x asks 3:1; white keeps the brand's usual
/// look, so it is used whenever it reaches 3:1 (luminance at most 0.3).
fn mark_needs_dark_ink(rgb: u32) -> bool {
    luminance(rgb) > 0.3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monograms_take_the_first_letter_or_digit() {
        assert_eq!(monogram("Twitch"), "T");
        assert_eq!(monogram("dlive"), "D");
        assert_eq!(monogram("  9GAG"), "9");
        assert_eq!(monogram(""), "");
    }

    #[test]
    fn light_brands_get_dark_text() {
        assert!(is_light(0x0053_FC18)); // a bright green
        assert!(is_light(0x00FF_FC00)); // a bright yellow
        assert!(!is_light(0x0091_46FF)); // a violet
        assert!(is_light(0x00FF_0000)); // pure red reads better with black
        assert!(!is_light(0x00B9_1C1C)); // a dark red
    }

    #[test]
    fn marks_stay_white_while_white_reaches_three_to_one() {
        assert!(!mark_needs_dark_ink(0x00FF_0000)); // YouTube red, 4.0:1
        assert!(!mark_needs_dark_ink(0x0091_46FF)); // Twitch violet
        assert!(!mark_needs_dark_ink(0x0000_0000)); // black brands
        assert!(mark_needs_dark_ink(0x0053_FC19)); // Kick green
        assert!(mark_needs_dark_ink(0x00F3_8020)); // Cloudflare orange
        assert!(mark_needs_dark_ink(0x0026_A5E4)); // Telegram blue, white 2.8:1
    }
}
