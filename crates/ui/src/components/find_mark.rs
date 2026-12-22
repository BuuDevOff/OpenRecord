//! The mark Settings search leaves on what it found: a violet wash and
//! edge behind a section title or a setting's label, and the anchor the
//! page scrolls to.
//!
//! The pages build their headers and labels through shared helpers
//! ([`section_header`](super::section_header) and the rows of each page),
//! which know nothing of the search. So the view that draws a page names
//! the text it looks for while it builds the page ([`marking`]), and the
//! helpers ask [`mark`] whether their text is that one. The target lives
//! on this thread only for the time of that build, so a view drawn later,
//! or another window, never sees it. The first element with the text is
//! marked, once.

use std::cell::RefCell;

use gpui::{div, prelude::*, Div, Hsla, ScrollAnchor, SharedString};

use crate::tokens::{px, radius, spacing};

/// How far the mark reaches past the marked element, left and right.
const REACH_X: f32 = spacing::S;
/// How far the mark reaches past the marked element, above and below.
const REACH_Y: f32 = spacing::XS;

/// What a page build should mark.
#[derive(Clone)]
pub struct FindTarget {
    /// The text of the title or label to mark, as the page draws it.
    pub text: SharedString,
    /// The anchor the scroller of the page moves to.
    pub anchor: ScrollAnchor,
    /// The wash behind the marked element.
    pub wash: Hsla,
    /// The edge around it.
    pub edge: Hsla,
}

/// The target of the build running on this thread, and whether it was
/// marked yet.
struct Slot {
    target: FindTarget,
    marked: bool,
}

thread_local! {
    static TARGET: RefCell<Option<Slot>> = const { RefCell::new(None) };
}

/// Puts back the target that was set before [`marking`], even if the
/// build panics.
struct Restore(Option<Slot>);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = self.0.take();
        TARGET.with(|cell| *cell.borrow_mut() = previous);
    }
}

/// Run `build` with `target` to mark, and say whether something was
/// marked. `None` marks nothing.
pub fn marking<R>(target: Option<FindTarget>, build: impl FnOnce() -> R) -> (R, bool) {
    let previous = TARGET.with(|cell| {
        cell.replace(target.map(|target| Slot {
            target,
            marked: false,
        }))
    });
    let restore = Restore(previous);
    let result = build();
    let marked = TARGET.with(|cell| cell.borrow().as_ref().is_some_and(|slot| slot.marked));
    drop(restore);
    (result, marked)
}

/// `element`, whose visible text is `text`, marked if it is what the
/// running build looks for and nothing was marked before it.
pub fn mark(text: &str, element: Div) -> Div {
    let found = TARGET.with(|cell| {
        let mut slot = cell.borrow_mut();
        match slot.as_mut() {
            Some(slot) if !slot.marked && slot.target.text.as_ref() == text => {
                slot.marked = true;
                Some(slot.target.clone())
            }
            _ => None,
        }
    });
    match found {
        Some(target) => marked(element, target),
        None => element,
    }
}

/// `element` over the wash, inside the edge. The wash is drawn first, so
/// the text stays on top of it, and is the anchor scrolled to, so the
/// edge above the element stays in view.
fn marked(element: Div, target: FindTarget) -> Div {
    let wash = div().id("find-mark");
    // Headless tests find the mark by this tag.
    #[cfg(test)]
    let wash = wash.debug_selector(|| "find-mark".to_owned());
    let wash = wash
        .absolute()
        .top(px(-REACH_Y))
        .bottom(px(-REACH_Y))
        .left(px(-REACH_X))
        .right(px(-REACH_X))
        .rounded(px(radius::MD))
        .bg(target.wash)
        .border_1()
        .border_color(target.edge)
        .anchor_scroll(Some(target.anchor));
    div().relative().child(wash).child(element)
}

#[cfg(test)]
mod tests {
    use gpui::ScrollHandle;

    use super::*;

    fn target(text: &'static str) -> FindTarget {
        FindTarget {
            text: text.into(),
            anchor: ScrollAnchor::for_handle(ScrollHandle::new()),
            wash: gpui::transparent_black(),
            edge: gpui::transparent_black(),
        }
    }

    fn was_marked(text: &str) -> bool {
        TARGET.with(|cell| {
            let before = cell.borrow().as_ref().map(|slot| slot.marked);
            let _ = mark(text, div());
            let after = cell.borrow().as_ref().map(|slot| slot.marked);
            before == Some(false) && after == Some(true)
        })
    }

    #[test]
    fn only_the_first_element_with_the_text_is_marked() {
        let ((), marked) = marking(Some(target("Glass")), || {
            assert!(!was_marked("Theme"));
            assert!(!was_marked("glass"));
            assert!(was_marked("Glass"));
            // The second one is left alone.
            assert!(!was_marked("Glass"));
        });
        assert!(marked);
    }

    #[test]
    fn nothing_is_marked_outside_a_build_or_without_a_target() {
        assert!(!was_marked("Glass"));
        let ((), marked) = marking(None, || assert!(!was_marked("Glass")));
        assert!(!marked);
        let ((), marked) = marking(Some(target("Glass")), || {});
        assert!(!marked);
        // The build is over: its target is gone.
        assert!(TARGET.with(|cell| cell.borrow().is_none()));
    }

    #[test]
    fn a_nested_build_puts_the_outer_target_back() {
        let ((), outer) = marking(Some(target("Glass")), || {
            let ((), inner) = marking(Some(target("Theme")), || {
                assert!(was_marked("Theme"));
            });
            assert!(inner);
            assert!(was_marked("Glass"));
        });
        assert!(outer);
    }

    #[test]
    fn a_panicking_build_leaves_no_target_behind() {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            marking(Some(target("Glass")), || panic!("the build failed"));
        }));
        assert!(result.is_err());
        assert!(TARGET.with(|cell| cell.borrow().is_none()));
    }
}
