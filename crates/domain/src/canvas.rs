//! Canvas and canvas-mode value objects.
//!
//! A [`Canvas`] describes a single composition output: a resolution, a frame
//! rate, a color space and an orientation. Open Record supports multiple
//! independent canvases simultaneously (PC-only, mobile-only, dual, custom).
//!
//! - [`format`] holds the aspect presets and the limits a canvas's size,
//!   frame rate and output color follow (ADR-0130).
//! - [`set`] holds the canvases of a profile, which of them are enabled
//!   and the setup that makes (ADR-0130).

use crate::ids::CanvasId;

/// The frame rate and output color of a canvas's settings, so that callers
/// of the canvas set need not depend on the media core themselves.
pub use openrecord_media_core::{ColorSpace, FrameRate};

pub mod format;
pub mod set;

#[cfg(test)]
mod tests;

pub use format::{
    check_color, check_frame_rate, check_size, AspectPreset, AspectRatio, CanvasColor,
    CanvasColorError, CanvasRateError, CanvasSizeError, MAX_CANVAS_FPS, MAX_CANVAS_PIXELS,
    MAX_CANVAS_SIDE, MIN_CANVAS_FPS, MIN_CANVAS_SIDE,
};
pub use set::{
    check_shape, CanvasError, CanvasSet, CanvasSettings, CanvasSetup, ConfiguredCanvas,
    MAX_CANVASES, MAX_CANVAS_NAME_BYTES,
};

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
