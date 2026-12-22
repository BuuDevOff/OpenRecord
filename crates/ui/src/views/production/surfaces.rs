//! Which on-demand surfaces of the Production tab are open.
//!
//! The right rail holds one dock below the channels: the chat drawer, the
//! performance panel or the recordings library, one at a time, so a
//! surface never covers the program preview. The mixer folds on its own,
//! as part of the workspace layout (`workspace`, ADR-0041).
//!
//! The chat can be pinned (ADR-0232): it then stays in the rail, above
//! the dock, while another drawer opens and closes below it, and Escape
//! leaves it open. Hiding it (its button, its shortcut) unpins it. The
//! pin lasts for the session.

/// A surface that opens in the right rail's dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Drawer {
    /// Messages from the user's channels.
    Chat,
    /// Detailed resource figures.
    Performance,
    /// The recordings of the recordings folder (`TASK.md` 8.7).
    Library,
}

/// The open on-demand surfaces. By default no drawer is open and the
/// chat is not pinned.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Surfaces {
    /// The drawer in the dock. Never the chat while it is pinned.
    drawer: Option<Drawer>,
    /// Whether the chat stays in the rail above the dock.
    chat_pinned: bool,
}

impl Surfaces {
    /// The drawer in the dock, if any; a pinned chat is not in the dock.
    pub fn drawer(self) -> Option<Drawer> {
        self.drawer
    }

    /// Whether `drawer` is shown, in the dock or, for the chat, pinned.
    pub fn is_open(self, drawer: Drawer) -> bool {
        self.drawer == Some(drawer) || (drawer == Drawer::Chat && self.chat_pinned)
    }

    /// Whether the chat is pinned above the dock.
    pub fn is_chat_pinned(self) -> bool {
        self.chat_pinned
    }

    /// Open `drawer`, replacing the one in the dock, or close it if it is
    /// open. Closing the chat unpins it.
    pub fn toggle(&mut self, drawer: Drawer) {
        if self.is_open(drawer) {
            if drawer == Drawer::Chat {
                self.chat_pinned = false;
            }
            if self.drawer == Some(drawer) {
                self.drawer = None;
            }
        } else {
            self.drawer = Some(drawer);
        }
    }

    /// Pin the chat, or unpin it. Pinning shows it and frees the dock;
    /// unpinning puts it back in the dock when the dock is free, and
    /// hides it when another drawer is there.
    pub fn set_chat_pinned(&mut self, pinned: bool) {
        if pinned == self.chat_pinned {
            return;
        }
        self.chat_pinned = pinned;
        if pinned {
            if self.drawer == Some(Drawer::Chat) {
                self.drawer = None;
            }
        } else if self.drawer.is_none() {
            self.drawer = Some(Drawer::Chat);
        }
    }

    /// Close the drawer in the dock; a pinned chat stays. Returns whether
    /// one was open.
    pub fn close(&mut self) -> bool {
        self.drawer.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_open_by_default() {
        let surfaces = Surfaces::default();
        assert_eq!(surfaces.drawer(), None);
    }

    #[test]
    fn toggling_opens_then_closes() {
        let mut surfaces = Surfaces::default();
        surfaces.toggle(Drawer::Chat);
        assert!(surfaces.is_open(Drawer::Chat));
        assert!(!surfaces.is_open(Drawer::Performance));
        surfaces.toggle(Drawer::Chat);
        assert_eq!(surfaces.drawer(), None);
    }

    #[test]
    fn opening_one_drawer_replaces_the_other() {
        let mut surfaces = Surfaces::default();
        surfaces.toggle(Drawer::Chat);
        surfaces.toggle(Drawer::Performance);
        assert_eq!(surfaces.drawer(), Some(Drawer::Performance));
        surfaces.toggle(Drawer::Chat);
        assert_eq!(surfaces.drawer(), Some(Drawer::Chat));
    }

    #[test]
    fn a_pinned_chat_stays_while_other_drawers_come_and_go() {
        let mut surfaces = Surfaces::default();
        surfaces.toggle(Drawer::Chat);
        surfaces.set_chat_pinned(true);
        assert!(surfaces.is_chat_pinned());
        assert!(surfaces.is_open(Drawer::Chat));
        assert_eq!(surfaces.drawer(), None, "the dock is free");
        surfaces.toggle(Drawer::Performance);
        assert!(surfaces.is_open(Drawer::Chat) && surfaces.is_open(Drawer::Performance));
        // Escape closes the dock, not the pinned chat.
        assert!(surfaces.close());
        assert!(surfaces.is_open(Drawer::Chat));
        assert!(!surfaces.close());
        assert!(surfaces.is_open(Drawer::Chat));
    }

    #[test]
    fn hiding_the_chat_unpins_it() {
        let mut surfaces = Surfaces::default();
        surfaces.set_chat_pinned(true);
        surfaces.toggle(Drawer::Library);
        surfaces.toggle(Drawer::Chat);
        assert!(!surfaces.is_open(Drawer::Chat));
        assert!(!surfaces.is_chat_pinned());
        assert_eq!(surfaces.drawer(), Some(Drawer::Library), "the dock is kept");
        // Shown again, it is in the dock, unpinned.
        surfaces.toggle(Drawer::Chat);
        assert_eq!(surfaces.drawer(), Some(Drawer::Chat));
        assert!(!surfaces.is_chat_pinned());
    }

    #[test]
    fn unpinning_returns_the_chat_to_a_free_dock_only() {
        let mut surfaces = Surfaces::default();
        surfaces.set_chat_pinned(true);
        surfaces.set_chat_pinned(false);
        assert_eq!(surfaces.drawer(), Some(Drawer::Chat));
        surfaces.set_chat_pinned(true);
        surfaces.toggle(Drawer::Performance);
        surfaces.set_chat_pinned(false);
        assert_eq!(surfaces.drawer(), Some(Drawer::Performance));
        assert!(!surfaces.is_open(Drawer::Chat));
    }

    #[test]
    fn close_reports_whether_something_closed() {
        let mut surfaces = Surfaces::default();
        assert!(!surfaces.close());
        surfaces.toggle(Drawer::Performance);
        assert!(surfaces.close());
        assert_eq!(surfaces.drawer(), None);
        assert!(!surfaces.close());
    }
}
