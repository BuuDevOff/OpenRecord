//! Parts of a view that are drawn again only when that view changes.
//!
//! GPUI draws a view again when one of its descendants changes. The
//! preview shows a new picture thirty times a second, and the Production
//! tab and the shell are its ancestors: what they draw themselves, such as
//! the transport bar, was laid out and painted again for each picture. A
//! [`Kept`] part is a view of its own beside the preview. It is embedded
//! from its cache and drawn again when its owner is notified, which a
//! descendant's change is not, when one of the entities it was told of is,
//! when the language or the shortcuts change, or when something inside it
//! does.
//!
//! Its root must fill the size it is embedded at. GPUI draws the cached
//! views inside a part again with it, so a part holds none that is costly
//! to draw: the mixer's strips and the library stay outside.

use gpui::{prelude::*, AnyElement, Context, Entity, Render, WeakEntity, Window};

use super::production::hotkeys::observe_shortcuts;
use crate::locale::Locale;

/// What a part draws, read from its owner.
type Draw<V> = fn(&mut V, &mut Window, &mut Context<'_, V>) -> AnyElement;

/// A part of `V`, drawn by it.
pub(crate) struct Kept<V: 'static> {
    owner: WeakEntity<V>,
    draw: Draw<V>,
    /// How often the part was drawn.
    #[cfg(test)]
    pub(crate) draws: usize,
}

impl<V: 'static> Kept<V> {
    /// The part of the view of `cx` that `draw` draws.
    pub(crate) fn new(draw: Draw<V>, cx: &mut Context<'_, V>) -> Entity<Self> {
        let owner = cx.entity();
        cx.new(|cx| {
            cx.observe(&owner, |_, _, cx| cx.notify()).detach();
            cx.observe_global::<Locale>(|_, cx| cx.notify()).detach();
            observe_shortcuts(cx).detach();
            Self {
                owner: owner.downgrade(),
                draw,
                #[cfg(test)]
                draws: 0,
            }
        })
    }
}

/// Draw `part` again when `read` changes too: an entity it reads that is
/// not a view inside it.
pub(crate) fn follows<V: 'static, E: 'static>(
    part: &Entity<Kept<V>>,
    read: &Entity<E>,
    cx: &mut Context<'_, V>,
) {
    part.update(cx, |_, cx| {
        cx.observe(read, |_, _, cx| cx.notify()).detach();
    });
}

impl<V: 'static> Render for Kept<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::KeptPart);
        #[cfg(test)]
        {
            self.draws += 1;
        }
        let draw = self.draw;
        self.owner
            .update(cx, |owner, cx| draw(owner, window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}
