//! Production tab: preview-dominant workspace (TASK.md 11.4, 11.6).
//!
//! Nothing here is wired to the pipeline yet. Canvases are placeholders
//! without video, lists hold clearly labeled sample data, and the transport
//! buttons are disabled.

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, AnyElement, Div, FontWeight, SharedString,
};

use crate::components::{button, glass_panel, section_header, toggle, ButtonKind};
use crate::theme::Palette;
use crate::tokens::{self, font_size, px, radius, spacing, with_alpha};

const SAMPLE: &str = "Sample data";

/// Render the Production tab.
pub(super) fn render(palette: &Palette) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(
            div()
                .flex_1()
                .flex()
                .gap(px(spacing::M))
                .min_h(px(0.0))
                .child(left_sidebar(palette))
                .child(preview(palette))
                .child(right_sidebar(palette)),
        )
        .child(mixer(palette))
        .child(transport(palette))
        .into_any_element()
}

fn list_row(label: &str, active: bool, palette: &Palette) -> Div {
    let row = div()
        .flex()
        .items_center()
        .h(px(28.0))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .child(label.to_owned());
    if active {
        row.bg(with_alpha(tokens::VIOLET_600, 0.22))
            .text_color(palette.text)
    } else {
        row.text_color(palette.text_muted)
    }
}

fn left_sidebar(palette: &Palette) -> Div {
    let scenes = ["Main", "Just Chatting", "BRB"];
    let sources = [
        "Display Capture",
        "Webcam",
        "Chat Widget",
        "Alerts",
        "Music",
    ];
    let mut scene_panel =
        glass_panel(palette).child(section_header("Scenes", Some(SAMPLE.into()), palette));
    for (index, scene) in scenes.iter().enumerate() {
        scene_panel = scene_panel.child(list_row(scene, index == 0, palette));
    }
    let mut source_panel = glass_panel(palette).flex_1().child(section_header(
        "Sources",
        Some(SAMPLE.into()),
        palette,
    ));
    for source in sources {
        source_panel = source_panel.child(list_row(source, false, palette));
    }
    div()
        .w(px(220.0))
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(scene_panel)
        .child(source_panel)
}

fn canvas(label: &str, detail: &str, aspect: f32, palette: &Palette) -> Div {
    div()
        .h_full()
        .aspect_ratio(aspect)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(linear_gradient(
            135.0,
            linear_color_stop(with_alpha(tokens::VIOLET_600, 0.35), 0.0),
            linear_color_stop(with_alpha(tokens::INK_950, 0.85), 1.0),
        ))
        .child(
            div()
                .text_size(px(font_size::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(with_alpha(tokens::WHITE, 0.92))
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(with_alpha(tokens::WHITE, 0.7))
                .child(detail.to_owned()),
        )
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(with_alpha(tokens::VIOLET_200, 0.9))
                .child("Placeholder · no capture wired yet"),
        )
}

fn preview(palette: &Palette) -> Div {
    glass_panel(palette)
        .flex_1()
        .child(section_header(
            "Preview",
            Some("PC + Mobile canvases".into()),
            palette,
        ))
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(spacing::L))
                .min_h(px(0.0))
                .child(div().h(px(340.0)).child(canvas(
                    "PC",
                    "1920×1080 · 60 fps",
                    16.0 / 9.0,
                    palette,
                )))
                .child(div().h(px(340.0)).child(canvas(
                    "Mobile",
                    "1080×1920 · 60 fps",
                    9.0 / 16.0,
                    palette,
                ))),
        )
}

fn status_dot(color: gpui::Hsla) -> Div {
    div().size(px(8.0)).rounded_full().bg(color)
}

fn right_sidebar(palette: &Palette) -> Div {
    let mut destinations =
        glass_panel(palette).child(section_header("Destinations", Some(SAMPLE.into()), palette));
    for (index, name) in ["Twitch", "YouTube", "Kick", "TikTok"].iter().enumerate() {
        destinations = destinations.child(
            div()
                .flex()
                .items_center()
                .gap(px(spacing::S))
                .h(px(28.0))
                .child(status_dot(palette.text_faint))
                .child(div().flex_1().child((*name).to_owned()))
                .child(
                    div()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_faint)
                        .child("Not connected"),
                )
                .child(toggle(("destination", index), false, palette)),
        );
    }

    let messages = [
        ("Twitch", "nova_plays", "that transition was clean"),
        ("YouTube", "Léa M.", "first time here, love the layout"),
        ("Kick", "ghost", "gg"),
    ];
    let mut chat = glass_panel(palette).flex_1().child(section_header(
        "Global chat",
        Some(SAMPLE.into()),
        palette,
    ));
    for (platform, user, text) in messages {
        chat = chat.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(spacing::XS))
                        .child(
                            div()
                                .px(px(5.0))
                                .rounded(px(radius::SM))
                                .bg(palette.panel_strong)
                                .text_size(px(font_size::CAPTION))
                                .text_color(palette.text_muted)
                                .child(platform),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.accent_text)
                                .child(user),
                        ),
                )
                .child(div().text_color(palette.text_muted).child(text)),
        );
    }
    div()
        .w(px(270.0))
        .flex()
        .flex_col()
        .gap(px(spacing::M))
        .child(destinations)
        .child(chat)
}

fn channel_strip(name: &str, level: f32, palette: &Palette) -> Div {
    let meter = |fill: f32| {
        div()
            .w(px(6.0))
            .h(px(64.0))
            .flex()
            .flex_col()
            .justify_end()
            .rounded(px(3.0))
            .bg(palette.track)
            .child(
                div()
                    .w_full()
                    .h(px(64.0 * fill))
                    .rounded(px(3.0))
                    .bg(linear_gradient(
                        0.0,
                        linear_color_stop(palette.shared.meter_ok, 0.0),
                        linear_color_stop(palette.shared.meter_warn, 1.0),
                    )),
            )
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(spacing::XS))
        .w(px(76.0))
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(name.to_owned()),
        )
        .child(
            div()
                .flex()
                .gap(px(3.0))
                .child(meter(level))
                .child(meter(level * 0.92)),
        )
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child("— dB"),
        )
        .child(
            div()
                .flex()
                .gap(px(spacing::XS))
                .child(small_key("M", palette))
                .child(small_key("S", palette)),
        )
}

fn small_key(label: &str, palette: &Palette) -> Div {
    div()
        .size(px(20.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .border_1()
        .border_color(palette.border)
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_faint)
        .child(label.to_owned())
}

fn mixer(palette: &Palette) -> Div {
    let strips = [
        ("Mic", 0.0),
        ("Desktop", 0.0),
        ("Music", 0.0),
        ("Alerts", 0.0),
    ];
    let mut row = div().flex().gap(px(spacing::S));
    for (name, level) in strips {
        row = row.child(channel_strip(name, level, palette));
    }
    glass_panel(palette)
        .child(section_header(
            "Audio mixer",
            Some("Placeholder · no audio engine yet".into()),
            palette,
        ))
        .child(row)
}

fn indicator(label: &str, value: &str, palette: &Palette) -> Div {
    div()
        .flex()
        .gap(px(spacing::XS))
        .text_size(px(font_size::CAPTION))
        .child(div().text_color(palette.text_faint).child(label.to_owned()))
        .child(div().text_color(palette.text_muted).child(value.to_owned()))
}

fn transport(palette: &Palette) -> Div {
    let hint: SharedString = "Controls are not wired to the pipeline yet".into();
    glass_panel(palette)
        .flex_row()
        .items_center()
        .gap(px(spacing::S))
        .child(button(
            "go-live",
            "Go Live",
            ButtonKind::Primary,
            true,
            palette,
        ))
        .child(button(
            "record",
            "● Record",
            ButtonKind::Primary,
            true,
            palette,
        ))
        .child(button(
            "replay",
            "Replay",
            ButtonKind::Secondary,
            true,
            palette,
        ))
        .child(button(
            "screenshot",
            "Screenshot",
            ButtonKind::Secondary,
            true,
            palette,
        ))
        .child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_faint)
                .child(hint),
        )
        .child(div().flex_1())
        .child(indicator("CPU", "—", palette))
        .child(indicator("GPU", "—", palette))
        .child(indicator("Dropped", "—", palette))
        .child(indicator("Upload", "—", palette))
}
