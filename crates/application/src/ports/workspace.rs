//! The Production workspace's layout and the layouts the user saved
//! (ADR-0041, `TASK.md` 11.5 and 11.8).
//!
//! The types are plain data: sizes are the sizes the user asked for, in
//! logical pixels. The view fits them to the window when it draws
//! (`crates/ui`, `views/production/workspace`), so a narrow window never
//! changes what is saved. An adapter refuses to store or return a state
//! that [`WorkspaceState::is_valid`] rejects.

use super::panel_windows::PanelWindows;
use crate::errors::ApplicationError;

/// The most layouts the user can save.
pub const MAX_SAVED_LAYOUTS: usize = 8;
/// The longest name of a saved layout, in characters.
pub const MAX_LAYOUT_NAME: usize = 64;

/// Narrowest a side rail may be asked to be.
pub const RAIL_MIN: u16 = 200;
/// Widest a side rail may be asked to be.
pub const RAIL_MAX: u16 = 360;
/// Lowest the mixer may be asked to be.
pub const MIXER_MIN: u16 = 120;
/// Highest the mixer may be asked to be. The view also keeps it under half
/// the height it shares with the preview.
pub const MIXER_MAX: u16 = 2_160;

/// Where the audio mixer sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MixerDock {
    /// Under the preview.
    #[default]
    Bottom,
    /// At the foot of the right rail.
    Right,
}

/// The panels the user folded away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CollapsedPanels {
    /// The scenes and sources rail on the left is hidden.
    pub left_rail: bool,
    /// The channels rail on the right is hidden.
    pub right_rail: bool,
    /// The mixer is folded to its header.
    pub mixer: bool,
}

/// How the Production workspace is arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkspaceLayout {
    /// Width asked for the left rail, within [`RAIL_MIN`]..=[`RAIL_MAX`].
    pub left_rail: u16,
    /// Width asked for the right rail, within [`RAIL_MIN`]..=[`RAIL_MAX`].
    pub right_rail: u16,
    /// Height asked for the mixer, within [`MIXER_MIN`]..=[`MIXER_MAX`],
    /// in either dock.
    pub mixer: u16,
    /// The panels folded away.
    pub collapsed: CollapsedPanels,
    /// Where the mixer sits.
    pub mixer_dock: MixerDock,
    /// Only the preview and the transport bar are shown.
    pub preview_only: bool,
}

impl WorkspaceLayout {
    /// The layout Open Record starts with.
    pub const DEFAULT: Self = Self {
        left_rail: 232,
        right_rail: 296,
        mixer: 160,
        collapsed: CollapsedPanels {
            left_rail: false,
            right_rail: false,
            mixer: false,
        },
        mixer_dock: MixerDock::Bottom,
        preview_only: false,
    };

    /// Whether every size is within its limits.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        (RAIL_MIN..=RAIL_MAX).contains(&self.left_rail)
            && (RAIL_MIN..=RAIL_MAX).contains(&self.right_rail)
            && (MIXER_MIN..=MIXER_MAX).contains(&self.mixer)
    }
}

impl Default for WorkspaceLayout {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A layout Open Record offers by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutPreset {
    /// The name shown.
    pub name: &'static str,
    /// The layout.
    pub layout: WorkspaceLayout,
}

/// The layouts Open Record offers (Settings > Appearance). The first is
/// [`WorkspaceLayout::DEFAULT`], so applying it resets the layout; the
/// others fold panels or raise the mixer and keep the default sizes for
/// the rest.
pub const LAYOUT_PRESETS: [LayoutPreset; 3] = [
    LayoutPreset {
        name: "Default",
        layout: WorkspaceLayout::DEFAULT,
    },
    LayoutPreset {
        name: "Focus on the preview",
        layout: WorkspaceLayout {
            collapsed: CollapsedPanels {
                left_rail: true,
                right_rail: true,
                mixer: true,
            },
            ..WorkspaceLayout::DEFAULT
        },
    },
    LayoutPreset {
        name: "Large mixer",
        layout: WorkspaceLayout {
            mixer: 320,
            ..WorkspaceLayout::DEFAULT
        },
    },
];

/// A layout the user saved under a name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SavedLayout {
    /// The name shown, 1 to [`MAX_LAYOUT_NAME`] characters, not blank.
    pub name: String,
    /// The layout.
    pub layout: WorkspaceLayout,
}

impl SavedLayout {
    /// Whether the name is shown whole and the layout is valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let length = self.name.chars().count();
        (1..=MAX_LAYOUT_NAME).contains(&length)
            && !self.name.trim().is_empty()
            && !self.name.chars().any(char::is_control)
            && self.layout.is_valid()
    }
}

/// How much the interface moves on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Motion {
    /// Transitions and entrances play.
    #[default]
    Full,
    /// Changes show at once: switches, sliders and pages land in place
    /// without moving.
    Reduced,
}

/// Display settings kept with the workspace (`TASK.md` 11.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct DisplayPreferences {
    /// How much the interface moves.
    pub motion: Motion,
}

/// Everything the workspace remembers between sessions.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct WorkspaceState {
    /// The current layout.
    pub layout: WorkspaceLayout,
    /// The saved layouts, oldest first, at most [`MAX_SAVED_LAYOUTS`].
    pub saved: Vec<SavedLayout>,
    /// Display settings.
    pub display: DisplayPreferences,
}

impl WorkspaceState {
    /// Whether the layout and every saved layout are valid, and no more
    /// than [`MAX_SAVED_LAYOUTS`] are saved.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.layout.is_valid()
            && self.saved.len() <= MAX_SAVED_LAYOUTS
            && self.saved.iter().all(SavedLayout::is_valid)
    }
}

/// Where the workspace state is kept.
///
/// [`WorkspaceStore::load`] answers from memory: an adapter reads its file
/// once, when it is opened, so the view may call it on the UI thread.
/// [`WorkspaceStore::save`] may sync the disk: call it from a background
/// executor, never from the UI thread.
pub trait WorkspaceStore: Send + Sync {
    /// The state last saved, or the default state when none was saved or
    /// what was saved could not be read.
    fn load(&self) -> Result<WorkspaceState, ApplicationError>;

    /// Save `state`, replacing the saved one. Fails without changing
    /// anything when `state` is not valid.
    fn save(&self, state: &WorkspaceState) -> Result<(), ApplicationError>;

    /// The windows of the panels that left the main window (ADR-0315), as
    /// last saved: none by default. Answers from memory, like
    /// [`WorkspaceStore::load`]. A store that does not keep them reads as
    /// none.
    fn panel_windows(&self) -> Result<PanelWindows, ApplicationError> {
        Ok(PanelWindows::default())
    }

    /// Keep `windows`, replacing those saved; the state of
    /// [`WorkspaceStore::save`] stays as it was. Call it from a background
    /// executor too. Fails without changing anything when the store does
    /// not keep them.
    fn save_panel_windows(&self, windows: &PanelWindows) -> Result<(), ApplicationError> {
        let _ = windows;
        Err(ApplicationError::NotImplemented(
            "this workspace store does not keep the panels' windows",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(name: &str) -> SavedLayout {
        SavedLayout {
            name: name.to_owned(),
            layout: WorkspaceLayout::DEFAULT,
        }
    }

    #[test]
    fn the_default_state_is_valid() {
        assert!(WorkspaceState::default().is_valid());
        assert_eq!(WorkspaceLayout::default(), WorkspaceLayout::DEFAULT);
        let layout = WorkspaceLayout::default();
        assert_eq!(layout.mixer_dock, MixerDock::Bottom);
        assert_eq!(layout.collapsed, CollapsedPanels::default());
        assert!(!layout.preview_only);
        assert_eq!(WorkspaceState::default().display.motion, Motion::Full);
    }

    #[test]
    fn sizes_outside_their_limits_are_invalid() {
        let valid = WorkspaceLayout::DEFAULT;
        for invalid in [
            WorkspaceLayout {
                left_rail: RAIL_MIN - 1,
                ..valid
            },
            WorkspaceLayout {
                right_rail: RAIL_MAX + 1,
                ..valid
            },
            WorkspaceLayout {
                mixer: MIXER_MIN - 1,
                ..valid
            },
            WorkspaceLayout {
                mixer: MIXER_MAX + 1,
                ..valid
            },
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
        }
        for edge in [
            WorkspaceLayout {
                left_rail: RAIL_MIN,
                right_rail: RAIL_MAX,
                mixer: MIXER_MIN,
                ..valid
            },
            WorkspaceLayout {
                mixer: MIXER_MAX,
                ..valid
            },
        ] {
            assert!(edge.is_valid(), "{edge:?}");
        }
    }

    #[test]
    fn a_saved_layout_needs_a_short_visible_name() {
        assert!(saved("Streaming").is_valid());
        assert!(saved(&"x".repeat(MAX_LAYOUT_NAME)).is_valid());
        for invalid in ["", "   ", "tab\there", &"x".repeat(MAX_LAYOUT_NAME + 1)] {
            assert!(!saved(invalid).is_valid(), "{invalid:?}");
        }
    }

    #[test]
    fn the_presets_are_valid_distinct_and_start_with_the_default() {
        assert_eq!(LAYOUT_PRESETS[0].layout, WorkspaceLayout::DEFAULT);
        for (index, preset) in LAYOUT_PRESETS.iter().enumerate() {
            assert!(preset.layout.is_valid(), "{preset:?}");
            assert!(!preset.layout.preview_only, "{preset:?}");
            for other in &LAYOUT_PRESETS[index + 1..] {
                assert_ne!(preset.name, other.name);
                assert_ne!(preset.layout, other.layout);
            }
        }
    }

    #[test]
    fn at_most_eight_layouts_are_saved() {
        let mut state = WorkspaceState {
            saved: (0..MAX_SAVED_LAYOUTS)
                .map(|n| saved(&format!("Layout {n}")))
                .collect(),
            ..WorkspaceState::default()
        };
        assert!(state.is_valid());
        state.saved.push(saved("One too many"));
        assert!(!state.is_valid());
    }
}
