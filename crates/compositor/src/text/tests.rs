//! Text frames compared against the coverage they must have. No font ships
//! with the repository, so the tests use the system's and check
//! properties that hold for any sans-serif face: where ink is and is not,
//! its colour, how it grows and moves, never exact bytes.

// Frame sides and pixel counts are far below 2^24.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

use openrecord_application::ports::compositor::{Layer, Rect, Scene};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_application::ports::text::{TextLayout, TextRasterizer};
use openrecord_domain::source::{TextAlign, TextOutline};
use openrecord_media_core::VideoFrame;

use super::{SystemFontText, LINE_PITCH};
use crate::CpuPreviewRenderer;

/// The rasterizer, or `None` where the system has no font at all. Windows
/// always has fonts, so the tests never skip there.
fn rasterizer() -> Option<SystemFontText> {
    let text = SystemFontText::new();
    if cfg!(windows) {
        assert!(text.has_fonts(), "Windows has system fonts");
    }
    if text.has_fonts() {
        Some(text)
    } else {
        eprintln!("no system font: text frames not checked here");
        None
    }
}

fn layout(text: &str, size_px: u32, rgba: u32) -> TextLayout {
    TextLayout {
        text: text.to_owned(),
        size_px,
        rgba,
        align: TextAlign::Left,
        outline: None,
    }
}

/// A frame's pixels as straight RGBA, with its size.
struct Pixels {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Pixels {
    fn of(frame: &VideoFrame) -> Self {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            panic!("a CPU frame");
        };
        assert_eq!(*format, openrecord_media_core::PixelFormat::Rgba8);
        assert_eq!(*stride, width * 4);
        Self {
            width: *width as usize,
            height: *height as usize,
            data: data.to_vec(),
        }
    }

    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }

    fn pixels(&self) -> impl Iterator<Item = [u8; 4]> + '_ {
        self.data.as_chunks::<4>().0.iter().copied()
    }

    /// Sum of the alpha of every pixel, in whole pixels.
    fn coverage(&self) -> f64 {
        self.pixels().map(|p| f64::from(p[3])).sum::<f64>() / 255.0
    }

    /// Left, top, right, bottom of the pixels with any ink, inclusive.
    fn ink_box(&self) -> Option<[usize; 4]> {
        let mut found: Option<[usize; 4]> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.at(x, y)[3] > 0 {
                    let b = found.get_or_insert([x, y, x, y]);
                    b[0] = b[0].min(x);
                    b[1] = b[1].min(y);
                    b[2] = b[2].max(x);
                    b[3] = b[3].max(y);
                }
            }
        }
        found
    }

    /// Alpha-weighted mean x of the ink in rows `rows`.
    fn centroid_x(&self, rows: std::ops::Range<usize>) -> f64 {
        let (mut sum, mut weight) = (0.0, 0.0);
        for y in rows {
            for x in 0..self.width {
                let alpha = f64::from(self.at(x, y)[3]);
                sum += alpha * (x as f64 + 0.5);
                weight += alpha;
            }
        }
        assert!(weight > 0.0, "ink in those rows");
        sum / weight
    }
}

fn draw(text: SystemFontText, layout: &TextLayout) -> Pixels {
    Pixels::of(&text.rasterize(layout).expect("text drawn"))
}

#[test]
fn ink_has_the_fill_colour_and_the_margin_is_transparent() {
    let Some(text) = rasterizer() else { return };
    let red = draw(text, &layout("Hello", 64, 0xFF_00_00_FF));
    let mut opaque = 0;
    for [r, g, b, a] in red.pixels() {
        if a > 0 {
            assert_eq!([r, g, b], [255, 0, 0], "every inked pixel is the fill");
        }
        if a == 255 {
            opaque += 1;
        }
    }
    assert!(opaque > 200, "glyph stems are fully covered: {opaque}");
    let has_partial = red.pixels().any(|p| p[3] > 0 && p[3] < 255);
    assert!(has_partial, "edges are anti-aliased");
    // One clear pixel all around.
    for x in 0..red.width {
        assert_eq!(red.at(x, 0)[3], 0);
        assert_eq!(red.at(x, red.height - 1)[3], 0);
    }
    for y in 0..red.height {
        assert_eq!(red.at(0, y)[3], 0);
        assert_eq!(red.at(red.width - 1, y)[3], 0);
    }
    // A translucent fill keeps its colour and lowers its alpha.
    let faint = draw(text, &layout("Hello", 64, 0x00_80_FF_80));
    let darkest = faint.pixels().map(|p| p[3]).max().unwrap();
    assert!(
        (126..=130).contains(&darkest),
        "alpha at most 0x80: {darkest}"
    );
    for [r, g, b, a] in faint.pixels() {
        if a >= 32 {
            assert!(
                r <= 2 && g.abs_diff(0x80) <= 4 && b >= 252,
                "{r} {g} {b} {a}"
            );
        }
    }
}

/// Whether the underscores of a line, the ink under its letters, lie at
/// its left end.
fn underscores_lead(drawn: &Pixels) -> bool {
    let [left, _, right, bottom] = drawn.ink_box().expect("ink");
    let of_columns = |columns: std::ops::Range<usize>| {
        let low = bottom - 1..bottom + 1;
        columns
            .flat_map(|x| low.clone().map(move |y| (x, y)))
            .map(|(x, y)| u32::from(drawn.at(x, y)[3]))
            .sum::<u32>()
    };
    let middle = usize::midpoint(left, right);
    of_columns(left..middle) > of_columns(middle..right + 1)
}

#[test]
fn a_line_that_reads_right_to_left_ends_at_its_left() {
    let Some(text) = rasterizer() else { return };
    let drawn = |line: &str| draw(text, &layout(line, 48, 0xFFFF_FFFF));
    // Hebrew letters stand on the baseline, underscores below it. The
    // line ends with neutral characters, then with them after a Latin
    // word, and starts with digits.
    for line in ["שלום ____", "שלום Hi ____", "12 שלום ____"] {
        assert!(underscores_lead(&drawn(line)), "{line}");
    }
    // Each line has its own direction, and a Latin line keeps its own.
    assert!(!underscores_lead(&drawn("Hello ____")));
    assert!(!underscores_lead(&drawn("Hello שלום ____")));
    // The marks that say the direction take no room.
    let (plain, padded) = (drawn("שלום"), drawn("שלום\u{2067}\u{2069}"));
    assert_eq!((plain.width, plain.height), (padded.width, padded.height));
}

#[test]
fn the_first_letter_says_which_way_a_line_reads() {
    for (line, right_to_left) in [
        ("", false),
        ("24/7!", false),
        ("Hello שלום", false),
        ("שלום Hello", true),
        ("... 24 مباشر LIVE", true),
        ("配信中", false),
    ] {
        assert_eq!(super::reads_right_to_left(line), right_to_left, "{line}");
    }
}

#[test]
fn a_missing_glyph_comes_from_a_face_of_the_same_look() {
    use resvg::usvg::fontdb;

    if rasterizer().is_none() {
        return;
    }
    // One installed font that has the letter, four times: the text's own
    // face, then a bold, an italic and a regular one to fall back to.
    let installed = super::system_fonts();
    let query = |weight| fontdb::Query {
        families: &[fontdb::Family::Name("Segoe UI"), fontdb::Family::SansSerif],
        weight,
        ..fontdb::Query::default()
    };
    let Some(id) = installed.query(&query(fontdb::Weight::NORMAL)) else {
        eprintln!("no sans-serif font: the fallback is not checked here");
        return;
    };
    let face = installed.face(id).expect("just found").clone();
    let mut fonts = fontdb::Database::new();
    let mut add = |weight, style| {
        fonts.push_face_info(fontdb::FaceInfo {
            weight,
            style,
            ..face.clone()
        })
    };
    let own = add(fontdb::Weight::NORMAL, fontdb::Style::Normal);
    let bold = add(fontdb::Weight::BOLD, fontdb::Style::Normal);
    let italic = add(fontdb::Weight::NORMAL, fontdb::Style::Italic);
    let regular = add(fontdb::Weight::NORMAL, fontdb::Style::Normal);
    let mut fonts = std::sync::Arc::new(fonts);
    let fallback = super::same_look_fallback();
    assert_eq!(fallback('A', &[own], &mut fonts), Some(regular));
    // None left of that look: the first that has the letter.
    assert_eq!(fallback('A', &[own, regular], &mut fonts), Some(bold));
    assert_eq!(
        fallback('A', &[own, regular, bold], &mut fonts),
        Some(italic)
    );
    assert_eq!(
        fallback('A', &[own, regular, bold, italic], &mut fonts),
        None
    );
    assert_eq!(fallback('\u{10FFFF}', &[own], &mut fonts), None);
}

#[test]
fn coverage_grows_with_the_square_of_the_size() {
    let Some(text) = rasterizer() else { return };
    let small = draw(text, &layout("Open Record", 32, 0xFFFF_FFFF));
    let large = draw(text, &layout("Open Record", 64, 0xFFFF_FFFF));
    let ratio = large.coverage() / small.coverage();
    assert!((3.4..=4.6).contains(&ratio), "coverage ratio {ratio}");
    let width_ratio = large.width as f64 / small.width as f64;
    assert!(
        (1.8..=2.2).contains(&width_ratio),
        "width ratio {width_ratio}"
    );
}

#[test]
fn every_line_adds_one_line_pitch() {
    let Some(text) = rasterizer() else { return };
    let one = draw(text, &layout("Ag", 50, 0xFFFF_FFFF));
    let three = draw(text, &layout("Ag\nAg\nAg", 50, 0xFFFF_FFFF));
    let pitch = 50.0 * LINE_PITCH;
    let grown = three.height as f32 - one.height as f32;
    assert!((grown - 2.0 * pitch).abs() <= 2.0, "grew by {grown}");
    assert_eq!(three.width, one.width);
    let ratio = three.coverage() / one.coverage();
    assert!((2.9..=3.1).contains(&ratio), "three lines of ink: {ratio}");
}

#[test]
fn alignment_moves_the_short_line_inside_the_long_one() {
    let Some(text) = rasterizer() else { return };
    let mut frames = Vec::new();
    for align in TextAlign::ALL {
        let mut aligned = layout("I\nWWWWWWWW", 60, 0xFFFF_FFFF);
        aligned.align = align;
        frames.push(draw(text, &aligned));
    }
    let [left, center, right] = [&frames[0], &frames[1], &frames[2]];
    assert_eq!(left.width, center.width);
    assert_eq!(left.width, right.width);
    assert_eq!(left.height, right.height);
    // The first line's ink lies in the top rows, above the second's.
    let first = 0..(left.height * 2 / 5);
    let width = left.width as f64;
    let at_left = left.centroid_x(first.clone()) / width;
    let at_center = center.centroid_x(first.clone()) / width;
    let at_right = right.centroid_x(first.clone()) / width;
    assert!(at_left < 0.12, "left: {at_left}");
    assert!((at_center - 0.5).abs() < 0.03, "center: {at_center}");
    assert!(at_right > 0.88, "right: {at_right}");
    // The long line does not move.
    let second = (left.height / 2)..left.height;
    let moved = (left.centroid_x(second.clone()) - right.centroid_x(second)).abs();
    assert!(moved < 1.0, "the widest line stays put: {moved}");
}

#[test]
fn an_outline_rings_the_glyphs_in_its_own_colour() {
    let Some(text) = rasterizer() else { return };
    let plain = draw(text, &layout("OK", 80, 0xFFFF_FFFF));
    let mut ringed = layout("OK", 80, 0xFFFF_FFFF);
    ringed.outline = Some(TextOutline {
        width_px: 6,
        rgba: 0x00_00_00_FF,
    });
    let outlined = draw(text, &ringed);
    assert!(outlined.coverage() > plain.coverage() * 1.3);
    let [l0, t0, r0, b0] = plain.ink_box().unwrap();
    let [l1, t1, r1, b1] = outlined.ink_box().unwrap();
    // The ink grows by the outline's width on every side, within a pixel
    // of anti-aliasing and of the frame moving with it.
    let grew = [
        (r1 - l1) as i64 - (r0 - l0) as i64,
        (b1 - t1) as i64 - (b0 - t0) as i64,
    ];
    for growth in grew {
        assert!((10..=14).contains(&growth), "grew by {growth}");
    }
    let black = outlined.pixels().filter(|p| *p == [0, 0, 0, 255]).count();
    let white = outlined
        .pixels()
        .filter(|p| *p == [255, 255, 255, 255])
        .count();
    assert!(black > 500, "outline pixels: {black}");
    assert!(white > 500, "fill pixels over the outline: {white}");
    // Fill pixels stay inside, outline pixels outside: the leftmost ink of
    // the middle row is the outline.
    let row = usize::midpoint(t1, b1);
    let first = (0..outlined.width)
        .find(|&x| outlined.at(x, row)[3] == 255)
        .unwrap();
    assert_eq!(&outlined.at(first, row)[..3], &[0, 0, 0]);
}

#[test]
fn text_without_glyphs_is_a_transparent_frame() {
    let Some(text) = rasterizer() else { return };
    let empty = draw(text, &layout("", 40, 0xFFFF_FFFF));
    assert!(empty.pixels().all(|p| p[3] == 0));
    assert!(empty.width >= 1);
    assert!(
        (40..=60).contains(&empty.height),
        "one line tall: {}",
        empty.height
    );
    let spaces = draw(text, &layout("     ", 40, 0xFFFF_FFFF));
    assert!(spaces.pixels().all(|p| p[3] == 0));
    let blank_lines = draw(text, &layout("\n\n", 40, 0xFFFF_FFFF));
    assert!(blank_lines.pixels().all(|p| p[3] == 0));
    assert!(blank_lines.height > empty.height + 80);
}

#[test]
fn markup_characters_are_drawn_as_text() {
    let Some(text) = rasterizer() else { return };
    let marked = draw(text, &layout("<b>&\"'</b>", 40, 0xFFFF_FFFF));
    let plain = draw(text, &layout("b", 40, 0xFFFF_FFFF));
    assert!(marked.width > plain.width * 4);
    assert!(marked.coverage() > plain.coverage() * 3.0);
    // Control characters other than the line break are dropped.
    let control = draw(text, &layout("b\r\u{7}", 40, 0xFFFF_FFFF));
    assert_eq!(control.width, plain.width);
}

#[test]
fn text_past_the_frame_limits_is_refused() {
    let Some(text) = rasterizer() else { return };
    let long = "W".repeat(200);
    let error = text
        .rasterize(&layout(&long, 1024, 0xFFFF_FFFF))
        .unwrap_err();
    assert!(error.contains("too large"), "{error}");
    assert!(!error.contains('W'), "the text is never quoted");
}

#[test]
fn a_text_frame_blends_over_the_canvas_without_a_dark_fringe() {
    let Some(text) = rasterizer() else { return };
    let mut white = layout("Live", 48, 0xFFFF_FFFF);
    white.outline = Some(TextOutline {
        width_px: 2,
        rgba: 0x00_00_FF_FF,
    });
    let frame = text.rasterize(&white).unwrap();
    let pixels = Pixels::of(&frame);
    let (width, height) = (pixels.width as u32, pixels.height as u32);
    let scene = Scene {
        background: [0, 0, 255],
        layers: vec![Layer::new(
            0,
            Rect::new(0.0, 0.0, width as f32, height as f32),
        )],
    };
    let canvas = CpuPreviewRenderer::new()
        .render(&scene, &[frame], width, height)
        .unwrap();
    // White and its blue outline over blue: every pixel lies between
    // blue and white, so blue stays full and red equals green. Treating
    // premultiplied pixels as straight would darken the edges.
    let mut blended = 0;
    for bgra in canvas.as_chunks::<4>().0 {
        let [b, g, r, _] = *bgra;
        assert!(b >= 254, "blue kept: {bgra:?}");
        assert!(r.abs_diff(g) <= 1, "grey over blue: {bgra:?}");
        if r > 0 && r < 255 {
            blended += 1;
        }
    }
    assert!(blended > 50, "anti-aliased edges were blended: {blended}");
}
