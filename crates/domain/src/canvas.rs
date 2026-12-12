//! Canvas and canvas-mode value objects.
//!
//! A [`Canvas`] describes a single composition output: a resolution, a frame
//! rate, a color space and an orientation. Open Record supports multiple
//! independent canvases simultaneously (PC-only, mobile-only, dual, custom).

use crate::ids::CanvasId;

/// The orientation mode of a canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CanvasMode {
    /// Desktop composition, typically 16:9 or ultrawide.
    Pc,
    /// Mobile composition, typically 9:16 or 4:5.
    Mobile,
    /// Square composition for social feeds.
    Square,
    /// A caller-defined aspect ratio.
    Custom,
}

/// A 2D integer size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Size {
    /// Construct a new [`Size`].
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// A frame rate expressed as a rational number (numerator / denominator).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameRate {
    /// Numerator.
    pub num: u32,
    /// Denominator.
    pub den: u32,
}

impl FrameRate {
    /// 30 frames per second.
    pub const FPS_30: Self = Self { num: 30, den: 1 };
    /// 60 frames per second.
    pub const FPS_60: Self = Self { num: 60, den: 1 };
    /// 24000/1001 (approximately 23.976 frames per second).
    pub const FILM: Self = Self {
        num: 24_000,
        den: 1_001,
    };
}

/// A single composition output.
#[derive(Debug, Clone)]
pub struct Canvas {
    /// Identifier.
    pub id: CanvasId,
    /// User-visible name.
    pub name: String,
    /// Orientation mode.
    pub mode: CanvasMode,
    /// Resolution.
    pub size: Size,
    /// Frame rate.
    pub frame_rate: FrameRate,
}
