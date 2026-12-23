//! Alert widget frames, and the widget placed on a canvas by the CPU
//! compositor. No font ships with the repository, so the tests use the
//! system's and check where ink is and is not, never glyph shapes.

// Frame sides and pixel counts are far below 2^24.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use openrecord_application::ports::alert::AlertWidgetRenderer;
use openrecord_application::ports::compositor::{Layer, Rect, Scene};
use openrecord_application::ports::program::PreviewRenderer;
use openrecord_domain::alert::{AlertCard, AlertKindTag};
use openrecord_domain::canvas::Size;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{AlertLook, AlertWidget};
use openrecord_media_core::{PixelFormat, VideoFrame};

use super::SystemFontAlertWidget;
use crate::text::SystemFontText;
use crate::CpuPreviewRenderer;

/// The renderer, or `None` where the system has no font at all. Windows
/// always has fonts, so the tests never skip there.
fn renderer() -> Option<SystemFontAlertWidget> {
    let fonts = SystemFontText::new().has_fonts();
    if cfg!(windows) {
        assert!(fonts, "Windows has system fonts");
    }
    if fonts {
        Some(SystemFontAlertWidget::new())
    } else {
        eprintln!("no system font: alert widget frames not checked here");
        None
    }
}

fn card(headline: &str, message: Option<&str>) -> AlertCard {
    AlertCard {
        platform: PlatformId::new("twitch"),
        kind: AlertKindTag::Cheer,
        headline: headline.to_owned(),
        message: message.map(str::to_owned),
        test: false,
    }
}

/// A widget `width` × `height` with white text, no background, no band
/// and 20 px of padding.
fn widget(width: u32, height: u32) -> AlertWidget {
    AlertWidget {
        size: Size::new(width, height),
        background_rgba: 0,
        accent_rgba: 0,
        font_px: 24,
        padding_px: 20,
        ..AlertWidget::default()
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
fn without_an_alert_the_frame_is_transparent() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(300, 100);
    settings.background_rgba = 0x2040_60FF;
    let empty = Pixels::of(&renderer.render(&settings, None, AlertLook::FULL).unwrap());
    assert_eq!((empty.width, empty.height), (300, 100));
    assert_eq!(empty.inked(0, 0, 300, 100), 0);
    let gone = renderer
        .render(
            &settings,
            Some(&card("ada followed", None)),
            AlertLook::GONE,
        )
        .unwrap();
    assert_eq!(Pixels::of(&gone).inked(0, 0, 300, 100), 0);
}

#[test]
fn the_card_has_its_background_band_and_text_inside_the_padding() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(400, 120);
    let alert = card("ada cheered 100 bits", Some("great stream"));
    let ink = Pixels::of(
        &renderer
            .render(&settings, Some(&alert), AlertLook::FULL)
            .unwrap(),
    );
    // The band is 24 / 5 = 4.8 px wide, then 20 px of padding.
    assert!(ink.inked(25, 20, 380, 100) > 200, "the text has ink");
    assert_eq!(ink.inked(0, 0, 400, 19), 0, "nothing in the top padding");
    assert_eq!(ink.inked(381, 0, 400, 120), 0, "nothing in the right one");
    assert_eq!(ink.inked(0, 101, 400, 120), 0, "nothing in the bottom one");
    // The message is drawn under the sentence.
    let alone = Pixels::of(
        &renderer
            .render(
                &settings,
                Some(&card("ada cheered 100 bits", None)),
                AlertLook::FULL,
            )
            .unwrap(),
    );
    assert_ne!(ink.data, alone.data);

    settings.background_rgba = 0x2040_60FF;
    settings.accent_rgba = 0xFF00_00FF;
    let filled = Pixels::of(
        &renderer
            .render(&settings, Some(&alert), AlertLook::FULL)
            .unwrap(),
    );
    assert_eq!(filled.at(390, 60), [0x20, 0x40, 0x60, 0xFF]);
    assert_eq!(filled.at(2, 60), [0xFF, 0x00, 0x00, 0xFF]);
}

#[test]
fn a_long_sentence_and_a_long_message_go_on_in_more_rows() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(300, 200);
    let alert = card(
        "somebody_with_a_name is raiding with 123 viewers",
        Some(&"many kind words ".repeat(12)),
    );
    let pixels = Pixels::of(
        &renderer
            .render(&settings, Some(&alert), AlertLook::FULL)
            .unwrap(),
    );
    // Two rows of 30 px and four of 18, centred: from 34 to 166.
    let x = 24 + 34;
    for (top, bottom) in [(34, 64), (64, 94), (97, 115), (115, 133), (133, 151)] {
        assert!(pixels.inked(x, top, 280, bottom) > 30, "{top}");
    }
    assert_eq!(pixels.inked(281, 0, 300, 200), 0, "nothing in the padding");
    // No room for a second row: the message still is under the sentence.
    let low = widget(300, 90);
    let pixels = Pixels::of(
        &renderer
            .render(&low, Some(&alert), AlertLook::FULL)
            .unwrap(),
    );
    assert!(pixels.inked(x, 53, 280, 70) > 30);
}

#[test]
fn a_right_to_left_message_ends_at_its_left() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(400, 120);
    // Whether the underscores, the only ink under the baseline of the
    // message (84), are the last ink on the right.
    let underscores_last = |message: &str| {
        let alert = card("ada", Some(message));
        let frame = renderer
            .render(&settings, Some(&alert), AlertLook::FULL)
            .unwrap();
        let pixels = Pixels::of(&frame);
        assert!(pixels.inked(20, 85, 380, 90) > 0, "underscores: {message}");
        let right = (0..400)
            .rfind(|&x| pixels.inked(x, 72, x + 1, 90) > 0)
            .unwrap();
        pixels.inked(right - 5, 85, right + 1, 90) > 0
    };
    assert!(!underscores_last("שלום ____"));
    assert!(underscores_last("hello ____"));
}

#[test]
fn the_look_fades_moves_and_scales_the_card() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(200, 100);
    settings.background_rgba = 0x2040_60FF;
    let alert = card("hi", None);
    let half = AlertLook {
        opacity_permille: 500,
        ..AlertLook::FULL
    };
    let faded = Pixels::of(&renderer.render(&settings, Some(&alert), half).unwrap());
    let [r, g, b, a] = faded.at(190, 50);
    assert!((127..=128).contains(&a), "half opaque: {a}");
    assert!(r.abs_diff(0x20) <= 1 && g.abs_diff(0x40) <= 1 && b.abs_diff(0x60) <= 1);

    // Half the height down: the top half is empty.
    let dropped = AlertLook {
        drop_permille: 500,
        ..AlertLook::FULL
    };
    let low = Pixels::of(&renderer.render(&settings, Some(&alert), dropped).unwrap());
    assert_eq!(low.inked(0, 0, 200, 49), 0);
    assert_eq!(low.at(190, 75), [0x20, 0x40, 0x60, 0xFF]);

    // At 60 % about the centre: the corners are empty, the centre is not.
    let small = AlertLook {
        scale_permille: 600,
        ..AlertLook::FULL
    };
    let popped = Pixels::of(&renderer.render(&settings, Some(&alert), small).unwrap());
    assert_eq!(popped.inked(0, 0, 200, 19), 0);
    assert_eq!(popped.inked(0, 81, 200, 100), 0);
    assert_eq!(popped.at(150, 50)[3], 0xFF);
}

#[test]
fn a_hostile_name_stays_text() {
    let Some(renderer) = renderer() else { return };
    let settings = widget(400, 100);
    let hostile = card(
        "</text><rect width=\"999\" height=\"999\" fill=\"red\"/><text>",
        Some("<svg onload='x'>&amp; \u{FFFF}\""),
    );
    let pixels = Pixels::of(
        &renderer
            .render(&settings, Some(&hostile), AlertLook::FULL)
            .unwrap(),
    );
    assert!(pixels.inked(25, 20, 380, 80) > 100, "drawn as text");
    // A rectangle let into the SVG would cover the padding in red.
    assert_eq!(pixels.inked(0, 0, 400, 19), 0);
}

#[test]
fn settings_out_of_range_are_refused_without_quoting_the_card() {
    let Some(renderer) = renderer() else { return };
    let mut settings = widget(100, 100);
    settings.font_px = 0;
    let error = renderer
        .render(
            &settings,
            Some(&card("secret-name", Some("secret-text"))),
            AlertLook::FULL,
        )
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
        .render(&settings, Some(&card("hi", None)), AlertLook::FULL)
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
    // Half red over blue in the widget's background, right of the text.
    let [b, g, r, _] = bgra(95, 25);
    assert!(
        r.abs_diff(128) <= 2 && b.abs_diff(127) <= 2 && g <= 1,
        "{r} {g} {b}"
    );
    // Blue outside the widget.
    assert_eq!(bgra(150, 75)[..3], [255, 0, 0]);
}
