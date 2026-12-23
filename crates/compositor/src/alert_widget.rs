//! Alert widget sources drawn into frames (ADR-0239).
//!
//! The alert shown is written as one SVG and drawn by `resvg` with the
//! system fonts, as chat widgets are (ADR-0232): the background, a band
//! in the accent colour along the left edge, the platform's badge, the
//! alert's sentence in bold and, under it, the viewer's message in a
//! smaller size. The whole card is drawn at the widget's opacity times the
//! look's, moved down and scaled about its centre as the look says, so an
//! animation is only a different look each frame. A sentence wider than the
//! widget goes on in a second row and a message in up to four, as far as
//! the height allows, then an ellipsis.
//!
//! Every string has been cleaned and masked by the alert's card
//! (`AlertCard::new`); here it is also escaped for XML and stripped of what
//! XML cannot carry, so a name cannot add elements to the SVG. Card text is
//! never logged and never repeated in an error.

use std::fmt::Write as _;
use std::sync::Arc;

use openrecord_application::ports::alert::AlertWidgetRenderer;
use openrecord_domain::alert::AlertCard;
use openrecord_domain::source::{AlertLook, AlertWidget};
use openrecord_media_core::VideoFrame;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::fontdb::Database;
use resvg::usvg::{Options, Tree};

use crate::chat_widget::{badge, families, float, is_light, nth};
use crate::text::{clean, escape, frame, paint, reads_right_to_left, system_fonts};
use crate::wrap::{Rows, Run};

/// The size of the viewer's message, in font sizes of the sentence.
const MESSAGE_SCALE: f32 = 0.6;

/// Most rows of the viewer's message.
const MOST_MESSAGE_ROWS: usize = 4;

/// Draws alert widget sources with the system fonts.
///
/// Like [`crate::SystemFontText`], building one costs nothing: the font
/// folders are scanned once per process, on the first widget drawn.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFontAlertWidget;

impl SystemFontAlertWidget {
    /// A renderer with the fonts installed on this system.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl AlertWidgetRenderer for SystemFontAlertWidget {
    fn render(
        &self,
        widget: &AlertWidget,
        card: Option<&AlertCard>,
        look: AlertLook,
    ) -> Result<VideoFrame, String> {
        if widget.problem().is_some() {
            return Err("The alert widget's settings are out of range.".into());
        }
        // In range: problem() bounds both sides to 4096.
        let mut pixmap = Pixmap::new(widget.size.width, widget.size.height)
            .ok_or_else(|| "The alert widget's settings are out of range.".to_owned())?;
        let Some(card) = card.filter(|_| look.opacity_permille > 0) else {
            return Ok(frame(&pixmap));
        };
        let fonts = system_fonts();
        if fonts.is_empty() {
            return Err("No font is installed to draw the alert widget with.".into());
        }
        let options = Options {
            fontdb: Arc::clone(&fonts),
            ..Options::default()
        };
        let tree = Tree::from_str(&svg(widget, card, look, &fonts), &options)
            .map_err(|_| "The alert widget could not be drawn.".to_owned())?;
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        Ok(frame(&pixmap))
    }
}

/// The SVG of `widget` drawing `card` as `look` says.
fn svg(widget: &AlertWidget, card: &AlertCard, look: AlertLook, fonts: &Arc<Database>) -> String {
    let (width, height) = (widget.size.width, widget.size.height);
    let (w, h) = (float(width), float(height));
    let size = float(widget.font_px);
    let small = (size * MESSAGE_SCALE).max(8.0);
    let padding = float(widget.padding_px);
    let band = (size / 5.0).max(4.0).min(w);
    let opacity = f32::from(widget.opacity_percent) / 100.0
        * f32::from(look.opacity_permille.min(1000))
        / 1000.0;
    let drop = f32::from(look.drop_permille.min(1000)) / 1000.0 * h;
    let scale = f32::from(look.scale_permille.min(1000)) / 1000.0;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\"><g opacity=\"{opacity}\" \
         transform=\"translate(0 {drop}) translate({cx} {cy}) scale({scale}) \
         translate({} {})\">",
        -cx, -cy
    );
    if widget.background_rgba & 0xFF != 0 {
        let (fill, fill_opacity) = paint(widget.background_rgba);
        let _ = write!(
            svg,
            "<rect width=\"{w}\" height=\"{h}\" rx=\"{}\" fill=\"{fill}\" \
             fill-opacity=\"{fill_opacity}\"/>",
            padding.min(12.0)
        );
    }
    if widget.accent_rgba & 0xFF != 0 {
        let (fill, fill_opacity) = paint(widget.accent_rgba);
        let _ = write!(
            svg,
            "<rect width=\"{band}\" height=\"{h}\" fill=\"{fill}\" \
             fill-opacity=\"{fill_opacity}\"/>"
        );
    }
    let left = band + padding;
    let inner_w = (w - left - padding).max(0.0);
    let inner_h = (h - 2.0 * padding).max(0.0);
    let (text_fill, text_opacity) = paint(widget.text_rgba);
    let _ = write!(
        svg,
        "<clipPath id=\"inside\"><rect x=\"{left}\" y=\"{padding}\" width=\"{inner_w}\" \
         height=\"{inner_h}\"/></clipPath><g clip-path=\"url(#inside)\" \
         font-family=\"{}\" fill=\"{text_fill}\" fill-opacity=\"{text_opacity}\" \
         xml:space=\"preserve\">",
        families(widget.font)
    );
    // The sentence, and the message under it, centred as a block.
    let x = left + size * 1.4;
    let (pitch, small_pitch) = (size * 1.25, small * 1.25);
    let (headline_font, message_font) = (
        format!("font-size=\"{size}\" font-weight=\"bold\""),
        format!("font-size=\"{small}\""),
    );
    let room = ((w - padding - x).max(0.0), inner_h);
    let (headline, message) = rows(
        widget,
        card,
        [(&headline_font, pitch), (&message_font, small_pitch)],
        room,
        fonts,
    );
    let above = nth(headline.len()) * pitch;
    let block = above + nth(message.len()) * small_pitch;
    let top = (h - block) / 2.0;
    let (rgb, initial) = badge(&card.platform);
    let ink = if is_light(rgb) { "#000000" } else { "#ffffff" };
    let tile = top + size * 0.125;
    let _ = write!(
        svg,
        "<rect x=\"{left}\" y=\"{tile}\" width=\"{size}\" height=\"{size}\" rx=\"{}\" \
         fill=\"#{rgb:06x}\" fill-opacity=\"1\"/><text x=\"{}\" y=\"{}\" font-size=\"{}\" \
         font-weight=\"bold\" text-anchor=\"middle\" fill=\"{ink}\" fill-opacity=\"1\">{}</text>",
        size * 0.28,
        left + size / 2.0,
        tile + size * 0.72,
        size * 0.6,
        escape(&clean(&initial))
    );
    for (row, spans) in headline.iter().enumerate() {
        let baseline = top + nth(row) * pitch + size;
        let _ = write!(
            svg,
            "<text x=\"{x}\" y=\"{baseline}\" {headline_font}>{spans}</text>"
        );
    }
    for (row, spans) in message.iter().enumerate() {
        let baseline = top + above + nth(row + 1) * small_pitch;
        let _ = write!(
            svg,
            "<text x=\"{x}\" y=\"{baseline}\" {message_font}>{spans}</text>"
        );
    }
    svg.push_str("</g></g></svg>");
    svg
}

/// The SVG spans of each row of `card`'s sentence and of its message, each
/// with its font and the height of its rows, in a `room` of pixels.
fn rows(
    widget: &AlertWidget,
    card: &AlertCard,
    [(headline_font, pitch), (message_font, small_pitch)]: [(&str, f32); 2],
    (width, height): (f32, f32),
    fonts: &Arc<Database>,
) -> (Vec<String>, Vec<String>) {
    let rows = |text: &str, style: &str, most: usize| {
        let runs = [Run {
            text: clean(text),
            style: String::new(),
        }];
        let font = format!("font-family=\"{}\" {style}", families(widget.font));
        let rows = Rows::of(&runs, &font, width, most, fonts);
        let right_to_left = reads_right_to_left(text).then_some(0);
        (0..rows.len())
            .map(|row| rows.spans(&runs, row, right_to_left))
            .collect::<Vec<String>>()
    };
    let one_small = card.message.as_ref().map_or(0.0, |_| small_pitch);
    let two = 2.0 * pitch + one_small <= height;
    let headline = rows(&card.headline, headline_font, if two { 2 } else { 1 });
    let above = nth(headline.len()) * pitch;
    let message = card.message.as_ref().map_or_else(Vec::new, |message| {
        let most = (1..=MOST_MESSAGE_ROWS)
            .rfind(|&rows| above + nth(rows) * small_pitch <= height)
            .unwrap_or(1);
        rows(message, message_font, most)
    });
    (headline, message)
}

#[cfg(test)]
#[path = "alert_widget/tests.rs"]
mod tests;
