//! Text sources drawn into frames (ADR-0139).
//!
//! The text is written as SVG `<text>`, one element per line, and drawn by
//! `resvg`: `usvg` shapes it with the system fonts (with font fallback for
//! glyphs the first family lacks) and `tiny-skia` fills it. All three are
//! already in the build through GPUI. An outline is the glyphs' stroke,
//! twice as wide and painted under the fill, so it shows its full width
//! outside the glyphs; joins are round.
//!
//! Layout is done twice. The first pass places every line at the left
//! edge to measure it: the advance box of each line (its width, the
//! font's ascent and descent) and its ink with the outline. The second
//! pass moves each line by its alignment inside the widest one, and the
//! frame covers every advance box and every ink box, plus one pixel, so
//! that nothing is clipped and the frame does not change size as letters
//! with descenders come and go. Lines are 1.2 font sizes apart.
//!
//! A line whose first letter is of a right-to-left script is laid out
//! right to left ([`directed`]): `usvg` takes every line as a
//! left-to-right one otherwise. A glyph the first family lacks comes from
//! an installed face of the same weight and style if one has it.
//!
//! The frame is RGBA8 with straight alpha, as still images are, and
//! transparent where there is no ink. The text is the user's content: it
//! is never logged and never repeated in an error.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use openrecord_application::ports::text::{TextLayout, TextRasterizer};
use openrecord_domain::source::TextAlign;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{fontdb, FallbackSelectionFn, FontResolver, Node, Options, Tree};

/// Largest frame side, as the compositors accept.
pub const MAX_TEXT_SIDE: u32 = 16_384;
/// Most pixels in one frame: 32 megapixels, 128 MB.
pub const MAX_TEXT_PIXELS: u64 = 32 * 1024 * 1024;

/// Distance between baselines, in font sizes.
const LINE_PITCH: f32 = 1.2;
/// Families tried in turn; `sans-serif` lets `usvg` pick any font left.
const FAMILIES: &str =
    "'Segoe UI', 'Helvetica Neue', Arial, 'DejaVu Sans', 'Liberation Sans', sans-serif";

/// The system fonts, loaded once for the process.
pub(crate) fn system_fonts() -> Arc<fontdb::Database> {
    static FONTS: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    Arc::clone(FONTS.get_or_init(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    }))
}

/// Draws text sources with the system fonts.
///
/// Building one costs nothing: the font folders are scanned once per
/// process, on the first text drawn or [`SystemFontText::has_fonts`], so
/// on the thread that draws, never on the one that builds the app.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFontText;

impl SystemFontText {
    /// A rasterizer with the fonts installed on this system.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Whether any font was found. The first call in the process scans
    /// the font folders.
    #[must_use]
    pub fn has_fonts(&self) -> bool {
        !system_fonts().is_empty()
    }

    fn parse(svg: &str, fonts: &Arc<fontdb::Database>) -> Result<Tree, String> {
        let options = Options {
            fontdb: Arc::clone(fonts),
            font_resolver: FontResolver {
                select_fallback: same_look_fallback(),
                ..FontResolver::default()
            },
            ..Options::default()
        };
        Tree::from_str(svg, &options).map_err(|_| CANNOT_DRAW.to_owned())
    }
}

/// The installed face to draw a character the font of a text lacks with:
/// the first one that has it of the weight, style and width asked for,
/// else the first one that has it. `usvg`'s own choice is the first
/// installed face that has it, bold, light or italic alike.
fn same_look_fallback() -> FallbackSelectionFn<'static> {
    let any = FontResolver::default_fallback_selector();
    Box::new(move |c, used, fonts| {
        let look = |id: fontdb::ID, fonts: &fontdb::Database| {
            fonts
                .face(id)
                .map(|face| (face.weight, face.style, face.stretch))
        };
        let wanted = look(*used.first()?, fonts);
        let mut passed = used.to_vec();
        let mut first = None;
        while let Some(found) = any(c, &passed, fonts) {
            if look(found, fonts) == wanted {
                return Some(found);
            }
            first = first.or(Some(found));
            passed.push(found);
        }
        first
    })
}

const CANNOT_DRAW: &str = "The text could not be drawn.";

/// What the first pass measured of one line, relative to its own baseline
/// origin `(0, i × pitch)`.
#[derive(Debug, Clone, Copy)]
struct Measured {
    /// Advance box: left, top, right, bottom.
    advance: [f32; 4],
    /// Ink with the outline: left, top, right, bottom.
    ink: [f32; 4],
}

impl TextRasterizer for SystemFontText {
    fn rasterize(&self, layout: &TextLayout) -> Result<VideoFrame, String> {
        let fonts = system_fonts();
        if fonts.is_empty() {
            return Err("No font is installed to draw text with.".into());
        }
        let size = float(layout.size_px.max(1));
        let pitch = size * LINE_PITCH;
        let lines: Vec<String> = layout
            .text
            .split('\n')
            .map(|line| directed(clean(line)))
            .collect();
        let outline = layout.outline.map(|o| (float(o.width_px.max(1)), o.rgba));

        // First pass: every line at the left edge.
        let origins: Vec<f32> = vec![0.0; lines.len()];
        let tree = Self::parse(
            &svg(&lines, &origins, 0.0, pitch, layout, outline, 1, 1),
            &fonts,
        )?;
        let measured: Vec<Option<Measured>> = (0..lines.len())
            .map(|index| measure(&tree, index))
            .collect();

        // Default metrics for lines with nothing to measure.
        let ascent = measured
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.map(|m| nth(i) * pitch - m.advance[1]))
            .fold(size * 0.8, f32::max);
        let descent = measured
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.map(|m| m.advance[3] - nth(i) * pitch))
            .fold(size * 0.2, f32::max);
        let widest = measured
            .iter()
            .flatten()
            .map(|m| m.advance[2] - m.advance[0])
            .fold(0.0, f32::max);
        let share = match layout.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.0,
        };
        let shifts: Vec<f32> = measured
            .iter()
            .map(|m| m.map_or(0.0, |m| (widest - (m.advance[2] - m.advance[0])) * share))
            .collect();

        // The frame covers every line box and every ink box.
        let last = nth(lines.len() - 1) * pitch;
        let mut bounds = [0.0, -ascent, widest.max(1.0), last + descent];
        for (m, shift) in measured.iter().zip(&shifts) {
            if let Some(m) = m {
                for rect in [m.advance, m.ink] {
                    bounds[0] = bounds[0].min(rect[0] + shift);
                    bounds[1] = bounds[1].min(rect[1]);
                    bounds[2] = bounds[2].max(rect[2] + shift);
                    bounds[3] = bounds[3].max(rect[3]);
                }
            }
        }
        let left = bounds[0].floor() - 1.0;
        let top = bounds[1].floor() - 1.0;
        let width = side(bounds[2].ceil() + 1.0 - left)?;
        let height = side(bounds[3].ceil() + 1.0 - top)?;
        if u64::from(width) * u64::from(height) > MAX_TEXT_PIXELS {
            return Err(too_large());
        }

        // Second pass: each line at its place in the frame.
        let origins: Vec<f32> = shifts.iter().map(|shift| shift - left).collect();
        let tree = Self::parse(
            &svg(
                &lines, &origins, -top, pitch, layout, outline, width, height,
            ),
            &fonts,
        )?;
        let mut pixmap = Pixmap::new(width, height).ok_or_else(too_large)?;
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        Ok(frame(&pixmap))
    }
}

/// `n` as a float: frame sides, line counts and font sizes are far below
/// 2^24, so the value is exact.
#[allow(clippy::cast_precision_loss)]
fn float(n: u32) -> f32 {
    n as f32
}

/// Line `n`'s number as a float; a text has at most a few thousand lines.
#[allow(clippy::cast_precision_loss)]
fn nth(n: usize) -> f32 {
    n as f32
}

fn too_large() -> String {
    format!(
        "The text is too large to draw: at most {MAX_TEXT_SIDE} pixels a side and {} megapixels.",
        MAX_TEXT_PIXELS / (1024 * 1024)
    )
}

/// A frame side from a measured length.
fn side(length: f32) -> Result<u32, String> {
    if length.is_finite() && length >= 1.0 && length <= float(MAX_TEXT_SIDE) {
        // In range, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Ok(length as u32)
    } else {
        Err(too_large())
    }
}

/// The measures of line `index`, if it drew anything.
fn measure(tree: &Tree, index: usize) -> Option<Measured> {
    let Some(Node::Text(text)) = tree.node_by_id(&line_id(index)) else {
        return None;
    };
    let advance = text.bounding_box();
    let ink = text.abs_stroke_bounding_box();
    Some(Measured {
        advance: [
            advance.left(),
            advance.top(),
            advance.right(),
            advance.bottom(),
        ],
        ink: [ink.left(), ink.top(), ink.right(), ink.bottom()],
    })
}

fn line_id(index: usize) -> String {
    format!("l{index}")
}

/// `line` without what XML cannot carry: control characters (a carriage
/// return included) and the two noncharacters XML forbids.
pub(crate) fn clean(line: &str) -> String {
    line.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .collect()
}

/// Whether `text` reads right to left: its first letter, digits and
/// punctuation passed over, is of a right-to-left script (the first strong
/// character of the Unicode bidirectional algorithm, rules P2 and P3).
pub(crate) fn reads_right_to_left(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(|c| {
        matches!(
            c,
            // Hebrew to Arabic Extended-A, the Hebrew and Arabic
            // presentation forms, and the right-to-left blocks of the
            // supplementary plane.
            '\u{0590}'..='\u{08FF}'
                | '\u{FB1D}'..='\u{FDFF}'
                | '\u{FE70}'..='\u{FEFF}'
                | '\u{10800}'..='\u{10FFF}'
                | '\u{1E800}'..='\u{1EFFF}'
        )
    })
}

/// Starts a part laid out right to left on its own, ended by
/// [`END_ISOLATE`]. Neither character draws anything.
pub(crate) const RIGHT_TO_LEFT_ISOLATE: char = '\u{2067}';
/// Ends the part [`RIGHT_TO_LEFT_ISOLATE`] started.
pub(crate) const END_ISOLATE: char = '\u{2069}';

/// `line` marked to be laid out right to left when it reads so.
pub(crate) fn directed(line: String) -> String {
    if reads_right_to_left(&line) {
        format!("{RIGHT_TO_LEFT_ISOLATE}{line}{END_ISOLATE}")
    } else {
        line
    }
}

/// `text` escaped for an XML text node or attribute.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// `#rrggbb` and the opacity of `0xRRGGBBAA`.
pub(crate) fn paint(rgba: u32) -> (String, f32) {
    (
        format!("#{:06x}", rgba >> 8),
        f32::from((rgba & 0xFF) as u8) / 255.0,
    )
}

/// The SVG of `lines`, line `i` starting at `origins[i]` with its baseline
/// at `baseline + i × pitch`, on a `width` × `height` canvas.
#[allow(clippy::too_many_arguments)]
fn svg(
    lines: &[String],
    origins: &[f32],
    baseline: f32,
    pitch: f32,
    layout: &TextLayout,
    outline: Option<(f32, u32)>,
    width: u32,
    height: u32,
) -> String {
    let (fill, fill_opacity) = paint(layout.rgba);
    let stroke = outline.map_or_else(String::new, |(stroke_width, rgba)| {
        let (colour, opacity) = paint(rgba);
        format!(
            " stroke=\"{colour}\" stroke-opacity=\"{opacity}\" stroke-width=\"{}\" \
             stroke-linejoin=\"round\" stroke-linecap=\"round\" paint-order=\"stroke\"",
            stroke_width * 2.0
        )
    });
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" \
         viewBox=\"0 0 {width} {height}\">\
         <g font-family=\"{FAMILIES}\" font-size=\"{}\" fill=\"{fill}\" \
         fill-opacity=\"{fill_opacity}\"{stroke} xml:space=\"preserve\">",
        layout.size_px.max(1)
    );
    for (index, (line, x)) in lines.iter().zip(origins).enumerate() {
        if line.is_empty() {
            continue;
        }
        // Writing to a String cannot fail.
        let _ = write!(
            svg,
            "<text id=\"{}\" x=\"{x}\" y=\"{}\">{}</text>",
            line_id(index),
            baseline + nth(index) * pitch,
            escape(line)
        );
    }
    svg.push_str("</g></svg>");
    svg
}

/// The pixmap as an RGBA8 frame with straight alpha.
pub(crate) fn frame(pixmap: &Pixmap) -> VideoFrame {
    let data: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let straight = pixel.demultiply();
            [
                straight.red(),
                straight.green(),
                straight.blue(),
                straight.alpha(),
            ]
        })
        .collect();
    VideoFrame::Cpu {
        format: PixelFormat::Rgba8,
        width: pixmap.width(),
        height: pixmap.height(),
        stride: pixmap.width() * 4,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

#[cfg(test)]
#[path = "text/tests.rs"]
mod tests;
