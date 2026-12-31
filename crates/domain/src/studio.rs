//! Studio mode (TASK.md 5.7a): a Preview where the next scene is
//! prepared beside the Program that recordings, streams and the virtual
//! camera receive, on both canvases.
//!
//! - [`StudioCanvas`] names the two canvases studio mode drives: the PC
//!   canvas (landscape, 16:9) and the Mobile canvas (vertical, 9:16).
//!   Each has its own [`CanvasScenes`]: a Program and, in studio mode, a
//!   Preview.
//! - [`CanvasTarget`] says which canvases a command acts on. The default
//!   is [`CanvasTarget::Both`]: a Transition switches both canvases
//!   together unless one is named.
//! - [`Transition`] is how a Program change is shown: a cut, a fade or
//!   wipe with a duration, or a stinger (TASK.md 5.7b): a sequence of
//!   frames with alpha played over the change, which cuts to the new
//!   Program at its cut point. Each canvas has its own transition, so a
//!   16:9 stinger is not stretched over the 9:16 canvas. It is a value
//!   the compositor reads; this module draws nothing.
//! - [`StingerSettings`] says where a canvas's stinger frames are, at
//!   which frame rate they play and where the cut point is.
//! - [`Studio`] holds the state and its commands. Every command that
//!   changes a Program returns one [`ProgramChange`] per canvas it
//!   changed, the hand-off to whatever draws the transition.
//!
//! Rules, the same on both canvases:
//!
//! - Outside studio mode there is no Preview; picking a scene changes the
//!   Program at once (with the current transition).
//! - Entering studio mode copies each Program into its Preview. The
//!   Program changes only through [`Studio::transition`] and
//!   [`Studio::swap`].
//! - A Transition makes the Preview the Program; the Preview keeps its
//!   scene, as in OBS. A Swap also puts the former Program in the
//!   Preview.
//! - Leaving studio mode drops the Previews and keeps every Program on
//!   air, even where the two canvases show different scenes.
//!
//! The model is pure: no clock, no I/O, no serde. Scene identifiers are
//! checked against the collection by the application, which also calls
//! [`Studio::reconcile`] after scenes are removed or added.

use std::fmt;
use std::time::Duration;

use thiserror::Error;

pub use self::motion::{Bezier, Easing, Motion, MotionPreset, Passage, Side, Turn};
pub use self::pairs::{PairTransition, PairTransitions};
pub use self::stinger::{CanvasStingers, StingerSettings};
pub use self::wipe::WipeDirection;
use crate::canvas::{CanvasMode, Size};
use crate::errors::DomainError;
use crate::ids::SceneId;

/// One of the two canvases studio mode drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StudioCanvas {
    /// The PC canvas: landscape, 16:9 ([`CanvasMode::Pc`]).
    Pc,
    /// The Mobile canvas: vertical, 9:16 ([`CanvasMode::Mobile`]).
    Mobile,
}

impl StudioCanvas {
    /// Both canvases, PC first.
    pub const ALL: [Self; 2] = [Self::Pc, Self::Mobile];

    /// The canvas mode this canvas has.
    #[must_use]
    pub const fn mode(self) -> CanvasMode {
        match self {
            Self::Pc => CanvasMode::Pc,
            Self::Mobile => CanvasMode::Mobile,
        }
    }

    /// The canvas whose Program a canvas of `mode` composes: the Mobile
    /// canvas's for a mobile canvas, the PC canvas's otherwise. Studio
    /// mode drives two canvases, so a square or custom canvas shows the
    /// PC Program.
    #[must_use]
    pub const fn of_mode(mode: CanvasMode) -> Self {
        match mode {
            CanvasMode::Mobile => Self::Mobile,
            CanvasMode::Pc | CanvasMode::Square | CanvasMode::Custom => Self::Pc,
        }
    }

    /// The canvas whose stage a picture of `size` is laid out on: the
    /// Mobile canvas for one taller than wide, the PC canvas otherwise. This
    /// one rule chooses the items of a scene, the pixels they are placed in
    /// and the place of a chat widget (ADR-0419).
    #[must_use]
    pub const fn of_shape(size: Size) -> Self {
        if size.height > size.width {
            Self::Mobile
        } else {
            Self::Pc
        }
    }

    /// The size items are placed on: 1920 × 1080, or 1080 × 1920 on the
    /// Mobile canvas.
    #[must_use]
    pub const fn stage(self) -> Size {
        match self {
            Self::Pc => Size::new(1920, 1080),
            Self::Mobile => Size::new(1080, 1920),
        }
    }

    /// The other canvas.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Pc => Self::Mobile,
            Self::Mobile => Self::Pc,
        }
    }
}

impl fmt::Display for StudioCanvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pc => "PC canvas",
            Self::Mobile => "Mobile canvas",
        })
    }
}

/// The canvases a command acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CanvasTarget {
    /// Both canvases together (the owner's default).
    #[default]
    Both,
    /// One canvas; the other is left as it is.
    One(StudioCanvas),
}

impl CanvasTarget {
    /// Whether `canvas` is one of the targets.
    #[must_use]
    pub fn includes(self, canvas: StudioCanvas) -> bool {
        match self {
            Self::Both => true,
            Self::One(one) => one == canvas,
        }
    }

    /// The targeted canvases, PC first.
    pub fn canvases(self) -> impl Iterator<Item = StudioCanvas> {
        StudioCanvas::ALL
            .into_iter()
            .filter(move |canvas| self.includes(*canvas))
    }
}

impl From<StudioCanvas> for CanvasTarget {
    fn from(canvas: StudioCanvas) -> Self {
        Self::One(canvas)
    }
}

/// How the old Program gives way to the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionKind {
    /// The new Program shows at once.
    Cut,
    /// The new Program fades in over the old one.
    Fade,
    /// The new Program wipes across the old one.
    Wipe,
    /// A sequence of frames with alpha plays over the change; the new
    /// Program replaces the old one at the stinger's cut point.
    Stinger,
    /// The sources both Programs show move from their place in the old one
    /// to their place in the new one (ADR-0463).
    Motion,
}

impl fmt::Display for TransitionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cut => "cut",
            Self::Fade => "fade",
            Self::Wipe => "wipe",
            Self::Stinger => "stinger",
            Self::Motion => "motion",
        })
    }
}

/// A transition: a kind and, for a fade, a wipe or a stinger, a duration
/// in whole milliseconds between [`Transition::MIN_MS`] and
/// [`Transition::MAX_MS`]. A cut lasts zero milliseconds. A stinger also
/// has a cut point, in milliseconds from its start, within its duration;
/// a wipe has the [direction](WipeDirection) its edge travels, and a motion
/// says how the sources [move](Motion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Transition {
    kind: TransitionKind,
    duration_ms: u32,
    /// The stinger's cut point; zero for the other kinds.
    cut_ms: u32,
    /// Where a wipe's edge travels; the default for the other kinds.
    direction: WipeDirection,
    /// How the sources move; the default for the other kinds.
    motion: Motion,
}

/// [`Motion::default`], for the constants.
const STILL: Motion = Motion {
    easing: Easing::InOut,
    turn: Turn::Shortest,
    enter: Passage::Fade,
    leave: Passage::Fade,
    delay_ms: 0,
};

impl Transition {
    /// The shortest fade or wipe, in milliseconds.
    pub const MIN_MS: u32 = 50;
    /// The longest fade or wipe, in milliseconds.
    pub const MAX_MS: u32 = 20_000;
    /// A cut.
    pub const CUT: Self = Self {
        kind: TransitionKind::Cut,
        duration_ms: 0,
        cut_ms: 0,
        direction: WipeDirection::Left,
        motion: STILL,
    };
    /// The transition a new studio starts with: a 300 ms fade.
    pub const DEFAULT: Self = Self {
        kind: TransitionKind::Fade,
        duration_ms: 300,
        cut_ms: 0,
        direction: WipeDirection::Left,
        motion: STILL,
    };

    /// A transition of `kind` lasting `duration_ms`. A cut ignores the
    /// duration; a fade, a wipe or a stinger outside
    /// [`MIN_MS`](Self::MIN_MS)..=[`MAX_MS`](Self::MAX_MS) is refused. A
    /// stinger made here cuts halfway; [`stinger`](Self::stinger) sets
    /// its cut point.
    pub fn new(kind: TransitionKind, duration_ms: u32) -> Result<Self, StudioError> {
        match kind {
            TransitionKind::Cut => Ok(Self::CUT),
            TransitionKind::Stinger => Self::stinger(duration_ms, duration_ms / 2),
            TransitionKind::Fade | TransitionKind::Wipe | TransitionKind::Motion => {
                if (Self::MIN_MS..=Self::MAX_MS).contains(&duration_ms) {
                    Ok(Self {
                        kind,
                        duration_ms,
                        cut_ms: 0,
                        direction: WipeDirection::Left,
                        motion: STILL,
                    })
                } else {
                    Err(StudioError::TransitionDuration(kind))
                }
            }
        }
    }

    /// A stinger lasting `duration_ms` (the length of its frames) that
    /// cuts to the new Program `cut_ms` after its start. The duration is
    /// checked as a fade's; the cut point must be within it.
    pub fn stinger(duration_ms: u32, cut_ms: u32) -> Result<Self, StudioError> {
        if !(Self::MIN_MS..=Self::MAX_MS).contains(&duration_ms) {
            return Err(StudioError::TransitionDuration(TransitionKind::Stinger));
        }
        if cut_ms > duration_ms {
            return Err(StudioError::StingerCutPoint);
        }
        Ok(Self {
            kind: TransitionKind::Stinger,
            duration_ms,
            cut_ms,
            direction: WipeDirection::Left,
            motion: STILL,
        })
    }

    /// A fade lasting `duration_ms`.
    pub fn fade(duration_ms: u32) -> Result<Self, StudioError> {
        Self::new(TransitionKind::Fade, duration_ms)
    }

    /// A wipe toward the left lasting `duration_ms`.
    pub fn wipe(duration_ms: u32) -> Result<Self, StudioError> {
        Self::new(TransitionKind::Wipe, duration_ms)
    }

    /// A wipe toward `direction` lasting `duration_ms`.
    pub fn wipe_toward(direction: WipeDirection, duration_ms: u32) -> Result<Self, StudioError> {
        Self::wipe(duration_ms).map(|wipe| Self { direction, ..wipe })
    }

    /// A motion whose sources move as `motion` says, for `duration_ms`
    /// once its delay has passed.
    pub fn motion(duration_ms: u32, motion: Motion) -> Result<Self, StudioError> {
        if motion.delay_ms > Motion::MAX_DELAY_MS {
            return Err(StudioError::MotionDelay);
        }
        Self::new(TransitionKind::Motion, duration_ms).map(|made| Self { motion, ..made })
    }

    /// How the sources of a motion move; `None` for the other kinds.
    #[must_use]
    pub const fn motion_settings(self) -> Option<Motion> {
        match self.kind {
            TransitionKind::Motion => Some(self.motion),
            _ => None,
        }
    }

    /// How long it lasts in milliseconds, the delay of a motion included.
    #[must_use]
    pub const fn total_ms(self) -> u32 {
        self.duration_ms + self.motion.delay_ms
    }

    /// The same without the delay of a motion: for sources that are moving
    /// already, which would stop for it.
    #[must_use]
    pub const fn at_once(mut self) -> Self {
        self.motion.delay_ms = 0;
        self
    }

    /// Where a wipe's edge travels; `None` for the other kinds.
    #[must_use]
    pub const fn wipe_direction(self) -> Option<WipeDirection> {
        match self.kind {
            TransitionKind::Wipe => Some(self.direction),
            TransitionKind::Cut
            | TransitionKind::Fade
            | TransitionKind::Stinger
            | TransitionKind::Motion => None,
        }
    }

    /// The kind.
    #[must_use]
    pub const fn kind(self) -> TransitionKind {
        self.kind
    }

    /// The duration in milliseconds; zero for a cut.
    #[must_use]
    pub const fn duration_ms(self) -> u32 {
        self.duration_ms
    }

    /// The duration; zero for a cut.
    #[must_use]
    pub fn duration(self) -> Duration {
        Duration::from_millis(u64::from(self.duration_ms))
    }

    /// A stinger's cut point in milliseconds from its start; `None` for
    /// the other kinds.
    #[must_use]
    pub const fn cut_point_ms(self) -> Option<u32> {
        match self.kind {
            TransitionKind::Stinger => Some(self.cut_ms),
            TransitionKind::Cut
            | TransitionKind::Fade
            | TransitionKind::Wipe
            | TransitionKind::Motion => None,
        }
    }

    /// A stinger's cut point from its start; `None` for the other kinds.
    #[must_use]
    pub fn cut_point(self) -> Option<Duration> {
        self.cut_point_ms()
            .map(|cut_ms| Duration::from_millis(u64::from(cut_ms)))
    }
}

impl Default for Transition {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Why a studio command was refused. Messages carry no names, so they can
/// be logged and shown as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StudioError {
    /// The command needs studio mode (pick a Preview, Transition, Swap).
    #[error("studio mode is off")]
    NotInStudioMode,
    /// In studio mode the Program changes only through a Transition.
    #[error("in studio mode the Program changes only through a transition")]
    InStudioMode,
    /// A fade or wipe duration outside the allowed range.
    #[error(
        "a {0} lasts between {min} and {max} milliseconds",
        min = Transition::MIN_MS,
        max = Transition::MAX_MS
    )]
    TransitionDuration(TransitionKind),
    /// A stinger's cut point after its end.
    #[error("a stinger's cut point is within its length")]
    StingerCutPoint,
    /// A stinger's frame rate outside the allowed range.
    #[error(
        "a stinger plays between {min} and {max} frames per second",
        min = StingerSettings::MIN_FPS,
        max = StingerSettings::MAX_FPS
    )]
    StingerFrameRate,
    /// A stinger with no folder named.
    #[error("choose the folder of the stinger's frames")]
    StingerFolder,
    /// A point of a curve outside its range.
    #[error("a point of the curve is out of its range")]
    MotionCurve,
    /// A delay longer than [`Motion::MAX_DELAY_MS`].
    #[error("a motion waits at most {max} milliseconds", max = Motion::MAX_DELAY_MS)]
    MotionDelay,
    /// A stinger asked for one pair of scenes.
    #[error("a stinger is chosen for a whole canvas, not for two scenes")]
    PairStinger,
    /// More pairs of scenes than [`PairTransitions::MAX`].
    #[error("at most {max} pairs of scenes have a transition of their own", max = PairTransitions::MAX)]
    TooManyPairs,
    /// More pairs of scenes, all collections together, than
    /// [`PairTransitions::MAX_IN_ALL`].
    #[error("at most {max} pairs of scenes have a transition of their own", max = PairTransitions::MAX_IN_ALL)]
    TooManyPairsInAll,
    /// The scene is not in the collection.
    #[error("scene {} does not exist", .0.get())]
    UnknownScene(SceneId),
}

impl From<StudioError> for DomainError {
    fn from(error: StudioError) -> Self {
        match error {
            StudioError::UnknownScene(_) => Self::NotFound(error.to_string()),
            StudioError::NotInStudioMode | StudioError::InStudioMode => {
                Self::InvalidStateTransition(error.to_string())
            }
            StudioError::TransitionDuration(_)
            | StudioError::StingerCutPoint
            | StudioError::StingerFrameRate
            | StudioError::StingerFolder
            | StudioError::MotionCurve
            | StudioError::MotionDelay
            | StudioError::PairStinger
            | StudioError::TooManyPairs
            | StudioError::TooManyPairsInAll => Self::InvariantViolated(error.to_string()),
        }
    }
}

/// The scenes of one canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CanvasScenes {
    program: Option<SceneId>,
    preview: Option<SceneId>,
}

impl CanvasScenes {
    /// The scene on air: what recordings, streams and the virtual camera
    /// of this canvas receive. `None` when there is no scene.
    #[must_use]
    pub const fn program(self) -> Option<SceneId> {
        self.program
    }

    /// The scene prepared for the next Transition; always `None` outside
    /// studio mode.
    #[must_use]
    pub const fn preview(self) -> Option<SceneId> {
        self.preview
    }
}

/// One canvas's Program changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProgramChange {
    /// The canvas.
    pub canvas: StudioCanvas,
    /// The Program before.
    pub from: Option<SceneId>,
    /// The Program after; `None` only when [`Studio::reconcile`] found no
    /// scene left.
    pub to: Option<SceneId>,
    /// How to show the change.
    pub transition: Transition,
}

/// Studio mode on both canvases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Studio {
    enabled: bool,
    pc: CanvasScenes,
    mobile: CanvasScenes,
    /// The transition of each canvas, PC first.
    transitions: [Transition; 2],
}

impl Default for Studio {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Studio {
    /// Studio mode off, both canvases showing `program`, and the
    /// [default transition](Transition::DEFAULT) on both.
    #[must_use]
    pub const fn new(program: Option<SceneId>) -> Self {
        let scenes = CanvasScenes {
            program,
            preview: None,
        };
        Self {
            enabled: false,
            pc: scenes,
            mobile: scenes,
            transitions: [Transition::DEFAULT; 2],
        }
    }

    /// Whether studio mode is on.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The scenes of `canvas`.
    #[must_use]
    pub const fn canvas(&self, canvas: StudioCanvas) -> CanvasScenes {
        match canvas {
            StudioCanvas::Pc => self.pc,
            StudioCanvas::Mobile => self.mobile,
        }
    }

    /// The Program of `canvas`.
    #[must_use]
    pub const fn program(&self, canvas: StudioCanvas) -> Option<SceneId> {
        self.canvas(canvas).program
    }

    /// The Preview of `canvas`; `None` outside studio mode.
    #[must_use]
    pub const fn preview(&self, canvas: StudioCanvas) -> Option<SceneId> {
        self.canvas(canvas).preview
    }

    /// The transition the next Program change of the PC canvas uses,
    /// which is both canvases' unless
    /// [`set_canvas_transition`](Self::set_canvas_transition) gave the
    /// Mobile canvas its own; see [`transition_for`](Self::transition_for).
    #[must_use]
    pub const fn transition_value(&self) -> Transition {
        self.transition_for(StudioCanvas::Pc)
    }

    /// The transition the next Program change of `canvas` uses.
    #[must_use]
    pub const fn transition_for(&self, canvas: StudioCanvas) -> Transition {
        self.transitions[canvas_index(canvas)]
    }

    fn slot(&mut self, canvas: StudioCanvas) -> &mut CanvasScenes {
        match canvas {
            StudioCanvas::Pc => &mut self.pc,
            StudioCanvas::Mobile => &mut self.mobile,
        }
    }

    /// Set the transition the next Program changes of both canvases use.
    /// Returns whether it changed on either.
    pub fn set_transition(&mut self, transition: Transition) -> bool {
        self.set_canvas_transition(CanvasTarget::Both, transition)
    }

    /// Set the transition the next Program changes of the `target`
    /// canvases use; the other canvas keeps its own. Returns whether it
    /// changed on any of them.
    pub fn set_canvas_transition(&mut self, target: CanvasTarget, transition: Transition) -> bool {
        let mut changed = false;
        for canvas in target.canvases() {
            let slot = &mut self.transitions[canvas_index(canvas)];
            changed |= *slot != transition;
            *slot = transition;
        }
        changed
    }

    /// Turn studio mode on: each Preview starts as its canvas's Program.
    /// Returns whether studio mode was off.
    pub fn enter(&mut self) -> bool {
        if self.enabled {
            return false;
        }
        self.enabled = true;
        for canvas in StudioCanvas::ALL {
            let slot = self.slot(canvas);
            slot.preview = slot.program;
        }
        true
    }

    /// Turn studio mode off: the Previews go, every Program stays on air.
    /// Returns whether studio mode was on.
    pub fn leave(&mut self) -> bool {
        if !self.enabled {
            return false;
        }
        self.enabled = false;
        for canvas in StudioCanvas::ALL {
            self.slot(canvas).preview = None;
        }
        true
    }

    /// Put `scene` in the Preview of the `target` canvases. Returns
    /// whether a Preview changed. Refused outside studio mode.
    pub fn set_preview(
        &mut self,
        target: CanvasTarget,
        scene: SceneId,
    ) -> Result<bool, StudioError> {
        if !self.enabled {
            return Err(StudioError::NotInStudioMode);
        }
        let mut changed = false;
        for canvas in target.canvases() {
            let slot = self.slot(canvas);
            changed |= slot.preview != Some(scene);
            slot.preview = Some(scene);
        }
        Ok(changed)
    }

    /// Put `scene` on air on the `target` canvases, with the current
    /// transition. Refused in studio mode, where only a Transition or a
    /// Swap changes the Program.
    pub fn set_program(
        &mut self,
        target: CanvasTarget,
        scene: SceneId,
    ) -> Result<Vec<ProgramChange>, StudioError> {
        if self.enabled {
            return Err(StudioError::InStudioMode);
        }
        let mut changes = Vec::new();
        for canvas in target.canvases() {
            let transition = self.transition_for(canvas);
            let slot = self.slot(canvas);
            if slot.program != Some(scene) {
                changes.push(ProgramChange {
                    canvas,
                    from: slot.program,
                    to: Some(scene),
                    transition,
                });
                slot.program = Some(scene);
            }
        }
        Ok(changes)
    }

    /// Put `scene` on air on the `target` canvases with the current
    /// transition, in studio mode or not, and leave the Previews as they
    /// are: what a rule does (ADR-0466).
    pub fn put_on_air(&mut self, target: CanvasTarget, scene: SceneId) -> Vec<ProgramChange> {
        let enabled = std::mem::replace(&mut self.enabled, false);
        let changes = self.set_program(target, scene).unwrap_or_default();
        self.enabled = enabled;
        changes
    }

    /// The user picked `scene`: in studio mode it goes to the Preview and
    /// nothing goes on air; otherwise it goes on air at once. Returns the
    /// Program changes.
    pub fn pick_scene(&mut self, target: CanvasTarget, scene: SceneId) -> Vec<ProgramChange> {
        if self.enabled {
            // Cannot fail in studio mode.
            let _ = self.set_preview(target, scene);
            Vec::new()
        } else {
            self.set_program(target, scene).unwrap_or_default()
        }
    }

    /// Send the Preview of the `target` canvases on air with the current
    /// transition; each Preview keeps its scene. A canvas whose Preview
    /// is already its Program, or empty, does not change. Refused
    /// outside studio mode.
    pub fn transition(&mut self, target: CanvasTarget) -> Result<Vec<ProgramChange>, StudioError> {
        self.send_preview(target, false)
    }

    /// Like [`transition`](Self::transition), and the former Program
    /// becomes the Preview, so a second Swap brings it back.
    pub fn swap(&mut self, target: CanvasTarget) -> Result<Vec<ProgramChange>, StudioError> {
        self.send_preview(target, true)
    }

    fn send_preview(
        &mut self,
        target: CanvasTarget,
        swap: bool,
    ) -> Result<Vec<ProgramChange>, StudioError> {
        if !self.enabled {
            return Err(StudioError::NotInStudioMode);
        }
        let mut changes = Vec::new();
        for canvas in target.canvases() {
            let transition = self.transition_for(canvas);
            let slot = self.slot(canvas);
            let Some(next) = slot.preview else {
                continue;
            };
            if slot.program == Some(next) {
                continue;
            }
            let former = slot.program;
            slot.program = Some(next);
            if swap {
                if let Some(former) = former {
                    slot.preview = Some(former);
                }
            }
            changes.push(ProgramChange {
                canvas,
                from: former,
                to: Some(next),
                transition,
            });
        }
        Ok(changes)
    }

    /// Bring every scene reference back to the collection after scenes
    /// were removed or added: a Program or Preview whose scene does not
    /// `exist`, or that is empty, takes `fallback` (or `None` when that
    /// does not exist either). Previews stay empty outside studio mode.
    /// Program changes made here are cuts: the scene on air is gone.
    /// Returns the Program changes; compare the studio before and after
    /// to know whether a Preview changed too.
    pub fn reconcile(
        &mut self,
        exists: impl Fn(SceneId) -> bool,
        fallback: Option<SceneId>,
    ) -> Vec<ProgramChange> {
        let fallback = fallback.filter(|scene| exists(*scene));
        let keep = |scene: Option<SceneId>| scene.filter(|scene| exists(*scene)).or(fallback);
        let enabled = self.enabled;
        let mut changes = Vec::new();
        for canvas in StudioCanvas::ALL {
            let slot = self.slot(canvas);
            let program = keep(slot.program);
            if program != slot.program {
                changes.push(ProgramChange {
                    canvas,
                    from: slot.program,
                    to: program,
                    transition: Transition::CUT,
                });
                slot.program = program;
            }
            slot.preview = if enabled { keep(slot.preview) } else { None };
        }
        changes
    }
}

/// The position of `canvas` in per-canvas arrays, PC first.
const fn canvas_index(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

mod motion;
mod pairs;
mod stinger;
#[cfg(test)]
mod tests;
mod wipe;
