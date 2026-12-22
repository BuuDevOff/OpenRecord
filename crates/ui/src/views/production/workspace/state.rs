//! What the workspace's controls do to the state it keeps (ADR-0041,
//! `TASK.md` 11.5): resize a pane, fold or unfold a panel, move the mixer,
//! save the layout, show a saved one, rename or delete it. Plain functions
//! over the port's types, no GPUI, so every rule is unit-tested.
//!
//! A change that would leave the state invalid is refused before anything
//! is changed: the store refuses to save an invalid state as a whole, so
//! one bad name kept in memory would stop every later save.

use openrecord_application::ports::workspace::{
    MixerDock, SavedLayout, WorkspaceLayout, WorkspaceState, MAX_LAYOUT_NAME, MAX_SAVED_LAYOUTS,
    MIXER_MAX, MIXER_MIN, RAIL_MAX, RAIL_MIN,
};

use super::Handle;
use crate::locale::{say, say_with, Key};

/// Why a name was refused for a saved layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::production) enum NameRefusal {
    /// Nothing but spaces.
    Blank,
    /// More than [`MAX_LAYOUT_NAME`] characters.
    TooLong,
    /// A tab, a line break or another control character.
    ControlCharacter,
    /// Another saved layout has it, whatever the case of its letters.
    Taken,
    /// The layout is no longer saved.
    Gone,
}

impl NameRefusal {
    /// The reason, as the field shows it.
    pub(in crate::views::production) fn message(self) -> &'static str {
        match self {
            Self::Blank => say(Key::PanelNameBlank),
            Self::TooLong => say(Key::PanelNameTooLong),
            Self::ControlCharacter => say(Key::PanelNameControl),
            Self::Taken => say(Key::PanelNameTaken),
            Self::Gone => say(Key::PanelNameGone),
        }
    }
}

/// `size` in whole pixels within `min..=max`.
pub(super) fn whole_pixels(size: f32, min: u16, max: u16) -> u16 {
    if !size.is_finite() {
        return min;
    }
    let rounded = size.round().clamp(f32::from(min), f32::from(max));
    // Within u16 limits after the clamp; the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = rounded as u16;
    whole
}

/// Ask for `size` for the pane `handle` sizes, in whole pixels within its
/// limits. Returns whether the layout changed.
pub(super) fn resize(layout: &mut WorkspaceLayout, handle: Handle, size: f32) -> bool {
    let (field, min, max) = match handle {
        Handle::Left => (&mut layout.left_rail, RAIL_MIN, RAIL_MAX),
        Handle::Right => (&mut layout.right_rail, RAIL_MIN, RAIL_MAX),
        Handle::Mixer => (&mut layout.mixer, MIXER_MIN, MIXER_MAX),
    };
    let size = whole_pixels(size, min, max);
    if *field == size {
        return false;
    }
    *field = size;
    true
}

/// Fold or unfold the left rail. Leaves preview only, so the change shows.
pub(super) fn toggle_left_rail(layout: &mut WorkspaceLayout) {
    layout.preview_only = false;
    layout.collapsed.left_rail = !layout.collapsed.left_rail;
}

/// Fold or unfold the right rail. Leaves preview only, so the change shows.
pub(super) fn toggle_right_rail(layout: &mut WorkspaceLayout) {
    layout.preview_only = false;
    layout.collapsed.right_rail = !layout.collapsed.right_rail;
}

/// Fold the mixer to its header, or open it.
pub(super) fn toggle_mixer(layout: &mut WorkspaceLayout) {
    layout.collapsed.mixer = !layout.collapsed.mixer;
}

/// Move the mixer to the other dock. Docked on the right it goes with the
/// right rail, which is shown.
pub(super) fn toggle_mixer_dock(layout: &mut WorkspaceLayout) {
    layout.mixer_dock = match layout.mixer_dock {
        MixerDock::Bottom => MixerDock::Right,
        MixerDock::Right => MixerDock::Bottom,
    };
    if layout.mixer_dock == MixerDock::Right {
        layout.collapsed.right_rail = false;
    }
}

/// Save the current layout, without preview only, under the first free
/// name "Layout N". With [`MAX_SAVED_LAYOUTS`] saved already, the oldest
/// one makes room.
pub(super) fn save_current(state: &mut WorkspaceState) {
    if state.saved.len() >= MAX_SAVED_LAYOUTS {
        state.saved.remove(0);
    }
    let name = next_layout_name(&state.saved);
    let layout = WorkspaceLayout {
        preview_only: false,
        ..state.layout
    };
    state.saved.push(SavedLayout { name, layout });
}

/// Show the saved layout at `index`. Returns whether the layout changed.
pub(super) fn apply_saved(state: &mut WorkspaceState, index: usize) -> bool {
    let Some(saved) = state.saved.get(index) else {
        return false;
    };
    let layout = saved.layout;
    let changed = state.layout != layout;
    state.layout = layout;
    changed
}

/// Name the saved layout at `index` `name`, without the spaces around it.
/// Returns whether the name changed; a refused name changes nothing.
pub(super) fn rename_saved(
    state: &mut WorkspaceState,
    index: usize,
    name: &str,
) -> Result<bool, NameRefusal> {
    let Some(current) = state.saved.get(index) else {
        return Err(NameRefusal::Gone);
    };
    let name = name.trim();
    if name.is_empty() {
        return Err(NameRefusal::Blank);
    }
    if name.chars().count() > MAX_LAYOUT_NAME {
        return Err(NameRefusal::TooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(NameRefusal::ControlCharacter);
    }
    if current.name == name {
        return Ok(false);
    }
    let taken = state
        .saved
        .iter()
        .enumerate()
        .any(|(at, other)| at != index && same_name(&other.name, name));
    if taken {
        return Err(NameRefusal::Taken);
    }
    let renamed = SavedLayout {
        name: name.to_owned(),
        layout: current.layout,
    };
    // The checks above are those of the port; this one keeps them in step.
    if !renamed.is_valid() {
        return Err(NameRefusal::Blank);
    }
    state.saved[index] = renamed;
    Ok(true)
}

/// Delete the saved layout at `index`. Returns it, or `None` when there
/// is none there. The current layout does not change.
pub(super) fn delete_saved(state: &mut WorkspaceState, index: usize) -> Option<SavedLayout> {
    (index < state.saved.len()).then(|| state.saved.remove(index))
}

/// Whether two names are the same to the user: the same letters, whatever
/// their case.
fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// "Layout N", in the language of the moment, with the smallest N no saved layout uses, whatever the case
/// of its letters. One of the first `saved.len() + 1` numbers is always
/// free.
pub(super) fn next_layout_name(saved: &[SavedLayout]) -> String {
    (1..=saved.len() + 1)
        .map(|n| say_with(Key::PanelLayoutNumber, &[("number", &n.to_string())]))
        .find(|name| saved.iter().all(|saved| !same_name(&saved.name, name)))
        .unwrap_or_else(|| say(Key::PanelLayout).to_owned())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::workspace::CollapsedPanels;

    use super::*;

    fn saved(name: &str) -> SavedLayout {
        SavedLayout {
            name: name.to_owned(),
            layout: WorkspaceLayout::DEFAULT,
        }
    }

    fn with_saved(names: &[&str]) -> WorkspaceState {
        WorkspaceState {
            saved: names.iter().map(|name| saved(name)).collect(),
            ..WorkspaceState::default()
        }
    }

    #[test]
    fn sizes_are_kept_in_whole_pixels_within_their_limits() {
        assert_eq!(whole_pixels(240.4, RAIL_MIN, RAIL_MAX), 240);
        assert_eq!(whole_pixels(240.6, RAIL_MIN, RAIL_MAX), 241);
        assert_eq!(whole_pixels(12.0, RAIL_MIN, RAIL_MAX), RAIL_MIN);
        assert_eq!(whole_pixels(9_000.0, MIXER_MIN, MIXER_MAX), MIXER_MAX);
        assert_eq!(whole_pixels(f32::NAN, MIXER_MIN, MIXER_MAX), MIXER_MIN);
        assert_eq!(whole_pixels(f32::INFINITY, RAIL_MIN, RAIL_MAX), RAIL_MIN);
    }

    #[test]
    fn a_resize_is_clamped_to_its_pane_and_reports_a_change() {
        let mut layout = WorkspaceLayout::DEFAULT;
        assert!(resize(&mut layout, Handle::Left, 10.0));
        assert_eq!(layout.left_rail, RAIL_MIN);
        assert!(resize(&mut layout, Handle::Right, 1_000.0));
        assert_eq!(layout.right_rail, RAIL_MAX);
        assert!(resize(&mut layout, Handle::Mixer, 50_000.0));
        assert_eq!(layout.mixer, MIXER_MAX);
        assert!(resize(&mut layout, Handle::Mixer, 0.0));
        assert_eq!(layout.mixer, MIXER_MIN);
        // The same whole pixel again is no change.
        assert!(!resize(&mut layout, Handle::Mixer, 120.4));
        assert!(layout.is_valid());
    }

    #[test]
    fn folding_a_rail_twice_brings_it_back_and_leaves_preview_only() {
        let mut layout = WorkspaceLayout {
            preview_only: true,
            ..WorkspaceLayout::DEFAULT
        };
        toggle_left_rail(&mut layout);
        assert!(layout.collapsed.left_rail);
        assert!(!layout.preview_only);
        toggle_left_rail(&mut layout);
        toggle_right_rail(&mut layout);
        toggle_right_rail(&mut layout);
        toggle_mixer(&mut layout);
        assert!(layout.collapsed.mixer);
        toggle_mixer(&mut layout);
        assert_eq!(layout, WorkspaceLayout::DEFAULT);
    }

    #[test]
    fn docking_the_mixer_right_shows_the_right_rail() {
        let mut layout = WorkspaceLayout {
            collapsed: CollapsedPanels {
                right_rail: true,
                ..CollapsedPanels::default()
            },
            ..WorkspaceLayout::DEFAULT
        };
        toggle_mixer_dock(&mut layout);
        assert_eq!(layout.mixer_dock, MixerDock::Right);
        assert!(!layout.collapsed.right_rail);
        toggle_mixer_dock(&mut layout);
        assert_eq!(layout.mixer_dock, MixerDock::Bottom);
    }

    #[test]
    fn a_saved_layout_is_restored_exactly_without_preview_only() {
        let mut state = WorkspaceState::default();
        let asked = WorkspaceLayout {
            left_rail: 300,
            right_rail: 210,
            mixer: 400,
            collapsed: CollapsedPanels {
                left_rail: false,
                right_rail: true,
                mixer: true,
            },
            mixer_dock: MixerDock::Right,
            preview_only: true,
        };
        state.layout = asked;
        save_current(&mut state);
        assert_eq!(state.saved[0].name, "Layout 1");
        assert!(!state.saved[0].layout.preview_only);

        state.layout = WorkspaceLayout::DEFAULT;
        assert!(apply_saved(&mut state, 0));
        assert_eq!(
            state.layout,
            WorkspaceLayout {
                preview_only: false,
                ..asked
            }
        );
        // Again: nothing changes.
        assert!(!apply_saved(&mut state, 0));
        assert!(!apply_saved(&mut state, 1));
        assert!(state.is_valid());
    }

    #[test]
    fn a_ninth_saved_layout_replaces_the_oldest() {
        let mut state = WorkspaceState::default();
        for _ in 0..MAX_SAVED_LAYOUTS {
            save_current(&mut state);
        }
        assert_eq!(state.saved[0].name, "Layout 1");
        save_current(&mut state);
        assert_eq!(state.saved.len(), MAX_SAVED_LAYOUTS);
        // "Layout 1" went with the oldest and is free again.
        assert_eq!(state.saved[0].name, "Layout 2");
        assert_eq!(state.saved[MAX_SAVED_LAYOUTS - 1].name, "Layout 1");
        assert!(state.is_valid());
    }

    #[test]
    fn saved_layouts_take_the_first_free_name_whatever_the_case() {
        assert_eq!(next_layout_name(&[]), "Layout 1");
        assert_eq!(
            next_layout_name(&[saved("Layout 1"), saved("Layout 3")]),
            "Layout 2"
        );
        assert_eq!(
            next_layout_name(&[saved("layout 1"), saved("LAYOUT 2")]),
            "Layout 3"
        );
    }

    #[test]
    fn a_rename_trims_the_name_and_saves_it() {
        let mut state = with_saved(&["Layout 1", "Layout 2"]);
        assert_eq!(rename_saved(&mut state, 1, "  Just chatting  "), Ok(true));
        assert_eq!(state.saved[1].name, "Just chatting");
        assert_eq!(state.saved[1].layout, WorkspaceLayout::DEFAULT);
        // The same name, or another case of its own, is allowed.
        assert_eq!(rename_saved(&mut state, 1, "Just chatting"), Ok(false));
        assert_eq!(rename_saved(&mut state, 1, "just chatting"), Ok(true));
        let longest = "x".repeat(MAX_LAYOUT_NAME);
        assert_eq!(rename_saved(&mut state, 0, &longest), Ok(true));
        // Characters, not bytes, are counted.
        let wide = "é".repeat(MAX_LAYOUT_NAME);
        assert_eq!(rename_saved(&mut state, 0, &wide), Ok(true));
        assert!(state.is_valid());
    }

    #[test]
    fn a_refused_rename_changes_nothing() {
        let mut state = with_saved(&["Gaming", "Podcast"]);
        let before = state.clone();
        for (name, refusal) in [
            ("", NameRefusal::Blank),
            ("   ", NameRefusal::Blank),
            (&"x".repeat(MAX_LAYOUT_NAME + 1), NameRefusal::TooLong),
            ("two\tparts", NameRefusal::ControlCharacter),
            ("two\nlines", NameRefusal::ControlCharacter),
            ("Podcast", NameRefusal::Taken),
            (" PODCAST ", NameRefusal::Taken),
        ] {
            assert_eq!(rename_saved(&mut state, 0, name), Err(refusal), "{name:?}");
            assert_eq!(state, before, "{name:?}");
        }
        assert_eq!(
            rename_saved(&mut state, 2, "Elsewhere"),
            Err(NameRefusal::Gone)
        );
        assert_eq!(state, before);
    }

    #[test]
    fn every_refusal_says_what_to_do() {
        for refusal in [
            NameRefusal::Blank,
            NameRefusal::TooLong,
            NameRefusal::ControlCharacter,
            NameRefusal::Taken,
            NameRefusal::Gone,
        ] {
            let message = refusal.message();
            assert!(message.ends_with('.'), "{refusal:?}");
            assert!(message.chars().next().is_some_and(char::is_uppercase));
        }
        assert!(NameRefusal::TooLong
            .message()
            .contains(&MAX_LAYOUT_NAME.to_string()));
    }

    #[test]
    fn deleting_a_saved_layout_keeps_the_others_and_the_current_layout() {
        let mut state = with_saved(&["A", "B", "C"]);
        state.layout.left_rail = 300;
        let removed = delete_saved(&mut state, 1).expect("B is saved");
        assert_eq!(removed.name, "B");
        let names: Vec<_> = state
            .saved
            .iter()
            .map(|saved| saved.name.as_str())
            .collect();
        assert_eq!(names, ["A", "C"]);
        assert_eq!(state.layout.left_rail, 300);
        assert_eq!(delete_saved(&mut state, 2), None);
        assert_eq!(state.saved.len(), 2);
        // Its name is free again.
        assert_eq!(rename_saved(&mut state, 0, "B"), Ok(true));
    }
}
