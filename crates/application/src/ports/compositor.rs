//! Compositor port (ADR-0011, ADR-0017, ADR-0028).
//!
//! [`FrameConverter`] renders one captured frame onto a canvas in the
//! encoder's format, for single-source recordings. [`SceneComposer`]
//! renders a whole scene onto a canvas in the encoder's format, for the
//! program canvas (ADR-0061 section 14). [`Scene`] and [`Layer`]
//! describe what the layer compositor draws: sources back to front, each
//! with a rectangle, a crop, a rotation and an opacity. They are plain
//! values so the program preview use case can build them; the compositor
//! adapter draws them.

use std::fmt;

use openrecord_media_core::{ColorSpace, FrameStorage, PixelFormat, VideoFrame};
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

    /// Where the frames returned by [`convert`](Self::convert) live. The
    /// encoder fed by this converter must take frames from the same
    /// storage ([`VideoEncoder::input_storage`]); a recording refuses
    /// plans where they differ (ADR-0017). CPU by default.
    ///
    /// [`VideoEncoder::input_storage`]: crate::ports::encoding::VideoEncoder::input_storage
    fn output_storage(&self) -> FrameStorage {
        FrameStorage::Cpu
    }
}

/// Renders a [`Scene`] onto a canvas in the encoder's format: the layers
/// back to front over the scene's background, converted to the canvas
/// pixel format and color space (ADR-0061 section 14).
pub trait SceneComposer: Send + fmt::Debug {
    /// The canvas this composer renders.
    fn canvas(&self) -> CanvasFormat;

    /// Render `scene`, whose layers name `sources` by index, into a frame
    /// of the canvas stamped `pts`.
    ///
    /// # Errors
    ///
    /// A source or a layer this composer cannot draw.
    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: openrecord_media_core::Timestamp,
    ) -> Result<VideoFrame, CompositorError>;

    /// Where the frames returned by [`compose`](Self::compose) live; the
    /// encoder fed by them must take frames from the same storage
    /// (ADR-0017). CPU by default.
    fn output_storage(&self) -> FrameStorage {
        FrameStorage::Cpu
    }
}

/// How a layer is mixed with what lies under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BlendMode {
    /// Source over: `color · alpha + below · (1 − alpha)`, where `alpha` is
    /// the source's straight alpha times the layer opacity.
    #[default]
    Normal,
}

/// A rectangle on the canvas, in pixels. It may be fractional and may
/// extend past the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width, greater than zero.
    pub width: f32,
    /// Height, greater than zero.
    pub height: f32,
}

impl Rect {
    /// The rectangle at `(x, y)` of `width` × `height`.
    #[must_use]
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A rectangle of a source, in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crop {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width, at least 1.
    pub width: u32,
    /// Height, at least 1.
    pub height: u32,
}

/// One source drawn on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Index of the layer's source in the slice given to `compose`.
    pub source: usize,
    /// Part of the source to draw; `None` draws all of it.
    pub crop: Option<Crop>,
    /// Where the cropped source lands before rotation. The crop is scaled
    /// to the rectangle's size.
    pub rect: Rect,
    /// Clockwise rotation about the rectangle's center, in degrees.
    pub rotation_degrees: f32,
    /// From 0 (invisible) to 1 (opaque); multiplies the source's alpha.
    pub opacity: f32,
    /// How the layer is mixed with the layers below.
    pub blend: BlendMode,
}

impl Layer {
    /// All of source `source`, opaque and unrotated, scaled to `rect`.
    #[must_use]
    pub fn new(source: usize, rect: Rect) -> Self {
        Self {
            source,
            crop: None,
            rect,
            rotation_degrees: 0.0,
            opacity: 1.0,
            blend: BlendMode::Normal,
        }
    }
}

/// Layers drawn back to front over a solid background.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    /// R'G'B' of the canvas under every layer.
    pub background: [u8; 3],
    /// Layers, back to front.
    pub layers: Vec<Layer>,
}
