//! The Program of a studio canvas in the program canvas (TASK.md 5.7a,
//! 5.7b; ADR-0141).
//!
//! A program canvas given a [`FollowedProgram`] composes that canvas's
//! Program through a [`ProgramTrack`] instead of the active scene: the
//! scene on air, and during a Program change the scene of that moment. A
//! stinger is drawn as the compositors draw it: the outgoing scene before
//! the cut point and the incoming one from it on, with the stinger frame
//! of that moment as one more layer over the whole canvas, placed from
//! the frames' media timestamps alone. A fade or a wipe is drawn as a cut
//! to the incoming scene: the composer port draws one scene.

use std::fmt;
use std::sync::{Arc, Mutex};

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{StudioCanvas, TransitionKind};
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::warn;

use super::lock;
use crate::ports::compositor::StingerOverlay;
use crate::services::studio::{ProgramFrame, ProgramTrack, StudioService};

/// The Program of one studio canvas, for a program canvas to compose
/// instead of the active scene, with the stinger played over its stinger
/// transitions. Clones share the stinger, so the one set here reaches
/// every canvas made with it, those started later included.
#[derive(Clone)]
pub struct FollowedProgram {
    studio: Arc<StudioService>,
    canvas: StudioCanvas,
    stinger: Arc<Mutex<Option<Arc<dyn StingerOverlay>>>>,
}

impl fmt::Debug for FollowedProgram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FollowedProgram")
            .field("canvas", &self.canvas)
            .field("stinger", &lock(&self.stinger).is_some())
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
            stinger: Arc::default(),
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
        self.studio.program(self.canvas)
    }

    /// Play `stinger` over this canvas's stinger transitions from the next
    /// frame on; `None`: they are drawn as a cut, as before a stinger is
    /// read. For a drawer of the studio's stingers, which hands each
    /// canvas its stinger once it is read.
    pub fn set_stinger(&self, stinger: Option<Arc<dyn StingerOverlay>>) {
        *lock(&self.stinger) = stinger;
    }

    fn stinger(&self) -> Option<Arc<dyn StingerOverlay>> {
        lock(&self.stinger).clone()
    }

    /// A track of this canvas's Program as it is now.
    pub(super) fn track(&self) -> ProgramTrack {
        ProgramTrack::new(self.canvas, &self.studio)
    }

    /// What the frame stamped `now` shows, as `track` follows the
    /// Program.
    pub(super) fn shot(&self, track: &mut ProgramTrack, now: Timestamp) -> Shot {
        match track.frame(&self.studio, now) {
            ProgramFrame::Empty => Shot::default(),
            ProgramFrame::Scene(scene) => Shot::of(Some(scene)),
            ProgramFrame::Transition {
                from,
                to,
                transition,
                start,
            } => {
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
    /// The scene drawn, if any.
    pub scene: Option<SceneId>,
    /// The other scene of a stinger playing, whose sources stay open so
    /// the incoming ones have a picture at the cut point.
    pub other: Option<SceneId>,
    /// A stinger frame drawn over the whole canvas.
    pub overlay: Option<VideoFrame>,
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
