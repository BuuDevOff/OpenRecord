//! A plugin as a card: its picture, or a cover drawn for it, its name, who
//! made it, what it does, and its button. Under the pointer the picture
//! comes a little closer and the card lights up; at rest nothing moves.

use std::sync::Arc;

use gpui::{
    canvas, div, img, linear_color_stop, linear_gradient, prelude::*, AnimationExt, AnyElement,
    Bounds, BoxShadow, Context, Corners, Div, FocusHandle, FontWeight, Hsla, ImageSource,
    ObjectFit, Pixels, RenderImage, Role, SharedString, SpringAnimation, Stateful,
};
use openrecord_application::ports::plugin_registry::PluginCategory;

use super::look::Look;
use super::MarketplaceView;
use crate::components::{focus_ring, icon, IconName};
use crate::theme::Palette;
use crate::tokens::{
    elevation, font_size, icon_size, line_height, motion, px, radius, spacing, with_alpha, BLACK,
    INDIGO_600, INK_950, ORCHID_300, VIOLET_500, VIOLET_700, VIOLET_800, WHITE,
};

/// How wide a card is.
pub(super) const WIDTH: f32 = 272.0;
/// How tall its picture is: 16:9.
const PICTURE: f32 = 153.0;
/// How much closer the picture comes under the pointer.
const CLOSER: f32 = 0.07;

/// What a press on a card does.
pub(super) type Opens = Arc<dyn Fn(&mut MarketplaceView, &mut Context<'_, MarketplaceView>)>;

/// What a card says and does.
pub(super) struct Face {
    /// Its element, one of its own wherever the plugin is shown twice.
    pub id: SharedString,
    pub title: SharedString,
    /// What a screen reader calls it.
    pub name: SharedString,
    /// Who made it, and its category.
    pub about: String,
    pub summary: SharedString,
    /// Whether `summary` warns.
    pub warns: bool,
    pub category: Option<PluginCategory>,
    pub cover: Option<Arc<RenderImage>>,
    pub logo: Option<Arc<RenderImage>>,
    /// In a corner of the picture.
    pub badge: Option<SharedString>,
    /// At the bottom, before the button.
    pub foot: Option<(IconName, SharedString)>,
    pub control: Option<AnyElement>,
}

/// The mark of a category.
pub(super) const fn mark_of(category: Option<PluginCategory>) -> IconName {
    match category {
        Some(PluginCategory::Source) => IconName::Camera,
        Some(PluginCategory::AudioEffect) => IconName::Mixer,
        Some(PluginCategory::Widget) => IconName::Layout,
        Some(PluginCategory::Destination) => IconName::Live,
        Some(PluginCategory::Theme) => IconName::Palette,
        None => IconName::Puzzle,
    }
}

/// The two colours of the cover drawn for `title`: always the same ones.
fn colours(title: &str) -> (Hsla, Hsla) {
    const PAIRS: [(u32, u32); 4] = [
        (VIOLET_700, INDIGO_600),
        (INDIGO_600, VIOLET_800),
        (VIOLET_500, VIOLET_800),
        (ORCHID_300, VIOLET_700),
    ];
    let sum: usize = title.bytes().map(usize::from).sum();
    let (from, to) = PAIRS[sum % PAIRS.len()];
    (with_alpha(from, 1.0), with_alpha(to, 1.0))
}

/// The cover of a plugin without a picture: its colours and its mark.
pub(super) fn drawn_cover(title: &str, category: Option<PluginCategory>, mark: f32) -> Div {
    let (from, to) = colours(title);
    div()
        .size_full()
        .rounded(px(radius::LG - 1.0))
        .relative()
        .overflow_hidden()
        .bg(linear_gradient(
            135.0,
            linear_color_stop(from, 0.0),
            linear_color_stop(to, 1.0),
        ))
        .child(
            div()
                .absolute()
                .right(px(-mark * 0.12))
                .bottom(px(-mark * 0.18))
                .child(icon(mark_of(category), mark, with_alpha(WHITE, 0.22))),
        )
}

/// `image` filling what it is put in, with the corners of a panel.
pub(super) fn filling(image: Arc<RenderImage>) -> impl IntoElement {
    painted(image, 0.0, Corners::all(px(radius::LG - 1.0)))
}

/// `image` filling what it is put in from its middle, larger by the share
/// `by`: what passes is cut, and the `corners` stay round.
fn painted(image: Arc<RenderImage>, by: f32, corners: Corners<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let fitted = ObjectFit::Cover.get_bounds(bounds, image.size(0));
            let whole =
                Bounds::centered_at(fitted.center(), fitted.size.map(|side| side * (1.0 + by)));
            // One that cannot be drawn leaves its place empty.
            let _ = window.paint_image(bounds, whole, corners, Arc::clone(&image), 0, false);
        },
    )
    .size_full()
}

/// A logo `size` wide, or the mark of the category.
pub(super) fn logo(
    image: Option<Arc<RenderImage>>,
    category: Option<PluginCategory>,
    size: f32,
) -> Div {
    let tile = div()
        .flex_none()
        .size(px(size))
        .rounded(px(size * 0.24))
        .overflow_hidden()
        .bg(with_alpha(INK_950, 1.0))
        .border_1()
        .border_color(with_alpha(WHITE, 0.18));
    match image {
        Some(image) => tile.child(
            img(ImageSource::Render(image))
                .size_full()
                .rounded(px(size * 0.24))
                .object_fit(ObjectFit::Cover),
        ),
        None => tile.flex().items_center().justify_center().child(icon(
            mark_of(category),
            size * 0.5,
            with_alpha(WHITE, 0.9),
        )),
    }
}

/// A word on a picture.
pub(super) fn badge(words: SharedString) -> Div {
    div()
        .px(px(spacing::S))
        .py(px(2.0))
        .rounded_full()
        .bg(with_alpha(INK_950, 0.78))
        .border_1()
        .border_color(with_alpha(WHITE, 0.2))
        .text_size(px(font_size::CAPTION))
        .line_height(px(line_height::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(with_alpha(WHITE, 1.0))
        .child(words)
}

/// The picture of a card, a little closer when `near`.
fn picture(face: &mut Face, near: bool) -> Div {
    let cover = face.cover.take();
    let bare = cover.is_none();
    let (title, category) = (face.title.clone(), face.category);
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(PICTURE))
        .overflow_hidden()
        .child(div().absolute().size_full().with_spring(
            "picture",
            SpringAnimation::new(motion::GLIDE).to(if near { 1.0_f32 } else { 0.0 }),
            move |within, at: f32| {
                if let Some(image) = cover {
                    let round = px(radius::LG - 1.0);
                    let corners = Corners {
                        top_left: round,
                        top_right: round,
                        ..Corners::default()
                    };
                    within.child(painted(image, CLOSER * at, corners))
                } else {
                    let mark = 132.0 * (1.0 + 2.0 * CLOSER * at);
                    within.child(drawn_cover(&title, category, mark).rounded_b(px(0.0)))
                }
            },
        ))
        // The logo, where the picture is only a cover.
        .when(bare, |top| {
            top.child(
                div()
                    .absolute()
                    .left(px(spacing::L))
                    .bottom(px(spacing::L))
                    .child(logo(face.logo.take(), face.category, 48.0)),
            )
        })
        .when_some(face.badge.take(), |top, words| {
            top.child(
                div()
                    .absolute()
                    .top(px(spacing::S))
                    .left(px(spacing::S))
                    .child(badge(words)),
            )
        })
}

/// The words of a card and its button.
fn words(face: &mut Face, palette: &Palette) -> Div {
    let small = |color: Hsla| {
        div()
            .text_size(px(font_size::CAPTION))
            .line_height(px(line_height::CAPTION))
            .text_color(color)
    };
    div()
        .flex_1()
        .flex()
        .flex_col()
        .p(px(spacing::M))
        .child(
            div()
                .truncate()
                .text_size(px(font_size::TITLE))
                .line_height(px(line_height::TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text)
                .child(face.title.clone()),
        )
        .child(
            small(palette.text_muted)
                .truncate()
                .child(std::mem::take(&mut face.about)),
        )
        .child(
            div()
                .mt(px(spacing::S))
                .h(px(line_height::BODY * 2.0))
                .line_clamp(2)
                .text_size(px(font_size::LABEL))
                .line_height(px(line_height::BODY))
                .text_color(if face.warns {
                    palette.error_text
                } else {
                    palette.text_muted
                })
                .child(face.summary.clone()),
        )
        .child(
            div()
                .mt(px(spacing::M))
                .h(px(crate::tokens::control::LG))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(spacing::S))
                .child(
                    small(palette.text_muted)
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(spacing::XS))
                        .when_some(face.foot.take(), |foot, (glyph, said)| {
                            foot.child(icon(glyph, icon_size::SM, palette.text_muted))
                                .child(div().min_w_0().truncate().child(said))
                        }),
                )
                .children(face.control.take()),
        )
}

/// The card of `face`; a press anywhere but on its button opens the page
/// of the plugin, when `opens`.
pub(super) fn card(
    mut face: Face,
    focus: &FocusHandle,
    opens: Option<Opens>,
    look: &Look<'_>,
) -> Stateful<Div> {
    let (palette, cx) = (look.palette, look.cx);
    let id = face.id.clone();
    let near = look.near == Some(&id);
    let ringed = look.window.last_input_was_keyboard() && focus.is_focused(look.window);
    let top = picture(&mut face, near);
    let below = words(&mut face, palette);
    let hovered = id.clone();
    let card = div()
        .id(id.clone())
        .role(if opens.is_some() {
            Role::Button
        } else {
            Role::ListItem
        })
        .aria_label(face.name.clone())
        .relative()
        .flex_none()
        .w(px(WIDTH))
        .flex()
        .flex_col()
        .rounded(px(radius::LG))
        .border_1()
        .border_color(if near {
            palette.shared.accent_edge
        } else {
            palette.border
        })
        .bg(if near {
            palette.raised_hover
        } else {
            palette.raised
        })
        .when(near, |card| {
            let shade = with_alpha(BLACK, elevation::OVERLAY.alpha);
            let lift = BoxShadow::new(px(0.0), px(elevation::OVERLAY.y), shade);
            card.shadow(vec![lift.blur_radius(px(elevation::OVERLAY.blur))])
        })
        .on_hover(cx.listener(move |view, over: &bool, _, cx| {
            let Some(browse) = &mut view.browse else {
                return;
            };
            if *over {
                browse.near = Some(hovered.clone());
            } else if browse.near.as_ref() == Some(&hovered) {
                browse.near = None;
            }
            cx.notify();
        }))
        .child(top)
        .child(below)
        .when_some(opens, |card, open| {
            card.track_focus(focus)
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, _, cx| open(view, cx)))
        })
        .when(ringed, |card| {
            card.child(focus_ring(radius::LG, super::BUTTON_BORDER, palette))
        });
    #[cfg(test)]
    let card = card.debug_selector(move || id.to_string());
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_keeps_its_colours_and_every_category_has_its_mark() {
        assert_eq!(colours("Notes"), colours("Notes"));
        let marks: Vec<IconName> = PluginCategory::ALL
            .into_iter()
            .map(|category| mark_of(Some(category)))
            .chain([mark_of(None)])
            .collect();
        for (at, mark) in marks.iter().enumerate() {
            assert!(!marks[..at].contains(mark), "{mark:?}");
        }
    }
}
