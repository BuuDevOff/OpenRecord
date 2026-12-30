//! The messages of the chat panel (ADR-0444): the author in a circle with
//! the platform's badge at its corner, the name in a colour that can be
//! read, the time aside, and the text under them. The messages an author
//! writes one after the other are drawn as one block.

use gpui::{div, prelude::*, Context, Div, FontWeight, Hsla, Rgba, Role, SharedString, Stateful};
use openrecord_domain::chat::{AuthorBadge, Segment};
use openrecord_domain::platform::{self, PlatformId};

use super::model::{self, ChatRow};
use super::ChatPanel;
use crate::components::platform_badge;
use crate::locale::{text, Key, Language};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing, with_alpha};

/// Side of an author's circle.
pub(super) const AVATAR: f32 = 26.0;
/// Side of the platform's badge at the corner of the circle.
const CORNER: f32 = 13.0;
/// Height of a line of a message.
const LINE: f32 = 18.0;
/// The least a name differs from what is under it (WCAG 2.2, 1.4.3), with
/// room for the glass letting some of the backdrop through.
const NAME_CONTRAST: f32 = 5.5;
/// The hues of authors whose platform gives no colour, in turns.
const HUES: [f32; 8] = [0.74, 0.58, 0.47, 0.36, 0.13, 0.06, 0.95, 0.85];

/// WCAG 2.2 relative luminance of `color`.
fn luminance(color: Hsla) -> f32 {
    let rgba = Rgba::from(color);
    let linear = |c: f32| {
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b)
}

/// `color` as light or as dark as a name has to be on the panels of
/// `palette`, its hue kept: a platform lets its users pick a dark blue,
/// which nobody reads on dark glass.
pub(super) fn readable(color: Hsla, palette: &Palette) -> Hsla {
    let color = Hsla { a: 1.0, ..color };
    let ground = luminance(palette.window);
    let dark = luminance(palette.text) > ground;
    let enough = |color: Hsla| {
        let own = luminance(color);
        let (light, low) = if own > ground {
            (own, ground)
        } else {
            (ground, own)
        };
        (own > ground) == dark && (light + 0.05) / (low + 0.05) >= NAME_CONTRAST
    };
    if enough(color) {
        return color;
    }
    // Luminance follows lightness: look for the nearest one that will do.
    let (mut short, mut good) = (color.l, if dark { 1.0 } else { 0.0 });
    for _ in 0..7 {
        let middle = f32::midpoint(short, good);
        if enough(Hsla { l: middle, ..color }) {
            good = middle;
        } else {
            short = middle;
        }
    }
    Hsla { l: good, ..color }
}

/// The colour of the author of `row`: the platform's, or one that stays the
/// same for the same name.
fn author_color(row: &ChatRow, palette: &Palette) -> Hsla {
    let color = row.author_rgb.map_or_else(
        || {
            let sum = row.author.bytes().fold(7_usize, |sum, byte| {
                sum.wrapping_mul(31).wrapping_add(usize::from(byte))
            });
            Hsla {
                h: HUES[sum % HUES.len()],
                s: 0.75,
                l: 0.66,
                a: 1.0,
            }
        },
        |rgb| with_alpha(rgb, 1.0),
    );
    readable(color, palette)
}

/// The badge of `platform`: the catalog's, or a grey tile with its
/// initial for a platform the catalog does not know.
pub(super) fn badge(platform: &PlatformId, size: f32) -> Div {
    if let Some(info) = platform::find(platform) {
        return platform_badge(info, size);
    }
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px((size * 0.28).round()))
        .bg(with_alpha(platform::UNBRANDED_RGB, 1.0))
        .text_size(px((size * 0.5).round()))
        .font_weight(FontWeight::BOLD)
        .text_color(with_alpha(0x00FF_FFFF, 0.92))
        .child(initial(platform.as_str()))
}

/// The first letter or digit of `name`, in capitals.
fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
}

/// An author's badge as a small tag. The row's label says it in words.
fn author_badge(badge: AuthorBadge, language: Language, palette: &Palette) -> Div {
    let own = badge == AuthorBadge::Broadcaster;
    let color = if own {
        palette.accent_text
    } else {
        palette.text_muted
    };
    div()
        .flex_none()
        .px(px(5.0))
        .rounded(px(4.0))
        .bg(Hsla { a: 0.14, ..color })
        .text_size(px(font_size::CAPTION - 1.0))
        .line_height(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(model::badge_name(badge, language))
}

impl ChatPanel {
    /// The author's circle: their picture, or their initial in their
    /// colour, with the platform at its corner.
    fn author_circle(&self, row: &ChatRow, color: Hsla) -> Div {
        let face = self.pictures.avatar(row, AVATAR).unwrap_or_else(|| {
            div()
                .size(px(AVATAR))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(Hsla { a: 0.18, ..color })
                .text_size(px(font_size::LABEL))
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .child(initial(&row.author))
        });
        div()
            .flex_none()
            .relative()
            .size(px(AVATAR))
            .mt(px(2.0))
            .child(face)
            .child(
                div()
                    .absolute()
                    .right(px(-4.0))
                    .bottom(px(-3.0))
                    .child(badge(&row.platform, CORNER)),
            )
    }

    /// The name, the badges and the time over a message.
    fn author_line(
        &self,
        index: usize,
        row: &ChatRow,
        color: Hsla,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let name = SharedString::from(row.author.clone());
        let mention = name.clone();
        div()
            .flex()
            .items_center()
            .gap(px(spacing::XS))
            .h(px(LINE))
            .child(
                div()
                    .id(("chat-author", index))
                    .debug_selector(move || format!("chat-author-{index}"))
                    .min_w(px(0.0))
                    .truncate()
                    .cursor_pointer()
                    .hover(Styled::underline)
                    .text_size(px(font_size::LABEL))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .on_click(cx.listener(move |panel, _, window, cx| {
                        panel.mention(&mention, window, cx);
                    }))
                    .child(name),
            )
            .children(
                row.badges
                    .iter()
                    .map(|&badge| author_badge(badge, self.language, palette)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .text_size(px(font_size::CAPTION))
                    .text_color(palette.text_faint)
                    .child(row.time.clone()),
            )
    }

    /// What was said, emotes as their picture or their code.
    fn said(&self, index: usize, row: &ChatRow, palette: &Palette) -> Div {
        let line = div()
            .max_w_full()
            .flex()
            .flex_wrap()
            .items_baseline()
            .line_height(px(LINE));
        if row.removed {
            return line
                .italic()
                .text_color(palette.text_muted)
                .child(text(Key::ChatRemoved, self.language));
        }
        row.segments
            .iter()
            .enumerate()
            .fold(line, |line, (at, segment)| {
                line.child(match segment {
                    // No wider than the row, or it is cut and not wrapped.
                    Segment::Text(text) => {
                        div().max_w_full().child(text.clone()).into_any_element()
                    }
                    Segment::Emote { code, image } => self
                        .pictures
                        .emote(index, at, code, image.as_ref(), palette.accent_text)
                        .unwrap_or_else(|| {
                            div()
                                .text_color(palette.accent_text)
                                .font_weight(FontWeight::MEDIUM)
                                .child(code.clone())
                                .into_any_element()
                        }),
                })
            })
    }

    /// One message; `follows` when its author wrote the one above too.
    pub(super) fn row(
        &self,
        index: usize,
        row: &ChatRow,
        follows: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let color = author_color(row, palette);
        let hover = palette.raised;
        let said = self.said(index, row, palette);
        let line = div()
            .id(("chat-row", index))
            .debug_selector(move || format!("chat-row-{index}"))
            .role(Role::ListItem)
            .aria_label(SharedString::from(row.label.clone()))
            .flex()
            .flex_none()
            .gap(px(spacing::S + 2.0))
            .px(px(spacing::XS + 2.0))
            .rounded(px(radius::SM))
            .hover(move |style| style.bg(hover))
            .text_size(px(font_size::BODY))
            .text_color(palette.text);
        if follows {
            return line
                .py(px(1.0))
                .child(div().flex_none().w(px(AVATAR)))
                .child(said.flex_1().min_w(px(0.0)));
        }
        line.pt(px(spacing::XS + 1.0))
            .pb(px(1.0))
            .when(index > 0, |line| line.mt(px(3.0)))
            .child(self.author_circle(row, color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(self.author_line(index, row, color, palette, cx))
                    .child(said),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ThemeKind, ThemeSettings};

    #[test]
    fn every_name_can_be_read_whatever_its_colour() {
        for theme in [ThemeKind::DarkGlass, ThemeKind::LightGlass] {
            let palette = ThemeSettings {
                theme,
                ..ThemeSettings::default()
            }
            .palette();
            let ground = luminance(palette.window);
            for rgb in [
                0x0000_0000,
                0x0000_00FF,
                0x00FF_0000,
                0x0000_FF00,
                0x00FF_FFFF,
                0x008A_2BE2,
                0x0080_8080,
            ] {
                let own = luminance(readable(with_alpha(rgb, 1.0), &palette));
                let ratio = (own.max(ground) + 0.05) / (own.min(ground) + 0.05);
                assert!(ratio >= 4.5, "{rgb:06x} in {theme:?}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn a_colour_that_reads_well_is_left_as_it_is() {
        let palette = ThemeSettings::default().palette();
        let color = with_alpha(0x00FF_D166, 1.0);
        assert_eq!(readable(color, &palette), color);
    }

    #[test]
    fn a_name_without_a_letter_still_has_a_mark() {
        assert_eq!(initial("_éva"), "É");
        assert_eq!(initial("___"), "?");
    }
}
