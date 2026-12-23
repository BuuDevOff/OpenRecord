//! Chat widget frames, and the widget placed on a canvas by the CPU
//! compositor. No font ships with the repository, so the tests use the
//! system's and check where ink is and is not, never glyph shapes.

// Frame sides and pixel counts are far below 2^24.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use openrecord_application::ports::chat::{ChatWidgetRenderer, WidgetLine};
use openrecord_application::ports::compositor::{Layer, Rect, Scene};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_domain::canvas::Size;
use openrecord_domain::chat::Segment;
use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::source::{ChatLineLook, ChatWidget};
use openrecord_media_core::{PixelFormat, VideoFrame};

use super::SystemFontChatWidget;
use crate::text::SystemFontText;
use crate::CpuPreviewRenderer;

/// The renderer, or `None` where the system has no font at all. Windows
/// always has fonts, so the tests never skip there.
fn renderer() -> Option<SystemFontChatWidget> {
    let fonts = SystemFontText::new().has_fonts();
    if cfg!(windows) {
        assert!(fonts, "Windows has system fonts");
    }
    if fonts {
        Some(SystemFontChatWidget::new())
    } else {
        eprintln!("no system font: chat widget frames not checked here");
        None
    }
}

fn line(platform: &str, author: &str, text: &str) -> WidgetLine {
    WidgetLine {
        platform: PlatformId::new(platform),
        author: author.to_owned(),
        author_rgb: Some(0x00FF_0000),
        segments: vec![Segment::Text(text.to_owned())],
        look: ChatLineLook::FULL,
    }
}

/// A widget `width` × `height` with white text and no background.
fn widget(width: u32, height: u32) -> ChatWidget {
    ChatWidget {
        size: Size::new(width, height),
        background_rgba: 0,
        font_px: 20,
        padding_px: 10,
        ..ChatWidget::default()
    }
}

/// A frame's straight RGBA pixels, with its size.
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
        assert_eq!(*format, PixelFormat::Rgba8);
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

    /// Pixels with any ink in the rectangle `[x0, x1) × [y0, y1)`.
    fn inked(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| self.at(x, y)[3] > 0)
            .count()
    }
}

#[test]
fn the_frame_is_the_widget_size_with_its_background_at_its_opacity() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(200, 120);
    settings.background_rgba = 0x2040_60FF;
    let frame = renderer.render(&settings, &[]).unwrap();
    let pixels = Pixels::of(&frame);
    assert_eq!((pixels.width, pixels.height), (200, 120));
    assert_eq!(pixels.at(100, 60), [0x20, 0x40, 0x60, 0xFF]);

    settings.opacity_percent = 50;
    let half = Pixels::of(&renderer.render(&settings, &[]).unwrap());
    let [r, g, b, a] = half.at(100, 60);
    assert!((127..=128).contains(&a), "half opaque: {a}");
    // Straight alpha: the colour stays the background's.
    assert!(r.abs_diff(0x20) <= 1 && g.abs_diff(0x40) <= 1 && b.abs_diff(0x60) <= 1);

    settings.background_rgba = 0x2040_6000;
    let none = Pixels::of(&renderer.render(&settings, &[]).unwrap());
    assert_eq!(none.inked(0, 0, 200, 120), 0, "no background, no line");
}

#[test]
fn messages_are_drawn_inside_the_padding_newest_at_the_bottom() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(400, 200);
    let frame = renderer
        .render(&settings, &[line("twitch", "viewer", "hello there")])
        .unwrap();
    let pixels = Pixels::of(&frame);
    // One line, at the bottom: 20 px font, 25 px line, above 10 px of
    // padding.
    assert!(pixels.inked(10, 160, 390, 190) > 100, "the line has ink");
    assert_eq!(pixels.inked(0, 0, 400, 150), 0, "nothing above it");
    assert_eq!(pixels.inked(0, 0, 9, 200), 0, "nothing in the left padding");
    assert_eq!(
        pixels.inked(0, 191, 400, 200),
        0,
        "nothing in the bottom padding"
    );
    // The badge is a tile in the catalog's colour for the platform.
    let rgb = platform::find(&PlatformId::new("twitch"))
        .expect("in the catalog")
        .brand_rgb;
    let [_, r, g, b] = rgb.to_be_bytes();
    assert_eq!(pixels.at(11, 180), [r, g, b, 0xFF]);
}

#[test]
fn a_right_to_left_message_ends_at_its_left() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(400, 200);
    // Whether the underscores, the only ink under the baseline, are the
    // last ink on the right.
    let underscores_last = |message: &str| {
        let frame = renderer
            .render(&settings, &[line("twitch", "Al", message)])
            .unwrap();
        let pixels = Pixels::of(&frame);
        assert!(
            pixels.inked(10, 186, 390, 190) > 0,
            "underscores: {message}"
        );
        let right = (0..400)
            .rfind(|&x| pixels.inked(x, 160, x + 1, 190) > 0)
            .unwrap();
        pixels.inked(right - 5, 186, right + 1, 190) > 0
    };
    assert!(!underscores_last("שלום ____"));
    assert!(underscores_last("hello ____"));
}

#[test]
fn lines_that_do_not_fit_leave_from_the_top() {
    let Some(renderer) = renderer() else { return };
    // Room for two 25 px lines and their 8 px spacing in 80 - 2 × 10.
    let settings = widget(300, 80);
    let lines: Vec<WidgetLine> = (0..5)
        .map(|n| line("youtube", "viewer", &format!("message {n}")))
        .collect();
    let all = Pixels::of(&renderer.render(&settings, &lines).unwrap());
    let last_two = Pixels::of(&renderer.render(&settings, &lines[3..]).unwrap());
    assert_eq!(all.data, last_two.data, "only the newest two are drawn");
}

#[test]
fn a_long_message_goes_on_under_its_author_and_pushes_older_ones_up() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(300, 200);
    let long = "a message of quite a few words that takes three rows or so";
    let lines = [line("twitch", "al", "first"), line("twitch", "al", long)];
    let pixels = Pixels::of(&renderer.render(&settings, &lines).unwrap());
    // 25 px rows from the bottom, each with ink; none in the paddings.
    for bottom in [190, 165, 140] {
        assert!(pixels.inked(38, bottom - 25, 290, bottom) > 50, "{bottom}");
    }
    assert_eq!(pixels.inked(291, 0, 300, 200), 0);
    // One badge for the long message, on its first row.
    assert_eq!(pixels.inked(10, 142, 36, 190), 0, "under the badge");

    // A viewer's wall of text takes five rows, a link with no space too.
    for wall in ["wall ".repeat(100), "wall".repeat(125)] {
        let settings = widget(300, 400);
        let pixels = Pixels::of(
            &renderer
                .render(&settings, &[line("twitch", "al", &wall)])
                .unwrap(),
        );
        assert!(pixels.inked(38, 266, 290, 290) > 50, "the first row");
        assert_eq!(pixels.inked(0, 0, 300, 263), 0, "five rows at most");
    }
}

#[test]
fn a_hostile_message_stays_text() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(400, 60);
    let hostile = WidgetLine {
        platform: PlatformId::new("no-such-platform"),
        author: "</tspan><rect width=\"999\" height=\"999\" fill=\"red\"/>".into(),
        author_rgb: None,
        segments: vec![
            Segment::Text("<svg onload='x'>&amp; \u{FFFF}\"".into()),
            Segment::Emote {
                code: "Kappa".into(),
                image: None,
            },
        ],
        look: ChatLineLook::FULL,
    };
    let pixels = Pixels::of(&renderer.render(&settings, &[hostile]).unwrap());
    assert!(pixels.inked(10, 10, 390, 50) > 100, "drawn as text");
    // A rectangle let into the SVG would cover the padding in red.
    assert_eq!(pixels.inked(0, 0, 400, 9), 0);
}

#[test]
fn settings_out_of_range_are_refused_without_quoting_a_message() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(100, 100);
    settings.font_px = 0;
    let error = renderer
        .render(&settings, &[line("twitch", "secret-name", "secret-text")])
        .unwrap_err();
    assert!(!error.contains("secret"), "{error}");
}

#[test]
fn the_cpu_compositor_places_the_widget_on_the_canvas() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(100, 50);
    settings.background_rgba = 0xFF00_00FF;
    settings.opacity_percent = 50;
    let frame = renderer
        .render(&settings, &[line("twitch", "viewer", "hi")])
        .unwrap();
    // A blue 200 × 100 canvas with the widget at its top-left corner.
    let scene = Scene {
        background: [0, 0, 255],
        layers: vec![Layer::new(0, Rect::new(0.0, 0.0, 100.0, 50.0))],
    };
    let canvas = CpuPreviewRenderer::new()
        .render(&scene, &[frame], 200, 100)
        .unwrap();
    let bgra = |x: usize, y: usize| {
        let i = (y * 200 + x) * 4;
        [canvas[i], canvas[i + 1], canvas[i + 2], canvas[i + 3]]
    };
    // Half red over blue in the widget's background.
    let [b, g, r, _] = bgra(50, 5);
    assert!(
        r.abs_diff(128) <= 2 && b.abs_diff(127) <= 2 && g <= 1,
        "{r} {g} {b}"
    );
    // Blue outside the widget.
    assert_eq!(bgra(150, 75)[..3], [255, 0, 0]);
    // The message's line differs from the bare background somewhere.
    let differs = (10..90)
        .flat_map(|x| (20..40).map(move |y| (x, y)))
        .filter(|&(x, y)| bgra(x, y)[..3] != bgra(50, 5)[..3])
        .count();
    assert!(differs > 20, "the line is drawn: {differs}");
}

#[test]
fn a_message_coming_in_is_faint_and_left_of_its_place() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(400, 60);
    let drawn = |opacity_permille, shift_permille| {
        let mut message = line("twitch", "nova", "hello");
        message.look = ChatLineLook {
            opacity_permille,
            shift_permille,
        };
        Pixels::of(&renderer.render(&settings, &[message]).unwrap())
    };
    let strongest = |pixels: &Pixels| {
        pixels
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .max()
            .unwrap()
    };
    let full = drawn(1000, 0);
    assert!(strongest(&full) > 200);
    assert!(full.inked(10, 0, 30, 60) > 0, "the badge");
    let faint = drawn(250, 0);
    assert!((1..=70).contains(&strongest(&faint)), "a quarter of it");
    assert!(faint.inked(10, 0, 30, 60) > 0, "in its place");
    // Moved by half the width the short message is all outside.
    assert_eq!(drawn(1000, 500).inked(0, 0, 400, 60), 0);
}
