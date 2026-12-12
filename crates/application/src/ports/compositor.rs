//! Compositor port (ADR-0011).
//!
//! The full scene compositor (many sources, transforms, filters, GPU) comes
//! later. This port starts with what a single-source recording needs:
//! rendering one captured frame onto a canvas in the encoder's format.

use std::fmt;

use openrecord_media_core::{ColorSpace, PixelFormat, VideoFrame};
use thiserror::Error;

/// Size, pixel format and color space of a canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasFormat {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel format the canvas is rendered in.
    pub pixel_format: PixelFormat,
    /// Color space the canvas is rendered in.
    pub color_space: ColorSpace,
}

/// Errors raised by compositors.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CompositorError {
    /// The canvas or source format is not supported by this backend.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A frame does not match what it claims to be.
    #[error("invalid frame: {0}")]
    InvalidFrame(String),
}

/// Renders a single source frame onto a canvas: scaled to fit while
/// keeping its aspect ratio, centered on black, and converted to the
/// canvas pixel format and color space. The output keeps the input's
/// presentation timestamp.
pub trait FrameConverter: Send + fmt::Debug {
    /// The canvas this converter renders.
    fn canvas(&self) -> CanvasFormat;

    /// Render `frame` onto the canvas.
    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError>;
}
