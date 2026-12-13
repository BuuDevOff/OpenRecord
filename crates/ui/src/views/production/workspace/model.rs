//! Where each part of the Production workspace goes (ADR-0041): the
//! layout the user asked for, fitted to the room the window gives. Pure
//! arithmetic, no GPUI state, so the rules are tested for every width.
//!
//! The room is the area the side rails, the preview and the mixer share,
//! above the transport bar. The rules:
//!
//! - **The preview keeps the most room.** From [`WIDE_FROM`] px of room
//!   up, the rails and their gaps take at most 40 % of the width, so the
//!   preview keeps at least 60 %; under it they take at most
//!   [`NARROW_SIDE_ROOM`] px (what 40 % is at [`WIDE_FROM`], so the limit
//!   never jumps) and never so much that the preview drops under
//!   [`STAGE_FLOOR`] px.
//! - **Rails** are [`RAIL_MIN`] to [`RAIL_MAX`] px wide. When the widths
//!   asked for do not fit, both shrink in proportion to what each has
//!   above [`RAIL_MIN`]; when even two minimum rails do not fit, the right
//!   rail goes, then the left one. That is never saved: a wider window
//!   brings them back as they were.
//! - **The mixer** is [`MIXER_MIN`] px high up to half the height of the
//!   column it shares, under the preview or at the foot of the right
//!   rail. Docked on the right, it goes with that rail.
//! - **Preview only** shows the preview alone in the whole room.
//!
//! Sizes asked for are whole logical pixels (the port's `u16`); sizes
//! given are `f32` pixels.

use openrecord_application::ports::workspace::{
    MixerDock, WorkspaceLayout, MIXER_MIN, RAIL_MAX, RAIL_MIN,
};

use crate::tokens::spacing;

/// The gap between two parts, where a splitter sits.
pub const GAP: f32 = spacing::M;
/// From this room width up the preview keeps [`STAGE_SHARE`] of it.
pub const WIDE_FROM: f32 = 1_280.0;
/// The share of the room width the preview keeps from [`WIDE_FROM`] up.
pub const STAGE_SHARE: f32 = 0.6;
/// The preview is never narrower than this while a rail is shown.
pub const STAGE_FLOOR: f32 = 480.0;
/// Most room the rails and their gaps take under [`WIDE_FROM`].
pub const NARROW_SIDE_ROOM: f32 = WIDE_FROM * (1.0 - STAGE_SHARE);
/// The share of its column's height the mixer may take.
pub const MIXER_SHARE: f32 = 0.5;

/// What a mixer that is shown looks like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MixerShown {
    /// Folded to its header: its height is its content's.
    Folded,
    /// Open, this many pixels high.
    Open(f32),
}

/// Where the mixer goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MixerPlace {
    /// Not shown: preview only, or docked on a right rail that is not
    /// shown.
    Hidden,
    /// Under the preview.
    Bottom(MixerShown),
    /// At the foot of the right rail.
    Right(MixerShown),
}

impl MixerPlace {
    /// How the mixer is shown, if it is.
    pub fn shown(self) -> Option<MixerShown> {
        match self {
            Self::Hidden => None,
            Self::Bottom(shown) | Self::Right(shown) => Some(shown),
        }
    }

    /// The height of an open mixer.
    pub fn open_height(self) -> Option<f32> {
        match self.shown() {
            Some(MixerShown::Open(height)) => Some(height),
            _ => None,
        }
    }
}

/// Where each part goes in a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arrangement {
    /// The room's width and height.
    pub room: (f32, f32),
    /// Width of the left rail; `None` when it is not shown.
    pub left: Option<f32>,
    /// Width of the right rail; `None` when it is not shown.
    pub right: Option<f32>,
    /// Width of the preview's column.
    pub stage_width: f32,
    /// Where the mixer goes.
    pub mixer: MixerPlace,
    /// The highest the mixer may be in its column.
    pub mixer_max: f32,
}

#[cfg(test)]
impl Arrangement {
    /// Height of the preview: its column less an open or folded mixer
    /// under it and the gap. A folded mixer's height is its content's, so
    /// it is passed in.
    pub fn stage_height(&self, folded_mixer: f32) -> f32 {
        let (_, height) = self.room;
        match self.mixer {
            MixerPlace::Bottom(MixerShown::Open(mixer)) => (height - mixer - GAP).max(0.0),
            MixerPlace::Bottom(MixerShown::Folded) => (height - folded_mixer - GAP).max(0.0),
            _ => height,
        }
    }
}

/// The most room the rails and their gaps may take in a room `width`
/// wide.
pub fn side_room(width: f32) -> f32 {
    if width >= WIDE_FROM {
        width * (1.0 - STAGE_SHARE)
    } else {
        NARROW_SIDE_ROOM.min(width - STAGE_FLOOR).max(0.0)
    }
}

/// `requested` within the rail limits.
fn rail(requested: u16) -> f32 {
    f32::from(requested.clamp(RAIL_MIN, RAIL_MAX))
}

/// The widths of the rails asked for, `None` for one not shown, fitted to
/// a room `width` wide: shrunk in proportion to what each has above the
/// minimum, then the right one dropped, then the left one.
fn fit_rails(
    mut left: Option<f32>,
    mut right: Option<f32>,
    width: f32,
) -> (Option<f32>, Option<f32>) {
    let side = side_room(width);
    let min = f32::from(RAIL_MIN);
    loop {
        let shown = [left, right].into_iter().flatten().count();
        if shown == 0 {
            return (None, None);
        }
        let count = f32::from(u8::try_from(shown).unwrap_or(2));
        let room = side - GAP * count;
        if room + f32::EPSILON >= min * count {
            let total = left.unwrap_or(0.0) + right.unwrap_or(0.0);
            if total <= room {
                return (left, right);
            }
            let excess = total - room;
            let slack = total - min * count;
            let shrink = |width: f32| width - excess * (width - min) / slack;
            return (left.map(shrink), right.map(shrink));
        }
        if right.is_some() {
            right = None;
        } else {
            left = None;
        }
    }
}

/// Where each part of `layout` goes in a room `width` by `height`.
pub fn arrange(layout: &WorkspaceLayout, width: f32, height: f32) -> Arrangement {
    let width = width.max(0.0);
    let height = height.max(0.0);
    let mixer_max = f32::from(MIXER_MIN).max(height * MIXER_SHARE);
    if layout.preview_only {
        return Arrangement {
            room: (width, height),
            left: None,
            right: None,
            stage_width: width,
            mixer: MixerPlace::Hidden,
            mixer_max,
        };
    }
    let wanted_left = (!layout.collapsed.left_rail).then(|| rail(layout.left_rail));
    let wanted_right = (!layout.collapsed.right_rail).then(|| rail(layout.right_rail));
    let (left, right) = fit_rails(wanted_left, wanted_right, width);
    let sides = left.map_or(0.0, |w| w + GAP) + right.map_or(0.0, |w| w + GAP);
    let shown = if layout.collapsed.mixer {
        MixerShown::Folded
    } else {
        MixerShown::Open(f32::from(layout.mixer.max(MIXER_MIN)).min(mixer_max))
    };
    let mixer = match layout.mixer_dock {
        MixerDock::Bottom => MixerPlace::Bottom(shown),
        MixerDock::Right if right.is_some() => MixerPlace::Right(shown),
        MixerDock::Right => MixerPlace::Hidden,
    };
    Arrangement {
        room: (width, height),
        left,
        right,
        stage_width: (width - sides).max(0.0),
        mixer,
        mixer_max,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::workspace::CollapsedPanels;

    use super::*;

    const DOCKS: [MixerDock; 2] = [MixerDock::Bottom, MixerDock::Right];

    /// Every combination of rail widths at their limits and in between,
    /// panels shown or folded, in both docks.
    fn layouts() -> Vec<WorkspaceLayout> {
        let widths = [RAIL_MIN, 232, 296, RAIL_MAX];
        let mut all = Vec::new();
        for dock in DOCKS {
            for left in widths {
                for right in widths {
                    for folded in 0..8_u8 {
                        all.push(WorkspaceLayout {
                            left_rail: left,
                            right_rail: right,
                            mixer: 160,
                            collapsed: CollapsedPanels {
                                left_rail: folded & 1 != 0,
                                right_rail: folded & 2 != 0,
                                mixer: folded & 4 != 0,
                            },
                            mixer_dock: dock,
                            preview_only: false,
                        });
                    }
                }
            }
        }
        all
    }

    fn widths() -> impl Iterator<Item = f32> {
        (960_u16..=3_840).step_by(8).map(f32::from)
    }

    #[test]
    fn the_preview_keeps_its_share_and_its_floor_at_every_width() {
        for layout in layouts() {
            for width in widths() {
                let arranged = arrange(&layout, width, 800.0);
                let stage = arranged.stage_width;
                if width >= WIDE_FROM {
                    assert!(
                        stage + 0.01 >= STAGE_SHARE * width,
                        "{width}: stage {stage} under 60 % ({layout:?})"
                    );
                }
                assert!(
                    stage + 0.01 >= STAGE_FLOOR,
                    "{width}: stage {stage} ({layout:?})"
                );
                let sides = arranged.left.map_or(0.0, |w| w + GAP)
                    + arranged.right.map_or(0.0, |w| w + GAP);
                assert!(
                    (stage + sides - width).abs() < 0.01,
                    "{width}: parts fill the room"
                );
            }
        }
    }

    #[test]
    fn rails_stay_within_their_limits_and_never_grow() {
        for layout in layouts() {
            for width in widths() {
                let arranged = arrange(&layout, width, 800.0);
                for (shown, asked, folded) in [
                    (arranged.left, layout.left_rail, layout.collapsed.left_rail),
                    (
                        arranged.right,
                        layout.right_rail,
                        layout.collapsed.right_rail,
                    ),
                ] {
                    if folded {
                        assert_eq!(shown, None);
                    }
                    if let Some(rail) = shown {
                        assert!(rail + 0.01 >= f32::from(RAIL_MIN), "{width}: {rail}");
                        assert!(rail <= f32::from(RAIL_MAX) + 0.01, "{width}: {rail}");
                        assert!(rail <= f32::from(asked) + 0.01, "{width}: grew");
                    }
                }
            }
        }
    }

    #[test]
    fn the_default_layout_shows_both_rails_from_the_smallest_window() {
        // The smallest window (960 px) leaves 926 px of room.
        let arranged = arrange(&WorkspaceLayout::DEFAULT, 926.0, 600.0);
        let (left, right) = (arranged.left.unwrap(), arranged.right.unwrap());
        assert!((arranged.stage_width - STAGE_FLOOR).abs() < 0.01);
        // The left rail is 32 px over the minimum and the right one 96 px:
        // they give up 106 px in that proportion.
        assert!((left - 205.5).abs() < 0.01, "{left}");
        assert!((right - 216.5).abs() < 0.01, "{right}");
        // At 1440 x 900 (1406 px of room) both keep the default widths.
        let arranged = arrange(&WorkspaceLayout::DEFAULT, 1_406.0, 800.0);
        assert_eq!((arranged.left, arranged.right), (Some(232.0), Some(296.0)));
    }

    #[test]
    fn the_side_room_does_not_jump_at_the_wide_threshold() {
        let below = side_room(WIDE_FROM - 0.01);
        let at = side_room(WIDE_FROM);
        assert!((below - at).abs() < 0.1, "{below} then {at}");
        assert!((at - 512.0).abs() < 0.01);
    }

    #[test]
    fn rails_that_do_not_fit_go_right_first_and_are_not_forgotten() {
        let layout = WorkspaceLayout::DEFAULT;
        // 900 px: two minimum rails and their gaps (424 px) leave 476 px.
        let arranged = arrange(&layout, 900.0, 600.0);
        assert!(arranged.left.is_some());
        assert_eq!(arranged.right, None);
        let arranged = arrange(&layout, 600.0, 600.0);
        assert_eq!((arranged.left, arranged.right), (None, None));
        assert!((arranged.stage_width - 600.0).abs() < 0.01);
        // The layout asked for is unchanged: a wider room shows them again.
        let arranged = arrange(&layout, 1_406.0, 600.0);
        assert_eq!((arranged.left, arranged.right), (Some(232.0), Some(296.0)));
    }

    #[test]
    fn the_mixer_stays_between_its_minimum_and_half_its_column_in_every_dock() {
        for dock in DOCKS {
            for asked in [MIXER_MIN, 160, 400, 2_000] {
                for height in (300_u16..=2_160).step_by(20).map(f32::from) {
                    let layout = WorkspaceLayout {
                        mixer: asked,
                        mixer_dock: dock,
                        ..WorkspaceLayout::DEFAULT
                    };
                    let arranged = arrange(&layout, 1_600.0, height);
                    let open = arranged.mixer.open_height().expect("an open mixer");
                    assert!(open + 0.01 >= f32::from(MIXER_MIN), "{height}: {open}");
                    assert!(
                        open <= f32::from(MIXER_MIN).max(height * MIXER_SHARE) + 0.01,
                        "{height}: {open}"
                    );
                    let docked = match dock {
                        MixerDock::Bottom => matches!(arranged.mixer, MixerPlace::Bottom(_)),
                        MixerDock::Right => matches!(arranged.mixer, MixerPlace::Right(_)),
                    };
                    assert!(docked, "{dock:?}: {:?}", arranged.mixer);
                }
            }
        }
    }

    #[test]
    fn a_mixer_docked_right_goes_with_the_right_rail() {
        let layout = WorkspaceLayout {
            mixer_dock: MixerDock::Right,
            collapsed: CollapsedPanels {
                right_rail: true,
                ..CollapsedPanels::default()
            },
            ..WorkspaceLayout::DEFAULT
        };
        assert_eq!(arrange(&layout, 1_600.0, 800.0).mixer, MixerPlace::Hidden);
        let folded = WorkspaceLayout {
            collapsed: CollapsedPanels {
                mixer: true,
                ..CollapsedPanels::default()
            },
            ..layout
        };
        assert_eq!(
            arrange(&folded, 1_600.0, 800.0).mixer,
            MixerPlace::Right(MixerShown::Folded)
        );
    }

    #[test]
    fn preview_only_gives_the_preview_the_whole_room() {
        for dock in DOCKS {
            let layout = WorkspaceLayout {
                preview_only: true,
                mixer_dock: dock,
                ..WorkspaceLayout::DEFAULT
            };
            for width in widths() {
                let arranged = arrange(&layout, width, 700.0);
                assert_eq!((arranged.left, arranged.right), (None, None));
                assert_eq!(arranged.mixer, MixerPlace::Hidden);
                assert!((arranged.stage_width - width).abs() < 0.01);
                assert!((arranged.stage_height(54.0) - 700.0).abs() < 0.01);
            }
        }
    }

    #[test]
    fn the_preview_column_gives_the_mixer_its_height_and_a_gap() {
        let arranged = arrange(&WorkspaceLayout::DEFAULT, 1_406.0, 700.0);
        assert_eq!(arranged.mixer, MixerPlace::Bottom(MixerShown::Open(160.0)));
        assert!((arranged.stage_height(54.0) - (700.0 - 160.0 - GAP)).abs() < 0.01);
        let right = WorkspaceLayout {
            mixer_dock: MixerDock::Right,
            ..WorkspaceLayout::DEFAULT
        };
        assert!((arrange(&right, 1_406.0, 700.0).stage_height(54.0) - 700.0).abs() < 0.01);
    }
}
