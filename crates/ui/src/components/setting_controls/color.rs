//! A color as the sliders of a setting move it: hue, saturation, brightness
//! and opacity.

use super::NumberRange;

/// One slider of a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ColorPart {
    Hue,
    Saturation,
    Brightness,
    Opacity,
}

impl ColorPart {
    pub(super) const ALL: [Self; 4] =
        [Self::Hue, Self::Saturation, Self::Brightness, Self::Opacity];

    /// Degrees for the hue, percents for the others.
    pub(super) const fn range(self) -> NumberRange {
        NumberRange {
            min: 0.0,
            max: match self {
                Self::Hue => 359.0,
                _ => 100.0,
            },
            step: 1.0,
        }
    }
}

/// A color by its sliders' values. It keeps a hue for a grey, which has
/// none, so that a slider does not jump while another one moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sliders {
    hue: f64,
    saturation: f64,
    brightness: f64,
    opacity: f64,
}

impl Sliders {
    pub(super) fn of([red, green, blue, alpha]: [u8; 4]) -> Self {
        let part = |part: u8| f64::from(part) / 255.0;
        let (r, g, b) = (part(red), part(green), part(blue));
        let most = r.max(g).max(b);
        let spread = most - r.min(g).min(b);
        let sixth = if spread <= 0.0 {
            0.0
        } else if red >= green && red >= blue {
            ((g - b) / spread).rem_euclid(6.0)
        } else if green >= blue {
            (b - r) / spread + 2.0
        } else {
            (r - g) / spread + 4.0
        };
        Self {
            hue: sixth * 60.0,
            saturation: if most <= 0.0 {
                0.0
            } else {
                spread / most * 100.0
            },
            brightness: most * 100.0,
            opacity: part(alpha) * 100.0,
        }
    }

    pub(super) const fn get(&self, part: ColorPart) -> f64 {
        match part {
            ColorPart::Hue => self.hue,
            ColorPart::Saturation => self.saturation,
            ColorPart::Brightness => self.brightness,
            ColorPart::Opacity => self.opacity,
        }
    }

    pub(super) const fn with(mut self, part: ColorPart, value: f64) -> Self {
        match part {
            ColorPart::Hue => self.hue = value,
            ColorPart::Saturation => self.saturation = value,
            ColorPart::Brightness => self.brightness = value,
            ColorPart::Opacity => self.opacity = value,
        }
        self
    }

    pub(super) fn color(&self) -> [u8; 4] {
        let most = self.brightness / 100.0;
        let spread = most * self.saturation / 100.0;
        let channel = |offset: f64| {
            let k = (offset + self.hue / 60.0).rem_euclid(6.0);
            byte(most - spread * k.min(4.0 - k).clamp(0.0, 1.0))
        };
        let opacity = byte(self.opacity / 100.0);
        [channel(5.0), channel(3.0), channel(1.0), opacity]
    }
}

/// `part` of 255, to the nearest.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to a byte"
)]
fn byte(part: f64) -> u8 {
    (part.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_comes_back_from_its_sliders() {
        let parts = [0_u8, 1, 51, 127, 128, 200, 254, 255];
        for red in parts {
            for green in parts {
                for blue in parts {
                    let color = [red, green, blue, 77];
                    assert_eq!(Sliders::of(color).color(), color);
                }
            }
        }
        let violet = Sliders::of([0x7c, 0x3a, 0xed, 0xff]);
        let said = ColorPart::ALL.map(|part| part.range().text(violet.get(part).round()));
        assert_eq!(said, ["262", "76", "93", "100"]);
    }

    #[test]
    fn a_grey_keeps_the_hue_it_had() {
        let grey = Sliders::of([255, 0, 0, 255])
            .with(ColorPart::Hue, 120.0)
            .with(ColorPart::Saturation, 0.0);
        assert_eq!(grey.color(), [255; 4]);
        let green = grey.with(ColorPart::Saturation, 100.0);
        assert_eq!(green.color(), [0, 255, 0, 255]);
    }
}
