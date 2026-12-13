//! SVG rendering of the progress treemap.
//!
//! The output depends only on the sections: no timestamp, no environment,
//! fixed decimal places and integer colour maths, so the same `TASK.md`
//! gives byte-identical SVG on every platform.

use std::fmt::Write as _;

use super::checklist::{permille, Section};
use super::squarify::{squarify, Rect};

const WIDTH: f64 = 960.0;
const HEIGHT: f64 = 760.0;
const MARGIN: f64 = 24.0;
/// Where the tiles go.
const MAP: Rect = Rect {
    x: MARGIN,
    y: 96.0,
    width: WIDTH - 2.0 * MARGIN,
    height: 624.0,
};
/// Inset of every tile on each side, so neighbours are 2 × `GAP` apart.
const GAP: f64 = 2.0;
const PADDING: f64 = 10.0;

const BACKGROUND: &str = "#0A080A";
const HEADING: &str = "#F4F1FA";
const MUTED: &str = "#A39CB4";
const LIGHT_TEXT: [u8; 3] = [0xFF, 0xFF, 0xFF];
const DARK_TEXT: [u8; 3] = [0x11, 0x0E, 0x16];
/// Completion colours at 0 %, 50 % and 100 %: graphite, violet, light
/// violet. Interpolated linearly per sRGB channel in between, as the
/// legend's SVG gradient is.
const RAMP: [[u8; 3]; 3] = [[0x2B, 0x28, 0x33], [0x7C, 0x3A, 0xED], [0xA7, 0x8B, 0xFA]];

/// Font size, line height and estimated average glyph width of one kind of
/// label. There are no font metrics here, so widths are estimates; the
/// text of each tile is also clipped to the tile.
#[derive(Debug, Clone, Copy)]
struct Font {
    size: f64,
    line: f64,
    glyph: f64,
}

const NAME: Font = Font {
    size: 14.0,
    line: 18.0,
    glyph: 14.0 * 0.58,
};
const SMALL_NAME: Font = Font {
    size: 12.0,
    line: 15.0,
    glyph: 12.0 * 0.58,
};
const STATS: Font = Font {
    size: 12.0,
    line: 16.0,
    glyph: 12.0 * 0.56,
};
/// Below this inner width, names use [`SMALL_NAME`].
const SMALL_TILE: f64 = 110.0;

/// Render `sections` as a treemap: one tile per section, its area
/// proportional to the section's items and its colour to its completion.
pub fn render(sections: &[Section]) -> String {
    let done: u32 = sections.iter().map(|section| section.done).sum();
    let total: u32 = sections.iter().map(|section| section.total).sum();
    let mut svg = String::new();
    header(&mut svg, done, total);
    legend(&mut svg);
    let weights: Vec<u32> = sections.iter().map(|section| section.total).collect();
    for (index, (section, rect)) in sections.iter().zip(squarify(&weights, MAP)).enumerate() {
        tile(&mut svg, index, section, rect);
    }
    let footer_y = MAP.y + MAP.height + 26.0;
    let _ = writeln!(
        svg,
        "<text x=\"{}\" y=\"{}\" font-size=\"11\" fill=\"{MUTED}\">Generated from TASK.md \
         by cargo run -p xtask -- treemap. Area: checklist items, sub-items included. \
         Colour: share of them checked.</text>",
        num(MARGIN),
        num(footer_y),
    );
    svg.push_str("</svg>\n");
    svg
}

fn header(svg: &mut String, done: u32, total: u32) {
    let overall = percent_one_decimal(permille(done, total));
    let _ = write!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" \
         viewBox=\"0 0 {w} {h}\" role=\"img\" aria-labelledby=\"treemap-title treemap-desc\" \
         font-family=\"'Segoe UI', Inter, 'Helvetica Neue', Arial, sans-serif\">\n\
         <title id=\"treemap-title\">Open Record progress: {done} of {total} checklist items \
         done ({overall})</title>\n\
         <desc id=\"treemap-desc\">Treemap of TASK.md. Each tile is a section, sized by its \
         checklist items (sub-items included) and coloured by the share of them checked.</desc>\n\
         <rect width=\"{w}\" height=\"{h}\" rx=\"12\" fill=\"{BACKGROUND}\"/>\n\
         <text x=\"{m}\" y=\"46\" font-size=\"22\" font-weight=\"700\" fill=\"{HEADING}\">\
         Open Record progress</text>\n\
         <text x=\"{m}\" y=\"74\" font-size=\"14\" fill=\"{MUTED}\">{done} of {total} \
         checklist items done \u{b7} {overall}</text>\n",
        w = num(WIDTH),
        h = num(HEIGHT),
        m = num(MARGIN),
    );
}

fn legend(svg: &mut String) {
    let right = WIDTH - MARGIN;
    let left = right - 200.0;
    let [zero, half, full] = RAMP.map(hex);
    let _ = write!(
        svg,
        "<defs><linearGradient id=\"treemap-ramp\">\
         <stop offset=\"0\" stop-color=\"{zero}\"/>\
         <stop offset=\"0.5\" stop-color=\"{half}\"/>\
         <stop offset=\"1\" stop-color=\"{full}\"/>\
         </linearGradient></defs>\n\
         <text x=\"{r}\" y=\"34\" font-size=\"11\" fill=\"{MUTED}\" text-anchor=\"end\">\
         Completion</text>\n\
         <rect x=\"{l}\" y=\"44\" width=\"200\" height=\"10\" rx=\"3\" \
         fill=\"url(#treemap-ramp)\" stroke=\"#FFFFFF\" stroke-opacity=\"0.14\"/>\n\
         <text x=\"{l}\" y=\"72\" font-size=\"11\" fill=\"{MUTED}\">0 %</text>\n\
         <text x=\"{c}\" y=\"72\" font-size=\"11\" fill=\"{MUTED}\" text-anchor=\"middle\">\
         50 %</text>\n\
         <text x=\"{r}\" y=\"72\" font-size=\"11\" fill=\"{MUTED}\" text-anchor=\"end\">\
         100 %</text>\n",
        l = num(left),
        c = num(left + 100.0),
        r = num(right),
    );
}

/// What a tile shows, from its full name down to nothing.
#[derive(Debug, PartialEq, Eq)]
struct Label {
    /// Wrapped name lines.
    name: Vec<String>,
    /// Whether the name uses [`SMALL_NAME`].
    small: bool,
    /// `done/total · NN %` on one line, or split over two in a narrow
    /// tile; empty if neither fits.
    stats: Vec<String>,
}

fn tile(svg: &mut String, index: usize, section: &Section, rect: Rect) {
    let rect = Rect {
        x: rect.x + GAP,
        y: rect.y + GAP,
        width: (rect.width - 2.0 * GAP).max(0.0),
        height: (rect.height - 2.0 * GAP).max(0.0),
    };
    let fill = ramp(section.permille());
    let ink = hex(text_colour(fill));
    let percent = section.permille() / 10;
    let title = escape(&section.title());
    let (x, y) = (num(rect.x), num(rect.y));
    let (width, height) = (num(rect.width), num(rect.height));
    let _ = write!(
        svg,
        "<g>\n<title>{title}: {done} of {total} items done ({percent} %)</title>\n\
         <clipPath id=\"tile-{index}\"><rect x=\"{x}\" y=\"{y}\" width=\"{width}\" \
         height=\"{height}\"/></clipPath>\n\
         <rect x=\"{x}\" y=\"{y}\" width=\"{width}\" height=\"{height}\" rx=\"6\" \
         fill=\"{fill}\" stroke=\"#FFFFFF\" stroke-opacity=\"0.14\"/>\n\
         <g clip-path=\"url(#tile-{index})\" fill=\"{ink}\">\n",
        done = section.done,
        total = section.total,
        fill = hex(fill),
    );

    let inner_width = rect.width - 2.0 * PADDING;
    let inner_height = rect.height - 2.0 * PADDING;
    let label = label(section, inner_width, inner_height);
    let font = if label.small { SMALL_NAME } else { NAME };
    let text_x = num(rect.x + PADDING);
    let mut line_top = rect.y + PADDING;
    for line in &label.name {
        let _ = writeln!(
            svg,
            "<text x=\"{text_x}\" y=\"{}\" font-size=\"{}\" font-weight=\"600\">{}</text>",
            num(line_top + font.size),
            num(font.size),
            escape(line),
        );
        line_top += font.line;
    }
    line_top += 2.0;
    for line in &label.stats {
        let _ = writeln!(
            svg,
            "<text x=\"{text_x}\" y=\"{}\" font-size=\"{}\" fill-opacity=\"0.85\">{}</text>",
            num(line_top + STATS.size),
            num(STATS.size),
            escape(line),
        );
        line_top += STATS.line;
    }
    svg.push_str("</g>\n</g>\n");
}

/// The richest label that fits in `width` × `height`: the wrapped name and
/// the stats, else `"<number>. NN %"`, else the number alone.
fn label(section: &Section, width: f64, height: f64) -> Label {
    let percent = format!("{} %", section.permille() / 10);
    let ratio = format!("{}/{}", section.done, section.total);
    let one_line = format!("{ratio} \u{b7} {percent}");
    let stats = if fits(&one_line, STATS, width) {
        vec![one_line]
    } else if fits(&ratio, STATS, width) && fits(&percent, STATS, width) {
        vec![ratio, percent.clone()]
    } else {
        Vec::new()
    };
    let small = width < SMALL_TILE;
    let font = if small { SMALL_NAME } else { NAME };
    let stats_lines = u32::try_from(stats.len()).unwrap_or(u32::MAX);
    let name_lines = count_fitting(
        height - 2.0 - f64::from(stats_lines) * STATS.line,
        font.line,
    );
    if !stats.is_empty() && name_lines > 0 {
        let name = wrap(
            &section.title(),
            count_fitting(width, font.glyph),
            name_lines,
        );
        if !name.is_empty() {
            return Label { name, small, stats };
        }
    }
    let number = format!("{}.", section.number);
    let compact = format!("{number} {percent}");
    let name = [compact, number]
        .into_iter()
        .find(|text| fits(text, SMALL_NAME, width) && height >= SMALL_NAME.line)
        .into_iter()
        .collect();
    Label {
        name,
        small: true,
        stats: Vec::new(),
    }
}

/// Greedy word wrap into at most `max_lines` lines of at most `max_chars`
/// characters. Words longer than a line, and the last line when text is
/// left over, end with an ellipsis.
fn wrap(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    if max_chars < 2 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word = ellipsize(word, max_chars);
        let joined = char_count(&line) + 1 + char_count(&word);
        if line.is_empty() {
            line = word;
        } else if joined <= max_chars {
            line.push(' ');
            line.push_str(&word);
        } else {
            lines.push(std::mem::replace(&mut line, word));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            if !last.ends_with('\u{2026}') {
                let kept: String = last.chars().take(max_chars - 1).collect();
                *last = format!("{}\u{2026}", kept.trim_end_matches([' ', ',', ';', ':']));
            }
        }
    }
    lines
}

/// `word` cut to `max_chars` characters, the last one an ellipsis.
fn ellipsize(word: &str, max_chars: usize) -> String {
    if char_count(word) <= max_chars {
        return word.to_owned();
    }
    let kept: String = word.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{kept}\u{2026}")
}

fn char_count(text: &str) -> usize {
    text.chars().count()
}

/// Whether `text` is estimated to fit in `width` in `font`.
fn fits(text: &str, font: Font, width: f64) -> bool {
    let chars = u32::try_from(char_count(text)).unwrap_or(u32::MAX);
    f64::from(chars) * font.glyph <= width
}

/// How many steps of `step` fit in `length` (0 for a non-positive length).
fn count_fitting(length: f64, step: f64) -> usize {
    let mut count: u32 = 0;
    while count < 1000 && f64::from(count + 1) * step <= length {
        count += 1;
    }
    usize::try_from(count).unwrap_or(0)
}

/// Fill colour for a completion in thousandths, on [`RAMP`].
fn ramp(permille: u32) -> [u8; 3] {
    let permille = permille.min(1000);
    let (from, to, t) = if permille <= 500 {
        (RAMP[0], RAMP[1], permille * 2)
    } else {
        (RAMP[1], RAMP[2], (permille - 500) * 2)
    };
    let mut rgb = [0; 3];
    for (channel, (a, b)) in rgb.iter_mut().zip(from.into_iter().zip(to)) {
        let mixed = (u32::from(a) * (1000 - t) + u32::from(b) * t + 500) / 1000;
        *channel = u8::try_from(mixed).unwrap_or(u8::MAX);
    }
    rgb
}

/// Relative luminance with the sRGB transfer curve approximated by a
/// square, in units of 1 / (10 000 × 255²). Integer maths keeps the choice
/// of text colour identical on every platform.
fn luminance(rgb: [u8; 3]) -> u128 {
    let [r, g, b] = rgb.map(|channel| u128::from(channel) * u128::from(channel));
    2126 * r + 7152 * g + 722 * b
}

/// [`LIGHT_TEXT`] or [`DARK_TEXT`], whichever has the higher WCAG contrast
/// ratio on `fill`.
fn text_colour(fill: [u8; 3]) -> [u8; 3] {
    // Contrast is (L1 + 0.05) / (L2 + 0.05); dark text wins when
    // (Lfill + k) / (Ldark + k) > (Llight + k) / (Lfill + k).
    let k = 10_000 * 255 * 255 / 20;
    let fill = luminance(fill) + k;
    let light = luminance(LIGHT_TEXT) + k;
    let dark = luminance(DARK_TEXT) + k;
    if fill * fill > light * dark {
        DARK_TEXT
    } else {
        LIGHT_TEXT
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// `NN.N %` for a completion in thousandths.
fn percent_one_decimal(permille: u32) -> String {
    format!("{}.{} %", permille / 10, permille % 10)
}

/// A coordinate with two decimals, never `-0.00`.
fn num(value: f64) -> String {
    format!("{:.2}", value + 0.0)
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::treemap::checklist::parse;

    fn section(number: &str, name: &str, done: u32, total: u32) -> Section {
        Section {
            number: number.into(),
            name: name.into(),
            done,
            total,
        }
    }

    fn sections() -> Vec<Section> {
        vec![
            section("0", "Rules", 1, 10),
            section("1", "Capture & GPU <pipeline>", 12, 30),
            section("2", "Audio", 20, 20),
            section("3", "Plugins", 0, 6),
            section("4", "Nearly there", 999, 1000),
        ]
    }

    #[test]
    fn rendering_is_deterministic() {
        let first = render(&sections());
        assert_eq!(first, render(&sections()));
        assert!(!first.contains('\r'));
        assert!(first.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(first.ends_with("</svg>\n"));
    }

    #[test]
    fn task_md_line_endings_do_not_change_the_svg() {
        let markdown = "## 1. One\n- [x] a\n  - [ ] b\n## 2. Two\n- [ ] c\n";
        assert_eq!(
            render(&parse(markdown)),
            render(&parse(&markdown.replace('\n', "\r\n")))
        );
    }

    #[test]
    fn one_tile_per_section_with_escaped_names() {
        let svg = render(&sections());
        assert_eq!(svg.matches("<clipPath id=\"tile-").count(), 5);
        assert!(svg.contains("<title>1. Capture &amp; GPU &lt;pipeline&gt;: 12 of 30 items done"));
        assert!(!svg.contains("GPU <pipeline>"));
        assert!(svg.contains("1032 of 1066 checklist items done \u{b7} 96.8 %"));
    }

    #[test]
    fn nothing_shows_100_percent_unless_complete() {
        let stats = |done, total| label(&section("9", "Any", done, total), 200.0, 100.0).stats;
        assert_eq!(stats(999, 1000), vec!["999/1000 \u{b7} 99 %"]);
        assert_eq!(stats(20, 20), vec!["20/20 \u{b7} 100 %"]);
        assert_eq!(percent_one_decimal(permille(305, 306)), "99.6 %");
        assert_eq!(percent_one_decimal(permille(306, 306)), "100.0 %");
    }

    #[test]
    fn the_ramp_runs_from_graphite_through_violet() {
        assert_eq!(hex(ramp(0)), "#2B2833");
        assert_eq!(hex(ramp(500)), "#7C3AED");
        assert_eq!(hex(ramp(1000)), "#A78BFA");
        assert_eq!(hex(ramp(250)), "#543190");
    }

    #[test]
    fn text_stays_legible_on_every_fill() {
        assert_eq!(text_colour(ramp(0)), LIGHT_TEXT);
        assert_eq!(text_colour(ramp(500)), LIGHT_TEXT);
        assert_eq!(text_colour(ramp(1000)), DARK_TEXT);
    }

    #[test]
    fn wrapping_fits_and_marks_cut_text() {
        assert_eq!(
            wrap("4. Capture and GPU pipeline", 12, 3),
            vec!["4. Capture", "and GPU", "pipeline"]
        );
        assert_eq!(
            wrap("5. Scenes, sources and multi-canvas", 10, 2),
            vec!["5. Scenes,", "sources\u{2026}"]
        );
        assert_eq!(
            wrap("16. Documentation", 8, 2),
            vec!["16.", "Documen\u{2026}"]
        );
        assert_eq!(wrap("anything", 1, 3), Vec::<String>::new());
        for line in wrap("Ünïcödé wörds · everywhere", 6, 4) {
            assert!(char_count(&line) <= 6, "{line}");
        }
    }

    #[test]
    fn small_tiles_degrade_to_the_number() {
        let plugins = section("12", "Plugin architecture and marketplace", 0, 6);
        let full = label(&plugins, 150.0, 80.0);
        assert_eq!(full.stats, vec!["0/6 \u{b7} 0 %"]);
        assert_eq!(full.name[0], "12. Plugin");
        let narrow = label(&plugins, 46.0, 101.0);
        assert_eq!(narrow.stats, vec!["0/6", "0 %"]);
        assert_eq!(
            narrow.name,
            vec!["12.", "Plugin", "archi\u{2026}", "and\u{2026}"]
        );
        let compact = label(&plugins, 60.0, 20.0);
        assert_eq!(
            (compact.name, compact.stats),
            (vec!["12. 0 %".to_owned()], Vec::<String>::new())
        );
        assert_eq!(label(&plugins, 24.0, 20.0).name, vec!["12.".to_owned()]);
        assert_eq!(label(&plugins, 5.0, 5.0).name, Vec::<String>::new());
    }
}
