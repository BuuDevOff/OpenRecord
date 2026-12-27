//! Motion: short transitions that show what changed (owner request,
//! 2026-12-13). Each one plays once, when its element first appears, its
//! key changes or the window changes size mode, and none loops, so an idle
//! window draws nothing. GPUI, and [`ResizeSettle`] likewise, draws the end
//! state straight away when the system asks for reduced motion.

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
/// How far the page picked in a list glides, in logical pixels.
const GLIDE: f32 = 14.0;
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

/// `element` fading in as it glides into place from below, or
/// `from_above`, as [`enter`] does over a longer way: the page picked in a
/// list comes from the side it is on.
pub fn enter_from<E: IntoElement + Styled + 'static>(
    element: E,
    key: impl Into<ElementId>,
    from_above: bool,
) -> impl IntoElement {
    let way = if from_above { -GLIDE } else { GLIDE };
    element.with_animation(key, entrance(ENTER), move |element, at| {
        element.relative().opacity(at).top(px((1.0 - at) * way))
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

/// The window settling into a new size: a maximize, a restore, full screen.
pub const SETTLE: Duration = Duration::from_millis(240);
/// The share of the window the content starts from as it settles.
const SETTLE_FROM_SCALE: f32 = 0.96;
/// The opacity the content starts from as it settles.
const SETTLE_FROM_OPACITY: f32 = 0.7;

/// The content's scale and opacity `elapsed` into settling into a new
/// window size; `None` once settled.
pub fn settle_look(elapsed: Duration) -> Option<(f32, f32)> {
    if elapsed >= SETTLE {
        return None;
    }
    let at = ease_out_quint()(elapsed.as_secs_f32() / SETTLE.as_secs_f32());
    Some((
        SETTLE_FROM_SCALE + (1.0 - SETTLE_FROM_SCALE) * at,
        SETTLE_FROM_OPACITY + (1.0 - SETTLE_FROM_OPACITY) * at,
    ))
}

/// The window content settling, scaled up into place, each time the window
/// is maximized, restored, or enters or leaves full screen, whether by its
/// button or by a double-click on the title bar. The app draws it where the
/// compositor does not animate the change itself: on Windows that animation
/// is off while the backdrop is blurred, as the compositor drops the blur
/// while it animates (ADR-0032).
/// GPUI has no scale transform for a tree of elements, so the content is
/// inset by the share it lacks; the tree stays the same, so no element state
/// is lost.
#[derive(Debug, Default)]
pub struct ResizeSettle {
    /// Whether the window was maximized or full screen when last drawn.
    large: Option<bool>,
    /// When the window last changed between those.
    since: Option<Instant>,
}

impl ResizeSettle {
    /// Note whether the window is `large` (maximized or full screen), drawn
    /// at `now`, and return the content's scale and opacity while it
    /// settles; `None` when settled. The first call only notes the window's
    /// state, and a change made while `hold` is set does not settle: under
    /// reduced motion, or while the compositor animates the change itself.
    pub fn note(&mut self, large: bool, now: Instant, hold: bool) -> Option<(f32, f32)> {
        if self.large.is_some_and(|was| was != large) && !hold {
            self.since = Some(now);
        }
        self.large = Some(large);
        let look = self
            .since
            .and_then(|since| settle_look(now.saturating_duration_since(since)));
        if look.is_none() {
            self.since = None;
        }
        look
    }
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
    fn the_content_settles_from_smaller_and_fainter_to_full() {
        assert_eq!(
            settle_look(Duration::ZERO),
            Some((SETTLE_FROM_SCALE, SETTLE_FROM_OPACITY))
        );
        let mut last = (0.0, 0.0);
        for step in 0..12 {
            let (scale, opacity) = settle_look(SETTLE / 12 * step).expect("still settling");
            assert!(scale >= last.0 && opacity >= last.1, "step {step}");
            assert!(scale <= 1.0 && opacity <= 1.0, "step {step}");
            last = (scale, opacity);
        }
        assert_eq!(settle_look(SETTLE), None);
    }

    #[test]
    fn the_window_settles_when_its_size_mode_changes() {
        let mut settle = ResizeSettle::default();
        let start = Instant::now();
        // The first frame only notes the window's state.
        assert_eq!(settle.note(false, start, false), None);
        assert_eq!(settle.note(false, start, false), None);
        // Maximized: the content settles, then stays settled.
        assert!(settle.note(true, start, false).is_some());
        assert!(settle.note(true, start + SETTLE / 2, false).is_some());
        assert_eq!(settle.note(true, start + SETTLE, false), None);
        assert_eq!(settle.note(true, start + SETTLE * 2, false), None);
        // Restored: it settles again.
        assert!(settle.note(false, start + SETTLE * 3, false).is_some());
    }

    #[test]
    fn nothing_settles_while_held() {
        let mut settle = ResizeSettle::default();
        let start = Instant::now();
        settle.note(false, start, true);
        assert_eq!(settle.note(true, start, true), None);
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
