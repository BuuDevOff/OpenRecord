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
//!
//! A drawer can also leave for a window of its own (`panels`, ADR-0315):
//! it is then open, but neither in the dock nor pinned, and leaves the
//! dock to the others until it comes back.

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
    /// The drawers in windows of their own.
    away: Away,
}

/// Which drawers are in windows of their own.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Away {
    chat: bool,
    performance: bool,
    library: bool,
}

impl Away {
    fn of(&mut self, drawer: Drawer) -> &mut bool {
        match drawer {
            Drawer::Chat => &mut self.chat,
            Drawer::Performance => &mut self.performance,
            Drawer::Library => &mut self.library,
        }
    }
}

impl Surfaces {
    /// The drawer in the dock, if any; a pinned chat is not in the dock.
    pub fn drawer(self) -> Option<Drawer> {
        self.drawer
    }

    /// Whether `drawer` is shown: in the dock, in a window of its own or,
    /// for the chat, pinned.
    pub fn is_open(mut self, drawer: Drawer) -> bool {
        self.drawer == Some(drawer)
            || (drawer == Drawer::Chat && self.chat_pinned)
            || *self.away.of(drawer)
    }

    /// `drawer` goes to a window of its own: the dock and the pin are free.
    pub fn leave(&mut self, drawer: Drawer) {
        if self.drawer == Some(drawer) {
            self.drawer = None;
        }
        if drawer == Drawer::Chat {
            self.chat_pinned = false;
        }
        *self.away.of(drawer) = true;
    }

    /// `drawer` is back from its window: in the dock, in place of what was
    /// there, or for a `pinned` chat above it.
    pub fn come_back(&mut self, drawer: Drawer, pinned: bool) {
        *self.away.of(drawer) = false;
        if pinned && drawer == Drawer::Chat {
            self.chat_pinned = true;
        } else {
            self.drawer = Some(drawer);
        }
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
    fn a_drawer_in_its_own_window_is_open_and_leaves_the_dock_free() {
        let mut surfaces = Surfaces::default();
        surfaces.toggle(Drawer::Performance);
        surfaces.leave(Drawer::Performance);
        assert!(surfaces.is_open(Drawer::Performance));
        assert_eq!(surfaces.drawer(), None);
        surfaces.toggle(Drawer::Library);
        assert!(surfaces.is_open(Drawer::Performance), "not replaced");
        assert!(surfaces.close(), "the library");
        assert!(surfaces.is_open(Drawer::Performance), "Escape leaves it");
        surfaces.toggle(Drawer::Library);
        surfaces.come_back(Drawer::Performance, false);
        assert_eq!(surfaces.drawer(), Some(Drawer::Performance));
        assert!(!surfaces.is_open(Drawer::Library));
    }

    #[test]
    fn a_pinned_chat_comes_back_pinned_beside_the_open_drawer() {
        let mut surfaces = Surfaces::default();
        surfaces.set_chat_pinned(true);
        surfaces.toggle(Drawer::Library);
        surfaces.leave(Drawer::Chat);
        assert!(surfaces.is_open(Drawer::Chat) && !surfaces.is_chat_pinned());
        surfaces.come_back(Drawer::Chat, true);
        assert!(surfaces.is_chat_pinned());
        assert_eq!(surfaces.drawer(), Some(Drawer::Library), "the dock is kept");
        surfaces.toggle(Drawer::Chat);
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
