//! What views do differently while a screen reader listens.
//!
//! GPUI 0.3.0 builds the accessibility tree while it prepaints. A view
//! embedded with `Entity::cached` reuses its last prepaint when nothing
//! in it changed, and a reused prepaint adds no nodes to the tree: the
//! whole view, its buttons and lists, drops out of what a screen reader
//! is told until the view draws itself again. So while a screen reader
//! is attached, such a view is drawn afresh every frame, in a box laid
//! out from the same style; without one, it keeps its cache.

use gpui::{div, prelude::*, AnyElement, Entity, Render, StyleRefinement};

/// `view` laid out from `style`: from its cache, unless `read`, a screen
/// reader is attached (`Window::is_a11y_active`).
pub(crate) fn cached<V: Render>(view: Entity<V>, style: StyleRefinement, read: bool) -> AnyElement {
    if read {
        let mut boxed = div();
        *boxed.style() = style;
        boxed.child(view).into_any_element()
    } else {
        view.cached(style).into_any_element()
    }
}
