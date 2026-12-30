//! A row of cards that runs past the side of the page, with an arrow at
//! each end that has somewhere to go. An arrow glides the row along by what
//! is in view; at rest nothing is drawn again.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, ease_out_quint, point, prelude::*, AnyElement, Role, ScrollHandle, SharedString, Window,
};

use super::card::WIDTH;
use super::look::Look;
use crate::components::{icon_only_button, ButtonKind, IconName, RING_ROOM};
use crate::locale::Key;
use crate::tokens::{px, spacing};

/// How long an arrow takes to bring the next cards.
const GLIDE: Duration = Duration::from_millis(420);
/// One card and the space after it.
const STEP: f32 = WIDTH + spacing::L;

#[derive(Debug, Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: Instant,
}

/// Where a row is.
#[derive(Clone, Default)]
pub(super) struct Strip {
    scroll: ScrollHandle,
    glide: Rc<Cell<Option<Glide>>>,
}

/// Where `glide` is at `now`, and whether it has arrived.
fn at(glide: Glide, now: Instant) -> (f32, bool) {
    let part = now.saturating_duration_since(glide.since).as_secs_f32() / GLIDE.as_secs_f32();
    if part >= 1.0 {
        return (glide.to, true);
    }
    let eased = ease_out_quint()(part);
    (glide.from + (glide.to - glide.from) * eased, false)
}

/// Where a row at `offset`, `seen` wide and able to go as far as `most`,
/// goes for its next cards, or for those `back`. Offsets grow leftwards, so
/// they are negative.
fn next(offset: f32, seen: f32, most: f32, back: bool) -> f32 {
    let by = (seen / STEP).floor().max(1.0) * STEP;
    let to = if back { offset + by } else { offset - by };
    // On a card's edge.
    let to = (to / STEP).round() * STEP;
    to.clamp(-most, 0.0)
}

impl Strip {
    fn go(&self, back: bool, window: &mut Window, still: bool) {
        let seen = f32::from(self.scroll.bounds().size.width);
        let most = f32::from(self.scroll.max_offset().x).abs();
        let from = f32::from(self.scroll.offset().x);
        // A second press goes on from where the first one leads.
        let base = self.glide.get().map_or(from, |glide| glide.to);
        let to = next(base, seen, most, back);
        if still {
            self.scroll.set_offset(point(px(to), px(0.0)));
        } else {
            let since = Instant::now();
            self.glide.set(Some(Glide { from, to, since }));
        }
        window.refresh();
    }

    /// Move a row that glides, and ask for its next frame.
    fn step(&self, window: &Window) {
        let Some(glide) = self.glide.get() else {
            return;
        };
        let (offset, arrived) = at(glide, Instant::now());
        self.scroll.set_offset(point(px(offset), px(0.0)));
        if arrived {
            self.glide.set(None);
        } else {
            window.request_animation_frame();
        }
    }

    /// The row called `id`, its title and its cards.
    pub(super) fn draw(
        &self,
        id: &SharedString,
        title: &str,
        cards: Vec<AnyElement>,
        focuses: &super::look::Focuses,
        look: &Look<'_>,
    ) -> AnyElement {
        self.step(look.window);
        let count = cards.len();
        let most = f32::from(self.scroll.max_offset().x).abs();
        let offset = f32::from(self.scroll.offset().x);
        let runs_past = most > 1.0;
        let arrow = |back: bool| {
            let key = if back {
                Key::MarketplaceBefore
            } else {
                Key::MarketplaceAfter
            };
            let name = look.fill(key, &[("row", title)]);
            let id = format!("{id}-{}", if back { "before" } else { "after" });
            let glyph = if back {
                IconName::ChevronBack
            } else {
                IconName::Chevron
            };
            let ends = if back {
                offset > -1.0
            } else {
                offset < 1.0 - most
            };
            let strip = self.clone();
            let focus = focuses.of(id.clone(), look.cx);
            icon_only_button(
                SharedString::from(id),
                glyph,
                ButtonKind::Quiet,
                ends,
                look.palette,
            )
            .aria_label(name)
            .track_focus(&focus)
            .when(!ends, |arrow| {
                arrow.on_click(move |_, window, cx| strip.go(back, window, cx.reduce_motion()))
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(look.heading(title.to_owned()))
                    .when(runs_past, |head| {
                        head.child(div().flex().child(arrow(true)).child(arrow(false)))
                    }),
            )
            .child(
                div()
                    .id(id.clone())
                    .role(Role::List)
                    .aria_label(format!("{title} ({count})"))
                    .flex()
                    .gap(px(spacing::L))
                    // Room for the light around a card.
                    .p(px(RING_ROOM))
                    .mx(px(-RING_ROOM))
                    .overflow_x_scroll()
                    // The wheel goes on moving the page.
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.scroll)
                    .children(cards),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrow_brings_the_cards_after_those_in_view_and_stops_at_the_ends() {
        let seen = STEP * 3.5;
        assert!((next(0.0, seen, 5000.0, false) + STEP * 3.0).abs() < 0.01);
        assert!((next(-STEP * 3.0, seen, 5000.0, true)).abs() < 0.01);
        assert!((next(-STEP * 3.0, seen, 1000.0, false) + 1000.0).abs() < 0.01);
        // A page narrower than a card still moves by one.
        assert!((next(0.0, 100.0, 5000.0, false) + STEP).abs() < 0.01);
    }

    #[test]
    fn a_glide_arrives_and_ends() {
        let since = Instant::now();
        let glide = Glide {
            from: 0.0,
            to: -300.0,
            since,
        };
        assert_eq!(at(glide, since), (0.0, false));
        let (half, arrived) = at(glide, since + GLIDE / 2);
        assert!((-300.0..-150.0).contains(&half) && !arrived);
        assert_eq!(at(glide, since + GLIDE), (-300.0, true));
    }
}
