//! The Program of a studio canvas in the program canvas (TASK.md 5.7a,
//! 5.7b; ADR-0141).
//!
//! A program canvas given a [`FollowedProgram`] composes that canvas's
//! Program through a [`ProgramTrack`] instead of the active scene: the
//! scene on air, and during a Program change the scene of that moment. A
//! stinger is drawn as the compositors draw it: the outgoing scene before
//! the cut point and the incoming one from it on, with the stinger frame
//! of that moment as one more layer over the whole canvas, placed from
//! the frames' media timestamps alone. A fade or a wipe mixes both scenes
//! when the canvas composes with a
//! [`TransitionComposer`](crate::ports::compositor::TransitionComposer)
//! (ADR-0260), and is drawn as a cut to the incoming scene without one. A motion gives one
//! scene, its sources between two places (ADR-0463), whatever composes it.

use std::fmt;
use std::sync::{Arc, Mutex};

use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::studio::{StudioCanvas, Transition, TransitionKind};
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::warn;

use super::fixed::FixedPicture;
use super::lock;
use crate::ports::compositor::StingerOverlay;
use crate::services::studio::motion::Playing;
use crate::services::studio::{CollectionOnAir, ProgramFrame, ProgramTrack, StudioService};

/// The Program of one studio canvas, for a program canvas to compose
/// instead of the active scene, with the stinger played over its stinger
/// transitions. Clones share the stingers, so the one set here reaches
/// every canvas made with it, those started later included; so does
/// [`on`](Self::on), which follows the other canvas with its own stinger.
#[derive(Clone)]
pub struct FollowedProgram {
    studio: Arc<StudioService>,
    canvas: StudioCanvas,
    stingers: Arc<Mutex<Stingers>>,
    /// What is shown instead of the Program, whatever is on air (ADR-0465).
    fixed: Option<Arc<FixedPicture>>,
}

/// The stinger of each canvas, PC first.
type Stingers = [Option<Arc<dyn StingerOverlay>>; 2];

/// Where `canvas`'s stinger is kept.
const fn slot(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

impl fmt::Debug for FollowedProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FollowedProgram")
            .field("canvas", &self.canvas)
            .field("stinger", &self.stinger().is_some())
            .finish_non_exhaustive()
    }
}

impl FollowedProgram {
    /// The Program of `canvas` in `studio`, with no stinger yet.
    #[must_use]
    pub fn new(studio: Arc<StudioService>, canvas: StudioCanvas) -> Self {
        Self {
            studio,
            canvas,
            stingers: Arc::default(),
            fixed: None,
        }
    }

    /// Whether it shows one picture whatever is on air (ADR-0465).
    #[must_use]
    pub const fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }

    /// The same, showing `picture` whatever is on air.
    pub(super) fn showing(mut self, picture: Arc<FixedPicture>) -> Self {
        self.fixed = Some(picture);
        self
    }

    /// The Program of `canvas` in the same studio, sharing the stingers:
    /// for a program canvas whose shape is that canvas's (a 9:16 canvas
    /// composes the Mobile Program, TASK.md 5.7a).
    #[must_use]
    pub fn on(&self, canvas: StudioCanvas) -> Self {
        Self {
            studio: Arc::clone(&self.studio),
            canvas,
            stingers: Arc::clone(&self.stingers),
            fixed: self.fixed.clone(),
        }
    }

    /// The studio canvas followed.
    #[must_use]
    pub const fn canvas(&self) -> StudioCanvas {
        self.canvas
    }

    /// The scene on air on the canvas now.
    #[must_use]
    pub fn scene(&self) -> Option<SceneId> {
        match &self.fixed {
            Some(fixed) => fixed.now().0.map(|(scene, _)| scene),
            None => self.studio.scene_now(self.canvas),
        }
    }

    /// The collection this canvas's Program is composed from in studio
    /// mode, a copy taken at its last transition so that edits made in
    /// the Preview stay off it (ADR-0273); `None` outside studio mode,
    /// where the live collection is.
    #[must_use]
    pub fn scenes(&self) -> Option<Arc<SceneCollection>> {
        match &self.fixed {
            Some(fixed) => fixed.now().0.map(|(_, scenes)| scenes),
            None => self.studio.program_scenes(self.canvas),
        }
    }

    /// Play `stinger` over this canvas's stinger transitions from the next
    /// frame on; `None`: they are drawn as a cut, as before a stinger is
    /// read. For a drawer of the studio's stingers, which hands each
    /// canvas its stinger once it is read.
    pub fn set_stinger(&self, stinger: Option<Arc<dyn StingerOverlay>>) {
        lock(&self.stingers)[slot(self.canvas)] = stinger;
    }

    fn stinger(&self) -> Option<Arc<dyn StingerOverlay>> {
        lock(&self.stingers)[slot(self.canvas)].clone()
    }

    /// A track of this canvas's Program as it is now.
    pub(super) fn track(&self) -> ProgramTrack {
        ProgramTrack::new(self.canvas, &self.studio)
    }

    /// [`shot`](Self::shot) with the collection its scenes are of, the
    /// studio following a collection switch first.
    pub(super) fn on_air(
        &self,
        track: &mut ProgramTrack,
        now: Timestamp,
        mixes: bool,
    ) -> (Shot, CollectionOnAir) {
        if let Some(fixed) = &self.fixed {
            return fixed.on_air();
        }
        self.studio
            .on_air(self.canvas, || self.shot(track, now, mixes))
    }

    /// What the frame stamped `now` shows, as `track` follows the
    /// Program; a fade or a wipe is mixed when the canvas `mixes`, and
    /// drawn as a cut otherwise.
    pub(super) fn shot(&self, track: &mut ProgramTrack, now: Timestamp, mixes: bool) -> Shot {
        match track.frame(&self.studio, now) {
            ProgramFrame::Empty => Shot::default(),
            ProgramFrame::Scene(scene) => Shot::of(Some(scene)),
            ProgramFrame::Transition {
                from,
                to,
                transition,
                start,
            } => {
                let playing = Some(Playing {
                    from,
                    to,
                    transition,
                    start,
                    now,
                });
                if transition.kind() == TransitionKind::Motion {
                    // One scene to compose: nothing is mixed.
                    return Shot {
                        scene: Some(to),
                        other: Some(from),
                        playing,
                        ..Shot::default()
                    };
                }
                if mixes
                    && matches!(
                        transition.kind(),
                        TransitionKind::Fade | TransitionKind::Wipe
                    )
                {
                    return Shot {
                        scene: Some(to),
                        other: Some(from),
                        overlay: None,
                        mix: Some(Mix { transition, start }),
                        playing,
                    };
                }
                // A cut to the incoming scene unless a stinger plays.
                let Some(stinger) = self
                    .stinger()
                    .filter(|_| transition.kind() == TransitionKind::Stinger)
                else {
                    return Shot::of(Some(to));
                };
                match stinger.moment(start, now) {
                    Ok(moment) => {
                        let (shown, other) = if moment.incoming {
                            (to, from)
                        } else {
                            (from, to)
                        };
                        Shot {
                            scene: Some(shown),
                            other: Some(other),
                            overlay: moment.overlay,
                            mix: None,
                            playing,
                        }
                    }
                    Err(error) => {
                        warn!(%error, "the stinger could not be placed");
                        Shot::of(Some(to))
                    }
                }
            }
        }
    }
}

/// What one canvas frame shows.
#[derive(Debug, Clone, Default)]
pub(super) struct Shot {
    /// The scene drawn, if any: the incoming one of a fade, a wipe or a
    /// motion.
    pub scene: Option<SceneId>,
    /// The other scene of a stinger playing, whose sources stay open so
    /// the incoming ones have a picture at the cut point; the outgoing
    /// scene of a fade, a wipe or a motion.
    pub other: Option<SceneId>,
    /// A stinger frame drawn over the whole canvas.
    pub overlay: Option<VideoFrame>,
    /// The fade or wipe that mixes `other` into `scene`.
    pub mix: Option<Mix>,
    /// The transition drawn, unless it is drawn as a cut.
    pub playing: Option<Playing>,
}

/// A fade or a wipe playing, from the outgoing scene to the incoming one
/// (ADR-0260).
#[derive(Debug, Clone, Copy)]
pub(super) struct Mix {
    /// The transition, as the studio holds it.
    pub transition: Transition,
    /// Media time of its first frame.
    pub start: Timestamp,
}

impl Shot {
    /// `scene` alone.
    pub(super) fn of(scene: Option<SceneId>) -> Self {
        Self {
            scene,
            ..Self::default()
        }
    }
}
