//! Chat widget sources drawn into frames (ADR-0232).
//!
//! The widget is written as one SVG and drawn by `resvg` with the system
//! fonts, as text sources are (ADR-0139): a background rectangle, then
//! one line per message from the bottom up, newest last, each with its
//! platform's badge (a rounded tile in the catalog's brand colour with the
//! platform's initial), the author's name in bold and the message. The
//! whole widget is drawn at its opacity. A message wider than the widget
//! goes on in more rows under its author's name, at most [`MOST_ROWS`],
//! then an ellipsis; messages that do not fit are left out from the top.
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
use resvg::usvg::fontdb::Database;
use resvg::usvg::{Options, Tree};

use crate::text::{clean, escape, frame, paint, reads_right_to_left, system_fonts};
use crate::wrap::{Rows, Run};

/// Distance between baselines, in font sizes.
const LINE_PITCH: f32 = 1.25;
/// Depth of the baseline above a line's bottom, in font sizes.
const DESCENT: f32 = 0.3;
/// Most rows of one message, so that one viewer cannot fill the widget.
const MOST_ROWS: usize = 5;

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
        let tree = Tree::from_str(&svg(widget, lines, &fonts), &options)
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

/// A row's place as a float; a widget draws at most a few hundred.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn nth(n: usize) -> f32 {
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
fn svg(widget: &ChatWidget, lines: &[WidgetLine], fonts: &Arc<Database>) -> String {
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
    let font = format!(
        "font-family=\"{}\" font-size=\"{size}\"",
        families(widget.font)
    );
    let _ = write!(
        svg,
        "<clipPath id=\"inside\"><rect x=\"{padding}\" y=\"{padding}\" width=\"{inner_w}\" \
         height=\"{inner_h}\"/></clipPath><g clip-path=\"url(#inside)\" {font} \
         fill=\"{text_fill}\" fill-opacity=\"{text_opacity}\" xml:space=\"preserve\">"
    );
    // The messages start after the badges.
    let x = padding + if widget.badges { size * 1.4 } else { 0.0 };
    let most = (1..=MOST_ROWS)
        .rfind(|&rows| nth(rows) * pitch <= inner_h)
        .unwrap_or(1);
    let mut bottom = h - padding;
    for line in lines.iter().rev() {
        if bottom - pitch < padding {
            break;
        }
        let (runs, right_to_left) = runs(widget, line);
        let rows = Rows::of(&runs, &font, (w - padding - x).max(0.0), most, fonts);
        let top = bottom - nth(rows.len()) * pitch;
        if top < padding {
            break;
        }
        bottom = top - spacing;
        // Coming in or going (ADR-0305): fainter, and left of its place.
        let opacity = f32::from(line.look.opacity_permille.min(1000)) / 1000.0;
        let left = f32::from(line.look.shift_permille.min(1000)) / 1000.0 * -w;
        let _ = write!(
            svg,
            "<g opacity=\"{opacity}\" transform=\"translate({left} 0)\">"
        );
        if widget.badges {
            let (rgb, initial) = badge(&line.platform);
            let ink = if is_light(rgb) { "#000000" } else { "#ffffff" };
            let tile = top + (pitch - size) / 2.0;
            let _ = write!(
                svg,
                "<rect x=\"{padding}\" y=\"{tile}\" width=\"{size}\" height=\"{size}\" rx=\"{}\" \
                 fill=\"#{rgb:06x}\" fill-opacity=\"1\"/><text x=\"{}\" y=\"{}\" \
                 font-size=\"{}\" font-weight=\"bold\" text-anchor=\"middle\" fill=\"{ink}\" \
                 fill-opacity=\"1\">{}</text>",
                size * 0.28,
                padding + size / 2.0,
                tile + size * 0.72,
                size * 0.6,
                escape(&clean(&initial))
            );
        }
        for row in 0..rows.len() {
            let baseline = top + nth(row + 1) * pitch - size * DESCENT;
            let _ = write!(
                svg,
                "<text x=\"{x}\" y=\"{baseline}\">{}</text>",
                rows.spans(&runs, row, right_to_left)
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g></g></svg>");
    svg
}

/// `line` as styled text: the author's name, a colon and the message; and
/// the first run of the message when it reads right to left, to be laid
/// out so after its author.
fn runs(widget: &ChatWidget, line: &WidgetLine) -> (Vec<Run>, Option<usize>) {
    let author_fill = match line.author_rgb {
        Some(rgb) if widget.author_colors => format!(" fill=\"#{:06x}\"", rgb & 0x00FF_FFFF),
        _ => String::new(),
    };
    let run = |text: &str, style: String| Run {
        text: clean(text),
        style,
    };
    let mut runs = vec![
        run(&line.author, format!(" font-weight=\"bold\"{author_fill}")),
        run(": ", String::new()),
    ];
    let message = runs.len();
    runs.extend(line.segments.iter().map(|segment| {
        let style = match segment {
            Segment::Text(_) => String::new(),
            Segment::Emote { .. } => " font-style=\"italic\"".to_owned(),
        };
        run(segment.as_text(), style)
    }));
    let text: String = line.segments.iter().map(Segment::as_text).collect();
    (runs, reads_right_to_left(&text).then_some(message))
}

#[cfg(test)]
#[path = "chat_widget/tests.rs"]
mod tests;
