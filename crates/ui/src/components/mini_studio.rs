//! The studio in small: the panels of the Production tab drawn with a few
//! shapes, in any theme. The installer lights them one after the other, the
//! welcome shows a theme on it and points at the part it speaks of.
//!
//! A picture of the interface, not the interface: nothing in it answers.

use std::time::Duration;

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, Animation, AnimationExt, Div, Hsla,
    Pixels, SharedString,
};

use super::panel::{lift, rim};
use super::{icon, IconName};
use crate::theme::Palette;
use crate::tokens::{elevation, px, with_alpha, INDIGO_600, INK_950, ORCHID_300, WHITE};

/// The shape of the drawing: its height for a width of 100.
const HEIGHT: f32 = 60.0;
/// How much is left of the parts that are not pointed at.
const DIMMED: f32 = 0.38;

/// A part of the studio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioPart {
    /// The scenes and their sources, on the left.
    Scenes,
    /// The picture in the middle.
    Preview,
    /// The mixer under it.
    Mixer,
    /// The bar at the bottom: go live, record, save a clip.
    Transport,
    /// The channels, on the right.
    Channels,
}

impl StudioPart {
    /// Every part, in the order the installer lights them.
    pub const ALL: [Self; 5] = [
        Self::Scenes,
        Self::Preview,
        Self::Mixer,
        Self::Channels,
        Self::Transport,
    ];
}

/// The height of a drawing `width` wide.
fn height_of(width: f32) -> f32 {
    width * HEIGHT / 100.0
}

/// How long the light takes to go through the parts of the studio.
const TOUR: Duration = Duration::from_secs(5);

/// The part of the studio in the light, `at` of the way through its tour;
/// none at the end, where reduced motion leaves it.
fn part_at(at: f32) -> Option<StudioPart> {
    let mut end = 0.0;
    StudioPart::ALL.into_iter().find(|_| {
        end += 0.2;
        at < end
    })
}

/// [`mini_studio`] with its parts lit one after another, while something is
/// being done.
pub fn studio_tour(name: &'static str, palette: &Palette, width: f32) -> impl IntoElement {
    let look = *palette;
    div().with_animation("studio", Animation::new(TOUR).repeat(), move |frame, at| {
        frame.child(mini_studio(name, &look, width, part_at(at)))
    })
}

/// The studio in `palette`, `width` logical pixels wide, `lit` alone in the
/// light when there is one. `name` is what a test finds it by.
pub fn mini_studio(
    name: impl Into<SharedString>,
    palette: &Palette,
    width: f32,
    lit: Option<StudioPart>,
) -> Div {
    let name = name.into();
    let draw = Drawing {
        palette,
        unit: width / 100.0,
        lit,
    };
    let [violet, indigo] = palette.lights;
    div()
        .debug_selector(move || name.to_string())
        .flex_none()
        .relative()
        .overflow_hidden()
        .w(px(width))
        .h(px(height_of(width)))
        .rounded(draw.at(2.4))
        // Whole: the drawing is of the theme, not of what is behind it.
        .bg(palette.window.alpha(1.0))
        .border_1()
        .border_color(palette.border)
        .shadow(vec![lift(elevation::OVERLAY)])
        .flex()
        .flex_col()
        .gap(draw.at(1.4))
        .p(draw.at(1.6))
        .child(draw.corner_light(violet).top(draw.at(-12.0)).left(draw.at(-10.0)))
        .child(
            draw.corner_light(indigo)
                .bottom(draw.at(-14.0))
                .right(draw.at(-10.0)),
        )
        .child(draw.title())
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(draw.at(1.4))
                .child(draw.scenes())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(draw.at(1.4))
                        .child(draw.preview())
                        .child(draw.mixer()),
                )
                .child(draw.channels()),
        )
        .child(draw.transport())
}

struct Drawing<'a> {
    palette: &'a Palette,
    /// A hundredth of the width.
    unit: f32,
    lit: Option<StudioPart>,
}

impl Drawing<'_> {
    fn at(&self, share: f32) -> Pixels {
        px(share * self.unit)
    }

    fn corner_light(&self, color: Hsla) -> Div {
        div()
            .absolute()
            .w(self.at(50.0))
            .h(self.at(26.0))
            .rounded_full()
            .shadow(vec![
                gpui::BoxShadow::new(px(0.0), px(0.0), color).blur_radius(self.at(16.0))
            ])
    }

    /// A line of text, as it is seen from afar.
    fn line(&self, width: f32, color: Hsla) -> Div {
        div()
            .flex_none()
            .w(self.at(width))
            .h(self.at(1.1))
            .rounded_full()
            .bg(color)
    }

    fn quiet(&self) -> Hsla {
        self.palette.text_muted.opacity(0.45)
    }

    /// The panel of `part`: in the light, dimmed, or as it is.
    fn panel(&self, part: StudioPart) -> Div {
        let panel = div()
            .relative()
            .bg(self.palette.panel)
            .border_1()
            .border_color(self.palette.border)
            .rounded(self.at(1.6))
            .p(self.at(1.6));
        match self.lit {
            Some(lit) if lit == part => {
                panel
                    .border_color(self.palette.accent_text)
                    .shadow(vec![gpui::BoxShadow::new(
                        px(0.0),
                        px(0.0),
                        self.palette.shared.accent.opacity(0.55),
                    )
                    .blur_radius(self.at(5.0))])
            }
            Some(_) => panel.opacity(DIMMED),
            None => panel.shadow(vec![rim(self.palette.specular)]),
        }
    }

    fn accent(&self) -> gpui::Background {
        linear_gradient(
            180.0,
            linear_color_stop(self.palette.shared.accent_top, 0.0),
            linear_color_stop(self.palette.shared.accent_bottom, 1.0),
        )
    }

    fn title(&self) -> Div {
        div()
            .flex()
            .items_center()
            .gap(self.at(1.2))
            .h(self.at(3.0))
            .px(self.at(0.8))
            .child(
                div()
                    .size(self.at(2.4))
                    .rounded(self.at(0.7))
                    .bg(self.accent()),
            )
            .child(self.line(10.0, self.palette.text.opacity(0.75)))
            .child(div().flex_1())
            .child(self.line(6.0, self.palette.accent_text))
            .child(self.line(5.0, self.quiet()))
            .child(self.line(5.0, self.quiet()))
    }

    fn scenes(&self) -> Div {
        let row = |width: f32, chosen: bool| {
            div()
                .flex()
                .items_center()
                .h(self.at(3.4))
                .px(self.at(1.0))
                .rounded(self.at(0.9))
                .when(chosen, |row| row.bg(self.palette.selected))
                .child(self.line(
                    width,
                    if chosen {
                        self.palette.text.opacity(0.85)
                    } else {
                        self.quiet()
                    },
                ))
        };
        self.panel(StudioPart::Scenes)
            .w(self.at(18.0))
            .flex()
            .flex_col()
            .gap(self.at(0.7))
            .child(row(8.0, false))
            .child(row(10.0, true))
            .child(row(9.0, false))
            .child(row(6.0, false))
            .child(div().h(px(1.0)).my(self.at(0.8)).bg(self.palette.border))
            .children([9.0, 7.0, 10.0].map(|width| {
                div()
                    .flex()
                    .items_center()
                    .gap(self.at(1.0))
                    .h(self.at(3.0))
                    .px(self.at(1.0))
                    .child(
                        div()
                            .size(self.at(1.6))
                            .rounded(self.at(0.4))
                            .bg(self.palette.accent_text.opacity(0.8)),
                    )
                    .child(self.line(width, self.quiet()))
            }))
    }

    /// A game at dusk, and whoever plays it in a corner.
    fn preview(&self) -> Div {
        let shared = &self.palette.shared;
        let hill = |width: f32, height: f32, color: Hsla| {
            div()
                .absolute()
                .w(self.at(width))
                .h(self.at(height))
                .rounded_full()
                .bg(color)
        };
        let picture = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(self.at(1.0))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(with_alpha(INK_950, 1.0), 0.0),
                linear_color_stop(shared.accent_bottom, 1.0),
            ))
            .child(
                div()
                    .absolute()
                    .top(self.at(5.0))
                    .left(self.at(17.0))
                    .size(self.at(9.0))
                    .rounded_full()
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(with_alpha(ORCHID_300, 1.0), 0.0),
                        linear_color_stop(shared.accent_top, 1.0),
                    ))
                    .shadow(vec![gpui::BoxShadow::new(
                        px(0.0),
                        px(0.0),
                        with_alpha(ORCHID_300, 0.5),
                    )
                    .blur_radius(self.at(6.0))]),
            )
            .child(
                hill(46.0, 24.0, with_alpha(INDIGO_600, 0.75))
                    .left(self.at(-12.0))
                    .bottom(self.at(-15.0)),
            )
            .child(
                hill(56.0, 22.0, with_alpha(INK_950, 0.85))
                    .left(self.at(12.0))
                    .bottom(self.at(-15.0)),
            )
            .child(
                div()
                    .absolute()
                    .right(self.at(1.4))
                    .bottom(self.at(1.4))
                    .w(self.at(11.0))
                    .h(self.at(8.0))
                    .overflow_hidden()
                    .rounded(self.at(1.0))
                    .border_1()
                    .border_color(with_alpha(WHITE, 0.7))
                    .bg(shared.accent)
                    .child(
                        div()
                            .absolute()
                            .top(self.at(1.4))
                            .left(self.at(4.0))
                            .size(self.at(2.8))
                            .rounded_full()
                            .bg(with_alpha(WHITE, 0.92)),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(self.at(4.8))
                            .left(self.at(2.4))
                            .w(self.at(6.0))
                            .h(self.at(6.0))
                            .rounded_full()
                            .bg(with_alpha(WHITE, 0.92)),
                    ),
            );
        self.panel(StudioPart::Preview)
            .flex_1()
            .min_h_0()
            .p(self.at(1.2))
            .child(picture)
    }

    fn mixer(&self) -> Div {
        let shared = &self.palette.shared;
        let strip = |level: f32| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(self.at(0.9))
                .child(self.line(4.0, self.quiet()))
                .child(
                    div()
                        .h(self.at(1.5))
                        .w_full()
                        .rounded_full()
                        .overflow_hidden()
                        .bg(self.palette.track)
                        .child(div().h_full().w(gpui::relative(level)).rounded_full().bg(
                            linear_gradient(
                                90.0,
                                linear_color_stop(shared.meter_ok, 0.5),
                                linear_color_stop(
                                    if level > 0.75 {
                                        shared.meter_warn
                                    } else {
                                        shared.meter_ok
                                    },
                                    1.0,
                                ),
                            ),
                        )),
                )
        };
        self.panel(StudioPart::Mixer)
            .flex()
            .items_center()
            .gap(self.at(2.0))
            .children([0.82, 0.55, 0.36].map(strip))
    }

    fn channels(&self) -> Div {
        let colors = [0x0091_46FF, 0x00FF_0000, 0x0053_FC18];
        self.panel(StudioPart::Channels)
            .w(self.at(18.0))
            .flex()
            .flex_col()
            .gap(self.at(1.6))
            .child(self.line(8.0, self.palette.text.opacity(0.75)))
            .children(colors.into_iter().enumerate().map(|(place, rgb)| {
                let on = place != 1;
                div()
                    .flex()
                    .items_center()
                    .gap(self.at(1.0))
                    .child(
                        div()
                            .flex_none()
                            .size(self.at(3.2))
                            .rounded(self.at(0.9))
                            .bg(with_alpha(rgb, 1.0)),
                    )
                    .child(self.line(4.4, self.quiet()))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .when(on, |track| track.justify_end().bg(self.accent()))
                            .when(!on, |track| track.bg(self.palette.track))
                            .w(self.at(3.8))
                            .h(self.at(2.1))
                            .p(self.at(0.3))
                            .rounded_full()
                            .child(
                                div()
                                    .size(self.at(1.5))
                                    .rounded_full()
                                    .bg(with_alpha(WHITE, 0.95)),
                            ),
                    )
            }))
    }

    fn transport(&self) -> Div {
        let on = self.palette.shared.on_accent;
        let key = |width: f32, glyph: IconName, fill: gpui::Background, color: Hsla| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .w(self.at(width))
                .h(self.at(4.4))
                .rounded(self.at(1.2))
                .bg(fill)
                .child(icon(glyph, 2.6 * self.unit, color))
        };
        let raised: gpui::Background = self.palette.raised.into();
        self.panel(StudioPart::Transport)
            .p(self.at(1.2))
            .flex()
            .items_center()
            .gap(self.at(1.2))
            .child(key(11.0, IconName::Live, self.accent(), on))
            .child(key(11.0, IconName::Record, self.accent(), on))
            .child(key(5.0, IconName::Replay, raised, self.palette.text))
            .child(key(5.0, IconName::Screenshot, raised, self.palette.text))
            .child(div().flex_1())
            .child(self.line(8.0, self.quiet()))
            .child(self.line(5.0, self.quiet()))
    }
}
