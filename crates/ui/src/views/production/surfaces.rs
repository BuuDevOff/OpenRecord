//! Which on-demand surfaces of the Production tab are open.
//!
//! The right rail holds one dock below the channels: the chat drawer or
//! the performance panel, never both, so a surface never covers the
//! program preview. The mixer body collapses on its own.

/// A surface that opens in the right rail's dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Drawer {
    /// Messages from the user's channels.
    Chat,
    /// Detailed resource figures.
    Performance,
}

/// The open on-demand surfaces. By default no drawer is open and the
/// mixer is expanded.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Surfaces {
    drawer: Option<Drawer>,
    mixer_collapsed: bool,
}

impl Surfaces {
    /// The open drawer, if any.
    pub fn drawer(self) -> Option<Drawer> {
        self.drawer
    }

    /// Whether `drawer` is open.
    pub fn is_open(self, drawer: Drawer) -> bool {
        self.drawer == Some(drawer)
    }

    /// Whether the mixer shows only its header.
    pub fn mixer_collapsed(self) -> bool {
        self.mixer_collapsed
    }

    /// Open `drawer`, replacing the other one, or close it if it is open.
    pub fn toggle(&mut self, drawer: Drawer) {
        self.drawer = if self.is_open(drawer) {
            None
        } else {
            Some(drawer)
        };
    }

    /// Close the open drawer. Returns whether one was open.
    pub fn close(&mut self) -> bool {
        self.drawer.take().is_some()
    }

    /// Collapse the mixer, or expand it.
    pub fn toggle_mixer(&mut self) {
        self.mixer_collapsed = !self.mixer_collapsed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_open_by_default() {
        let surfaces = Surfaces::default();
        assert_eq!(surfaces.drawer(), None);
        assert!(!surfaces.mixer_collapsed());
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
    fn close_reports_whether_something_closed() {
        let mut surfaces = Surfaces::default();
        assert!(!surfaces.close());
        surfaces.toggle(Drawer::Performance);
        assert!(surfaces.close());
        assert_eq!(surfaces.drawer(), None);
        assert!(!surfaces.close());
    }

    #[test]
    fn the_mixer_is_independent_of_the_drawer() {
        let mut surfaces = Surfaces::default();
        surfaces.toggle(Drawer::Chat);
        surfaces.toggle_mixer();
        assert!(surfaces.mixer_collapsed());
        assert!(surfaces.is_open(Drawer::Chat));
        assert!(surfaces.close());
        assert!(surfaces.mixer_collapsed());
        surfaces.toggle_mixer();
        assert!(!surfaces.mixer_collapsed());
    }
}
