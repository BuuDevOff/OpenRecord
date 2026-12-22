//! Text sources drawn into frames (ADR-0139).
//!
//! A [`TextRasterizer`] turns the settings of a text source into one RGBA8
//! frame, straight alpha, sized to the text: the compositors then place it
//! like a still image. The text is user content: an adapter never logs it
//! and never repeats it in an error.

use openrecord_domain::source::{SourceKind, TextAlign, TextOutline};
use openrecord_media_core::VideoFrame;

/// What a text source draws.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TextLayout {
    /// The text; lines are separated by `\n`.
    pub text: String,
    /// Font size in pixels.
    pub size_px: u32,
    /// Fill colour as `0xRRGGBBAA`.
    pub rgba: u32,
    /// How the lines line up.
    pub align: TextAlign,
    /// The line drawn around the glyphs, if any.
    pub outline: Option<TextOutline>,
}

impl TextLayout {
    /// The layout of `kind`, if it is a text source.
    #[must_use]
    pub fn of(kind: &SourceKind) -> Option<Self> {
        match kind {
            SourceKind::Text {
                text,
                size_px,
                rgba,
                align,
                outline,
            } => Some(Self {
                text: text.clone(),
                size_px: *size_px,
                rgba: *rgba,
                align: *align,
                outline: *outline,
            }),
            _ => None,
        }
    }
}

/// Draws text sources.
pub trait TextRasterizer: Send + Sync {
    /// Draw `layout` into an RGBA8 frame with straight alpha, transparent
    /// where there is no ink, sized to the text and its outline. Text with
    /// no visible glyph gives a transparent frame of the size its lines
    /// take.
    ///
    /// # Errors
    ///
    /// Why the text cannot be drawn (no font, a frame past the
    /// compositors' limits), in one sentence for the user that never
    /// quotes the text.
    fn rasterize(&self, layout: &TextLayout) -> Result<VideoFrame, String>;
}
