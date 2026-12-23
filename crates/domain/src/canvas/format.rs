//! Canvas formats: aspect presets, size limits, frame-rate limits and the
//! output color of a canvas (ADR-0130).
//!
//! - [`AspectPreset`] names the shapes offered in the canvas settings:
//!   16:9, 9:16, 1:1, 4:5 and ultrawide. Each has standard sizes; any
//!   other size that passes [`check_size`] is a custom size.
//! - [`check_size`] keeps a canvas inside what every encoder backend and
//!   the NV12 pass accept: even sides (4:2:0 chroma), each side between
//!   [`MIN_CANVAS_SIDE`] and [`MAX_CANVAS_SIDE`], at most
//!   [`MAX_CANVAS_PIXELS`] pixels.
//! - [`check_frame_rate`] keeps the rate between [`MIN_CANVAS_FPS`] and
//!   [`MAX_CANVAS_FPS`] frames a second, compared exactly, with a
//!   denominator of at most [`MAX_FRAME_RATE_DENOMINATOR`].
//! - [`check_color`] accepts only Y'CbCr output colors: a canvas feeds
//!   encoders, which never take an RGB (identity matrix) stream.

use std::fmt;

use openrecord_media_core::{ColorRange, ColorSpace, FrameRate, MatrixCoefficients};
use thiserror::Error;

use super::{CanvasMode, Size};

/// Smallest width or height of a canvas, in pixels.
pub const MIN_CANVAS_SIDE: u32 = 128;
/// Largest width or height of a canvas, in pixels.
pub const MAX_CANVAS_SIDE: u32 = 8192;
/// Largest area of a canvas, in pixels: 7680×4320 (8K UHD).
pub const MAX_CANVAS_PIXELS: u64 = 7680 * 4320;
/// Slowest canvas, in frames a second.
pub const MIN_CANVAS_FPS: u32 = 1;
/// Fastest canvas, in frames a second.
pub const MAX_CANVAS_FPS: u32 = 240;
/// Largest frame-rate denominator: 1001 covers the NTSC rates
/// (24000/1001, 30000/1001, 60000/1001).
pub const MAX_FRAME_RATE_DENOMINATOR: u32 = 1001;

/// An aspect ratio in lowest terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AspectRatio {
    width: u32,
    height: u32,
}

impl AspectRatio {
    /// The ratio of `size` in lowest terms, or `None` when a side is zero.
    #[must_use]
    pub const fn of(size: Size) -> Option<Self> {
        if size.width == 0 || size.height == 0 {
            return None;
        }
        let divisor = gcd(size.width, size.height);
        Some(Self {
            width: size.width / divisor,
            height: size.height / divisor,
        })
    }

    /// The width term.
    #[must_use]
    pub const fn width(self) -> u32 {
        self.width
    }

    /// The height term.
    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }
}

impl fmt::Display for AspectRatio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.width, self.height)
    }
}

const fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    a
}

/// A canvas shape offered by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AspectPreset {
    /// 16:9 landscape.
    Widescreen,
    /// 9:16 vertical, for phone feeds.
    Vertical,
    /// 1:1 square.
    Square,
    /// 4:5 portrait, for social feeds.
    Portrait,
    /// Ultrawide, sold as "21:9": the 64:27 panels (2560×1080,
    /// 5120×2160) and the 43:18 ones (3440×1440).
    Ultrawide,
}

/// Standard sizes of each preset, smallest first.
const WIDESCREEN_SIZES: [Size; 4] = [
    Size::new(1280, 720),
    Size::new(1920, 1080),
    Size::new(2560, 1440),
    Size::new(3840, 2160),
];
const VERTICAL_SIZES: [Size; 3] = [
    Size::new(720, 1280),
    Size::new(1080, 1920),
    Size::new(1440, 2560),
];
const SQUARE_SIZES: [Size; 3] = [
    Size::new(720, 720),
    Size::new(1080, 1080),
    Size::new(1440, 1440),
];
const PORTRAIT_SIZES: [Size; 3] = [
    Size::new(864, 1080),
    Size::new(1080, 1350),
    Size::new(1440, 1800),
];
const ULTRAWIDE_SIZES: [Size; 3] = [
    Size::new(2560, 1080),
    Size::new(3440, 1440),
    Size::new(5120, 2160),
];

impl AspectPreset {
    /// Every preset, in the order the settings list them.
    pub const ALL: [Self; 5] = [
        Self::Widescreen,
        Self::Vertical,
        Self::Square,
        Self::Portrait,
        Self::Ultrawide,
    ];

    /// The ratios this preset covers, in lowest terms. Every preset has
    /// one, except [`Self::Ultrawide`], which has the two panel ratios.
    #[must_use]
    pub const fn ratios(self) -> &'static [AspectRatio] {
        match self {
            Self::Widescreen => &[AspectRatio {
                width: 16,
                height: 9,
            }],
            Self::Vertical => &[AspectRatio {
                width: 9,
                height: 16,
            }],
            Self::Square => &[AspectRatio {
                width: 1,
                height: 1,
            }],
            Self::Portrait => &[AspectRatio {
                width: 4,
                height: 5,
            }],
            Self::Ultrawide => &[
                AspectRatio {
                    width: 64,
                    height: 27,
                },
                AspectRatio {
                    width: 43,
                    height: 18,
                },
            ],
        }
    }

    /// Standard sizes, smallest first. Each passes [`check_size`].
    #[must_use]
    pub const fn sizes(self) -> &'static [Size] {
        match self {
            Self::Widescreen => &WIDESCREEN_SIZES,
            Self::Vertical => &VERTICAL_SIZES,
            Self::Square => &SQUARE_SIZES,
            Self::Portrait => &PORTRAIT_SIZES,
            Self::Ultrawide => &ULTRAWIDE_SIZES,
        }
    }

    /// The size a new canvas of this preset gets.
    #[must_use]
    pub const fn default_size(self) -> Size {
        match self {
            Self::Widescreen => WIDESCREEN_SIZES[1],
            Self::Vertical => VERTICAL_SIZES[1],
            Self::Square => SQUARE_SIZES[1],
            Self::Portrait => PORTRAIT_SIZES[1],
            Self::Ultrawide => ULTRAWIDE_SIZES[1],
        }
    }

    /// The canvas mode a canvas of this preset has: landscape shapes are
    /// PC canvases, vertical and portrait ones Mobile canvases.
    #[must_use]
    pub const fn mode(self) -> CanvasMode {
        match self {
            Self::Widescreen | Self::Ultrawide => CanvasMode::Pc,
            Self::Vertical | Self::Portrait => CanvasMode::Mobile,
            Self::Square => CanvasMode::Square,
        }
    }

    /// The preset whose ratio `size` has exactly, or `None` for a custom
    /// shape.
    #[must_use]
    pub fn of(size: Size) -> Option<Self> {
        let ratio = AspectRatio::of(size)?;
        Self::ALL
            .into_iter()
            .find(|preset| preset.ratios().contains(&ratio))
    }
}

impl fmt::Display for AspectPreset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Widescreen => "16:9",
            Self::Vertical => "9:16",
            Self::Square => "1:1",
            Self::Portrait => "4:5",
            Self::Ultrawide => "Ultrawide",
        })
    }
}

/// Why a canvas size is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CanvasSizeError {
    /// A side is below [`MIN_CANVAS_SIDE`].
    #[error("canvas {width}×{height} has a side under {MIN_CANVAS_SIDE} px")]
    TooSmall {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// A side is above [`MAX_CANVAS_SIDE`].
    #[error("canvas {width}×{height} has a side over {MAX_CANVAS_SIDE} px")]
    TooLarge {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// The area is above [`MAX_CANVAS_PIXELS`].
    #[error("canvas {width}×{height} has more than {MAX_CANVAS_PIXELS} pixels")]
    TooManyPixels {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
    /// A side is odd: 4:2:0 chroma needs even sides.
    #[error("canvas {width}×{height} has an odd side; both must be even")]
    OddSide {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
}

/// Check that `size` can be a canvas.
pub fn check_size(size: Size) -> Result<(), CanvasSizeError> {
    let Size { width, height } = size;
    if width < MIN_CANVAS_SIDE || height < MIN_CANVAS_SIDE {
        return Err(CanvasSizeError::TooSmall { width, height });
    }
    if width > MAX_CANVAS_SIDE || height > MAX_CANVAS_SIDE {
        return Err(CanvasSizeError::TooLarge { width, height });
    }
    if u64::from(width) * u64::from(height) > MAX_CANVAS_PIXELS {
        return Err(CanvasSizeError::TooManyPixels { width, height });
    }
    if width % 2 != 0 || height % 2 != 0 {
        return Err(CanvasSizeError::OddSide { width, height });
    }
    Ok(())
}

/// Why a canvas frame rate is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CanvasRateError {
    /// A term is zero.
    #[error("frame rate {num}/{den} has a zero term")]
    Invalid {
        /// Numerator.
        num: u32,
        /// Denominator.
        den: u32,
    },
    /// The denominator is above [`MAX_FRAME_RATE_DENOMINATOR`].
    #[error("frame rate {num}/{den} has a denominator over {MAX_FRAME_RATE_DENOMINATOR}")]
    Denominator {
        /// Numerator.
        num: u32,
        /// Denominator.
        den: u32,
    },
    /// The rate is outside [`MIN_CANVAS_FPS`] to [`MAX_CANVAS_FPS`].
    #[error("frame rate {num}/{den} is outside {MIN_CANVAS_FPS} to {MAX_CANVAS_FPS} fps")]
    OutOfRange {
        /// Numerator.
        num: u32,
        /// Denominator.
        den: u32,
    },
}

/// Check that `rate` can pace a canvas.
pub fn check_frame_rate(rate: FrameRate) -> Result<(), CanvasRateError> {
    let FrameRate { num, den } = rate;
    if !rate.is_valid() {
        return Err(CanvasRateError::Invalid { num, den });
    }
    if den > MAX_FRAME_RATE_DENOMINATOR {
        return Err(CanvasRateError::Denominator { num, den });
    }
    let slowest = FrameRate {
        num: MIN_CANVAS_FPS,
        den: 1,
    };
    let fastest = FrameRate {
        num: MAX_CANVAS_FPS,
        den: 1,
    };
    if slowest.exceeds(rate) || rate.exceeds(fastest) {
        return Err(CanvasRateError::OutOfRange { num, den });
    }
    Ok(())
}

/// Why a canvas output color is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum CanvasColorError {
    /// The identity matrix describes RGB, which no encoder takes.
    #[error("a canvas color must be Y'CbCr, not RGB")]
    Rgb,
}

/// Check that `color` can describe a canvas's encoded output.
pub fn check_color(color: ColorSpace) -> Result<(), CanvasColorError> {
    if color.matrix == MatrixCoefficients::Identity {
        return Err(CanvasColorError::Rgb);
    }
    Ok(())
}

/// The output colours the user chooses from for a canvas: the ones every
/// compositor converts to and every encoder of the app describes, in SDR.
/// The primaries and the transfer stay BT.709's, as the pictures are drawn
/// with them; what changes is how they are turned into Y'CbCr.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CanvasColor {
    /// BT.709 in limited range: what players and platforms expect.
    Rec709,
    /// BT.709 in full range.
    Rec709Full,
    /// The BT.601 matrix in limited range.
    Rec601,
    /// The BT.601 matrix in full range.
    Rec601Full,
}

impl CanvasColor {
    /// Every choice, the usual one first.
    pub const ALL: [Self; 4] = [
        Self::Rec709,
        Self::Rec709Full,
        Self::Rec601,
        Self::Rec601Full,
    ];

    /// The colour as frames and encoders describe it.
    #[must_use]
    pub const fn space(self) -> ColorSpace {
        let (matrix, range) = match self {
            Self::Rec709 => (MatrixCoefficients::Bt709, ColorRange::Limited),
            Self::Rec709Full => (MatrixCoefficients::Bt709, ColorRange::Full),
            Self::Rec601 => (MatrixCoefficients::Bt601, ColorRange::Limited),
            Self::Rec601Full => (MatrixCoefficients::Bt601, ColorRange::Full),
        };
        ColorSpace {
            matrix,
            range,
            ..ColorSpace::BT709_SDR
        }
    }

    /// The choice that `color` is, or `None` for a colour kept in a file
    /// that is none of them.
    #[must_use]
    pub fn of(color: ColorSpace) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.space() == color)
    }
}
