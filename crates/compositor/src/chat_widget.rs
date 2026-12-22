//! Chat widget sources drawn into frames (ADR-0232).
//!
//! The widget is written as one SVG and drawn by `resvg` with the system
//! fonts, as text sources are (ADR-0139): a background rectangle, then
//! one line per message from the bottom up, newest last, each with its
//! platform's badge (a rounded tile in the catalog's brand colour with the
//! platform's initial), the author's name in bold and the message. The
//! whole widget is drawn at its opacity. A line wider than the widget is
//! cut at the padding; lines that do not fit are left out from the top.
//! Messages are not wrapped yet.
//!
//! Emotes are drawn as their code, in italics: Open Record keeps no emote
//! image yet, and never fetches one while drawing.
//!
//! Every string has been sanitized for drawing by the chat service; here
//! it is also escaped for XML and stripped of what XML cannot carry, so a
//! message cannot add elements to the SVG. Message text is never logged
//! and never repeated in an error.

use std::fmt::Write as _;
use std::sync::Arc;

use openrecord_application::ports::chat::{ChatWidgetRenderer, WidgetLine};
use openrecord_domain::chat::Segment;
use openrecord_domain::platform::{self, UNBRANDED_RGB};
use openrecord_domain::source::{ChatFont, ChatWidget};
use openrecord_media_core::VideoFrame;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

use crate::text::{
    clean, escape, frame, paint, reads_right_to_left, system_fonts, END_ISOLATE,
    RIGHT_TO_LEFT_ISOLATE,
};

/// Distance between baselines, in font sizes.
const LINE_PITCH: f32 = 1.25;
/// Depth of the baseline above a line's bottom, in font sizes.
const DESCENT: f32 = 0.3;

/// Draws chat widget sources with the system fonts.
///
/// Like [`crate::SystemFontText`], building one costs nothing: the font
/// folders are scanned once per process, on the first widget drawn.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFontChatWidget;

impl SystemFontChatWidget {
    /// A renderer with the fonts installed on this system.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl ChatWidgetRenderer for SystemFontChatWidget {
    fn render(&self, widget: &ChatWidget, lines: &[WidgetLine]) -> Result<VideoFrame, String> {
        if widget.problem().is_some() {
            return Err("The chat widget's settings are out of range.".into());
        }
        let fonts = system_fonts();
        if fonts.is_empty() {
            return Err("No font is installed to draw the chat widget with.".into());
        }
        let options = Options {
            fontdb: Arc::clone(&fonts),
            ..Options::default()
        };
        let tree = Tree::from_str(&svg(widget, lines), &options)
            .map_err(|_| "The chat widget could not be drawn.".to_owned())?;
        // In range: problem() bounds both sides to 4096.
        let mut pixmap = Pixmap::new(widget.size.width, widget.size.height)
            .ok_or_else(|| "The chat widget's settings are out of range.".to_owned())?;
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        Ok(frame(&pixmap))
    }
}

/// The families tried for `font`, in turn.
pub(crate) fn families(font: ChatFont) -> &'static str {
    match font {
        ChatFont::Sans => {
            "'Segoe UI', 'Helvetica Neue', Arial, 'DejaVu Sans', 'Liberation Sans', sans-serif"
        }
        ChatFont::Serif => "Georgia, 'Times New Roman', 'DejaVu Serif', serif",
        ChatFont::Monospace => "Consolas, Menlo, 'DejaVu Sans Mono', monospace",
    }
}

/// `n` as a float: sides, sizes and counts here are far below 2^24, so
/// the value is exact.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn float(n: u32) -> f32 {
    n as f32
}

/// A line's place from the bottom as a float; a widget draws at most 100.
#[allow(clippy::cast_precision_loss)]
fn nth(n: usize) -> f32 {
    n as f32
}

/// The badge of `platform`: its brand colour and its initial.
pub(crate) fn badge(platform: &platform::PlatformId) -> (u32, String) {
    let (rgb, name) = platform::find(platform).map_or((UNBRANDED_RGB, platform.as_str()), |info| {
        (info.brand_rgb, info.name)
    });
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(String::new, |c| c.to_uppercase().collect());
    (rgb, initial)
}

/// Whether `rgb` is light enough to need dark ink.
pub(crate) fn is_light(rgb: u32) -> bool {
    let [_, red, green, blue] = rgb.to_be_bytes();
    // Rec. 709 luma in thousandths.
    u32::from(red) * 2126 + u32::from(green) * 7152 + u32::from(blue) * 722 > 128 * 10_000
}

/// The SVG of `widget` drawing `lines`.
fn svg(widget: &ChatWidget, lines: &[WidgetLine]) -> String {
    let (width, height) = (widget.size.width, widget.size.height);
    let (w, h) = (float(width), float(height));
    let size = float(widget.font_px);
    let pitch = size * LINE_PITCH;
    let spacing = float(widget.spacing_px);
    let padding = float(widget.padding_px);
    let (text_fill, text_opacity) = paint(widget.text_rgba);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\"><g opacity=\"{}\">",
        f32::from(widget.opacity_percent) / 100.0
    );
    if widget.background_rgba & 0xFF != 0 {
        let (fill, opacity) = paint(widget.background_rgba);
        let _ = write!(
            svg,
            "<rect width=\"{w}\" height=\"{h}\" rx=\"{}\" fill=\"{fill}\" \
             fill-opacity=\"{opacity}\"/>",
            padding.min(12.0)
        );
    }
    let inner_w = (w - 2.0 * padding).max(0.0);
    let inner_h = (h - 2.0 * padding).max(0.0);
    let _ = write!(
        svg,
        "<clipPath id=\"inside\"><rect x=\"{padding}\" y=\"{padding}\" width=\"{inner_w}\" \
         height=\"{inner_h}\"/></clipPath><g clip-path=\"url(#inside)\" \
         font-family=\"{}\" font-size=\"{size}\" fill=\"{text_fill}\" \
         fill-opacity=\"{text_opacity}\" xml:space=\"preserve\">",
        families(widget.font)
    );
    for (from_bottom, line) in lines.iter().rev().enumerate() {
        let bottom = h - padding - nth(from_bottom) * (pitch + spacing);
        let top = bottom - pitch;
        if top < padding {
            break;
        }
        let baseline = bottom - size * DESCENT;
        // Coming in or going (ADR-0305): fainter, and left of its place.
        let opacity = f32::from(line.look.opacity_permille.min(1000)) / 1000.0;
        let left = f32::from(line.look.shift_permille.min(1000)) / 1000.0 * -w;
        let _ = write!(
            svg,
            "<g opacity=\"{opacity}\" transform=\"translate({left} 0)\">"
        );
        let mut x = padding;
        if widget.badges {
            let (rgb, initial) = badge(&line.platform);
            let ink = if is_light(rgb) { "#000000" } else { "#ffffff" };
            let tile = top + (pitch - size) / 2.0;
            let _ = write!(
                svg,
                "<rect x=\"{x}\" y=\"{tile}\" width=\"{size}\" height=\"{size}\" rx=\"{}\" \
                 fill=\"#{rgb:06x}\" fill-opacity=\"1\"/><text x=\"{}\" y=\"{}\" \
                 font-size=\"{}\" font-weight=\"bold\" text-anchor=\"middle\" fill=\"{ink}\" \
                 fill-opacity=\"1\">{}</text>",
                size * 0.28,
                x + size / 2.0,
                tile + size * 0.72,
                size * 0.6,
                escape(&clean(&initial))
            );
            x += size * 1.4;
        }
        let author_fill = match line.author_rgb {
            Some(rgb) if widget.author_colors => format!(" fill=\"#{:06x}\"", rgb & 0x00FF_FFFF),
            _ => String::new(),
        };
        let _ = write!(
            svg,
            "<text x=\"{x}\" y=\"{baseline}\"><tspan font-weight=\"bold\"{author_fill}>{}</tspan>\
             <tspan>: </tspan>",
            escape(&clean(&line.author))
        );
        // A message read right to left is laid out so after its author.
        let message: String = line.segments.iter().map(Segment::as_text).collect();
        let right_to_left = reads_right_to_left(&message);
        if right_to_left {
            let _ = write!(svg, "<tspan>{RIGHT_TO_LEFT_ISOLATE}</tspan>");
        }
        for segment in &line.segments {
            let text = escape(&clean(segment.as_text()));
            match segment {
                Segment::Text(_) => {
                    let _ = write!(svg, "<tspan>{text}</tspan>");
                }
                Segment::Emote { .. } => {
                    let _ = write!(svg, "<tspan font-style=\"italic\">{text}</tspan>");
                }
            }
        }
        if right_to_left {
            let _ = write!(svg, "<tspan>{END_ISOLATE}</tspan>");
        }
        svg.push_str("</text></g>");
    }
    svg.push_str("</g></g></svg>");
    svg
}

#[cfg(test)]
#[path = "chat_widget/tests.rs"]
mod tests;
