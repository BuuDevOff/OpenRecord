//! Platform badge: a rounded tile in the platform's brand colour.
//!
//! It shows a monogram for now. Official logos are trademarks of their
//! owners; they will replace the monogram only once a vetted, licensed
//! source has been approved by the project owner, and the monogram stays
//! the fallback for platforms without one.

use gpui::{div, prelude::*, Div, FontWeight};
use openrecord_domain::platform::PlatformInfo;

use super::panel::rim;
use crate::tokens::{px, with_alpha, BLACK, WHITE};

/// A square badge `size` logical pixels wide for `platform`.
pub fn platform_badge(platform: &PlatformInfo, size: f32) -> Div {
    let brand = platform.brand_rgb;
    let ink = if is_light(brand) { BLACK } else { WHITE };
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px((size * 0.28).round()))
        .bg(with_alpha(brand, 1.0))
        .shadow(vec![rim(with_alpha(WHITE, 0.25))])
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

/// Whether `rgb` (0xRRGGBB) is light enough to need dark text, by its
/// relative luminance (WCAG 2.x).
fn is_light(rgb: u32) -> bool {
    let channel = |shift: u32| {
        let value = f32::from(u8::try_from((rgb >> shift) & 0xFF).unwrap_or(0)) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0);
    // Above this, black text contrasts more than white text does.
    luminance > 0.179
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
}
