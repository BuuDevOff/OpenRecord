//! Motion: short transitions that show what changed (owner request,
//! 2026-12-13). Each one plays once, when its element first appears or
//! its key changes, and none loops, so an idle window draws nothing. GPUI
//! draws the end state straight away when the system asks for reduced
//! motion.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gpui::{
    div, ease_out_quint, prelude::*, Animation, AnimationExt, App, ElementId, Styled, Window,
};

use crate::tokens::{self, px};

/// Content taking the place of other content: a tab, a settings page.
pub const ENTER: Duration = tokens::motion::ENTER;
/// A small piece of the interface arriving: a new row, an indicator.
pub const ARRIVE: Duration = tokens::motion::ARRIVE;
/// How far entering content rises into place, in logical pixels.
const RISE: f32 = 6.0;
/// How far an arriving row slides in from the left.
const SLIDE: f32 = 10.0;

/// The curve of every entrance: a quick start and a soft landing.
pub fn entrance(duration: Duration) -> Animation {
    Animation::new(duration).with_easing(ease_out_quint())
}

/// `element` fading in as it rises into place, the first time it is drawn
/// under `key`; a new key plays it again.
pub fn enter<E: IntoElement + Styled + 'static>(
    element: E,
    key: impl Into<ElementId>,
) -> impl IntoElement {
    element.with_animation(key, entrance(ENTER), |element, at| {
        element.relative().opacity(at).top(px((1.0 - at) * RISE))
    })
}

/// `element` fading in as it slides in from the left: a row just created.
pub fn arrive(element: impl IntoElement, key: impl Into<ElementId>) -> impl IntoElement {
    div()
        .relative()
        .child(element)
        .with_animation(key, entrance(ARRIVE), |wrapper, at| {
            wrapper.opacity(at).left(px(-(1.0 - at) * SLIDE))
        })
}

/// The rows of a list as last drawn, to tell which ones are new.
#[derive(Debug, Default)]
struct Arrivals {
    /// The rows drawn last time.
    seen: HashSet<u64>,
    /// When each row still arriving first showed.
    since: HashMap<u64, Instant>,
    /// Whether the list has been drawn before.
    primed: bool,
}

impl Arrivals {
    /// Note `rows`, drawn at `now`, and say which are still arriving.
    fn note(&mut self, rows: HashSet<u64>, now: Instant) -> HashSet<u64> {
        if self.primed {
            for row in rows.difference(&self.seen) {
                self.since.insert(*row, now);
            }
        }
        self.primed = true;
        self.since
            .retain(|row, since| rows.contains(row) && now.duration_since(*since) < ARRIVE);
        self.seen = rows;
        self.since.keys().copied().collect()
    }
}

/// Which of `rows`, the keys of the rows of list `list` drawn this frame,
/// arrived since the list was last drawn and are still animating in. The
/// first time the list is drawn none are: rows arrive when they are
/// created, not when their list shows. Give a list that shows other rows
/// (another scene's) another key.
pub fn arrivals(
    list: impl Into<ElementId>,
    rows: impl IntoIterator<Item = u64>,
    window: &mut Window,
    cx: &mut App,
) -> HashSet<u64> {
    let rows: HashSet<u64> = rows.into_iter().collect();
    let state = window.use_keyed_state(list, cx, |_, _| Arrivals::default());
    state.update(cx, |state, _| state.note(rows, Instant::now()))
}

#[cfg(test)]
mod tests {
    use super::super::headless;
    use super::*;

    #[test]
    fn with_reduced_motion_entrances_ask_for_no_frame() {
        let (mut cx, host) = headless::open(0_usize, |key, _, _| {
            div()
                .child(enter(div().size(px(40.0)), ("page", *key)))
                .child(arrive(div().size(px(40.0)), ("row", *key)))
                .into_any_element()
        });
        let next = |cx: &mut gpui::VisualTestContext| {
            host.update(cx, |host, cx| {
                host.state += 1;
                cx.notify();
            });
        };
        headless::frames(&mut cx, 60);
        next(&mut cx);
        assert!(headless::frames(&mut cx, 60) > 0, "a new key plays them");
        assert_eq!(headless::frames(&mut cx, 60), 0, "once");

        cx.update(|_, cx| cx.set_reduce_motion(true));
        headless::frames(&mut cx, 1);
        next(&mut cx);
        assert_eq!(headless::frames(&mut cx, 60), 0, "reduced: drawn in place");
    }

    fn set(keys: &[u64]) -> HashSet<u64> {
        keys.iter().copied().collect()
    }

    #[test]
    fn rows_already_there_when_the_list_first_shows_do_not_arrive() {
        let mut arrivals = Arrivals::default();
        let start = Instant::now();
        assert!(arrivals.note(set(&[1, 2, 3]), start).is_empty());
        assert!(arrivals.note(set(&[1, 2, 3]), start).is_empty());
    }

    #[test]
    fn a_new_row_arrives_for_the_length_of_its_animation() {
        let mut arrivals = Arrivals::default();
        let start = Instant::now();
        arrivals.note(set(&[1, 2]), start);
        assert_eq!(arrivals.note(set(&[1, 2, 7]), start), set(&[7]));
        let midway = start + ARRIVE / 2;
        assert_eq!(arrivals.note(set(&[1, 2, 7]), midway), set(&[7]));
        let after = start + ARRIVE;
        assert!(arrivals.note(set(&[1, 2, 7]), after).is_empty());
    }

    #[test]
    fn a_row_removed_while_arriving_is_forgotten() {
        let mut arrivals = Arrivals::default();
        let start = Instant::now();
        arrivals.note(set(&[1]), start);
        arrivals.note(set(&[1, 2]), start);
        assert!(arrivals.note(set(&[1]), start).is_empty());
        // Back again later: it arrives again.
        assert_eq!(arrivals.note(set(&[1, 2]), start), set(&[2]));
    }
}
