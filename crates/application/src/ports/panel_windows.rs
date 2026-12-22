//! The Production panels that can leave the main window for one of their
//! own, and where each of those windows was (`TASK.md` 11.5e and 10.4,
//! ADR-0315).
//!
//! Plain data, kept beside the layout by the
//! [`WorkspaceStore`](super::workspace::WorkspaceStore). A panel is in the
//! list once it left the main window; it stays there after it came back,
//! so that it opens where it was the next time.

use super::preferences::WindowPlacement;

/// A panel of the Production tab that can have its own window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PanelKind {
    /// The scenes and sources rail.
    Scenes,
    /// The channels.
    Channels,
    /// The audio mixer.
    Mixer,
    /// The chat.
    Chat,
    /// The Performance panel.
    Performance,
    /// The recordings library.
    Recordings,
}

impl PanelKind {
    /// Every panel, in the order windows open again at the next start.
    pub const ALL: [Self; 6] = [
        Self::Scenes,
        Self::Channels,
        Self::Mixer,
        Self::Chat,
        Self::Performance,
        Self::Recordings,
    ];

    /// The panel's stable name in saved files.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Scenes => "scenes",
            Self::Channels => "channels",
            Self::Mixer => "mixer",
            Self::Chat => "chat",
            Self::Performance => "performance",
            Self::Recordings => "recordings",
        }
    }

    /// The panel [`PanelKind::id`] names `id`.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.id() == id)
    }
}

/// Where the window of a panel is, or was before the panel came back.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PanelWindow {
    /// The panel.
    pub panel: PanelKind,
    /// Whether the panel is out of the main window now: it then opens in
    /// its own window again at the next start.
    pub open: bool,
    /// The window's bounds, whether it is maximized and its display.
    pub placement: WindowPlacement,
}

/// The windows of the panels, at most one per panel, in the order of
/// [`PanelKind::ALL`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct PanelWindows(Vec<PanelWindow>);

impl PanelWindows {
    /// `windows`, one per panel, each with a
    /// [valid](WindowPlacement::is_valid) placement; `None` otherwise.
    #[must_use]
    pub fn new(mut windows: Vec<PanelWindow>) -> Option<Self> {
        windows.sort_by_key(|window| window.panel);
        let twice = windows
            .windows(2)
            .any(|pair| pair[0].panel == pair[1].panel);
        let valid = windows.iter().all(|window| window.placement.is_valid());
        (!twice && valid).then_some(Self(windows))
    }

    /// The windows, in the order of [`PanelKind::ALL`].
    #[must_use]
    pub fn all(&self) -> &[PanelWindow] {
        &self.0
    }

    /// The window of `panel`, if it ever had one.
    #[must_use]
    pub fn of(&self, panel: PanelKind) -> Option<&PanelWindow> {
        self.0.iter().find(|window| window.panel == panel)
    }

    /// `panel` is in a window at `placement`. Returns whether that is a
    /// change; an invalid placement changes nothing.
    pub fn place(&mut self, panel: PanelKind, placement: WindowPlacement) -> bool {
        if !placement.is_valid() {
            return false;
        }
        let window = PanelWindow {
            panel,
            open: true,
            placement,
        };
        match self.0.binary_search_by_key(&panel, |window| window.panel) {
            Ok(at) if self.0[at] == window => return false,
            Ok(at) => self.0[at] = window,
            Err(at) => self.0.insert(at, window),
        }
        true
    }

    /// `panel` is back in the main window; its place is remembered.
    /// Returns whether it was out.
    pub fn close(&mut self, panel: PanelKind) -> bool {
        self.0
            .iter_mut()
            .find(|window| window.panel == panel)
            .is_some_and(|window| std::mem::replace(&mut window.open, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(x: i32) -> WindowPlacement {
        WindowPlacement {
            x,
            y: 20,
            width: 360,
            height: 640,
            maximized: false,
            display: Some("1111-2222".to_owned()),
        }
    }

    #[test]
    fn every_panel_is_found_by_its_own_name() {
        for panel in PanelKind::ALL {
            assert_eq!(PanelKind::from_id(panel.id()), Some(panel));
        }
        assert_eq!(PanelKind::from_id("preview"), None);
    }

    #[test]
    fn a_panel_that_came_back_keeps_its_place() {
        let mut windows = PanelWindows::default();
        assert!(windows.place(PanelKind::Mixer, placement(1)));
        assert!(windows.place(PanelKind::Chat, placement(2)));
        assert!(windows.place(PanelKind::Scenes, placement(3)));
        assert!(!windows.place(PanelKind::Chat, placement(2)), "no change");
        let order: Vec<_> = windows.all().iter().map(|window| window.panel).collect();
        assert_eq!(
            order,
            [PanelKind::Scenes, PanelKind::Mixer, PanelKind::Chat]
        );

        assert!(windows.close(PanelKind::Chat));
        assert!(!windows.close(PanelKind::Chat), "already back");
        assert!(!windows.close(PanelKind::Channels), "never out");
        let chat = windows.of(PanelKind::Chat).expect("remembered");
        assert!(!chat.open);
        assert_eq!(chat.placement, placement(2));
        // Out again at the same place is a change: it is open.
        assert!(windows.place(PanelKind::Chat, placement(2)));
        assert_eq!(
            PanelWindows::new(windows.all().to_vec()),
            Some(windows.clone())
        );
    }

    #[test]
    fn a_panel_listed_twice_or_an_invalid_place_is_refused() {
        let window = |panel, x| PanelWindow {
            panel,
            open: true,
            placement: placement(x),
        };
        assert!(PanelWindows::new(vec![
            window(PanelKind::Chat, 1),
            window(PanelKind::Mixer, 2),
            window(PanelKind::Chat, 3),
        ])
        .is_none());
        let empty = WindowPlacement {
            width: 0,
            ..placement(1)
        };
        assert!(PanelWindows::new(vec![PanelWindow {
            placement: empty.clone(),
            ..window(PanelKind::Chat, 1)
        }])
        .is_none());
        let mut windows = PanelWindows::default();
        assert!(!windows.place(PanelKind::Chat, empty));
        assert_eq!(windows, PanelWindows::default());
    }
}
