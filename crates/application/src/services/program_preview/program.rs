//! The Program of a canvas in the program preview (TASK.md 5.7a, 5.7b).
//!
//! A preview given a studio service and a canvas shows that canvas's
//! Program as its outputs do, through a [`ProgramTrack`], rather than the
//! active scene: the scene on air, and during a transition the scene of
//! that moment. A stinger (ADR-0141) is drawn as the outputs draw it: the
//! outgoing scene before the cut point and the incoming one from it on,
//! with the stinger frame of that moment over the whole canvas. A fade or
//! a wipe mixes two whole canvases, which the frozen preview renderer
//! port, taking one scene, cannot do: a preview given a
//! [`PreviewTransitionRenderer`](crate::ports::compositor::PreviewTransitionRenderer)
//! draws both scenes mixed by it on every tick (ADR-0195); one without
//! shows the incoming Program at once, as a cut, while the outputs draw
//! the transition.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{StudioCanvas, Transition, TransitionKind};
use openrecord_media_core::{MediaClock, Timestamp, VideoFrame};
use tracing::warn;

use crate::ports::compositor::StingerOverlay;
use crate::services::studio::{CollectionOnAir, ProgramFrame, ProgramTrack, StudioService};

/// The Program a preview follows.
pub(super) struct ProgramSource {
    pub studio: Arc<StudioService>,
    pub canvas: StudioCanvas,
    pub clock: Arc<dyn MediaClock>,
    /// The stinger played when the canvas's transition is one.
    pub stinger: Mutex<Option<Arc<dyn StingerOverlay>>>,
}

/// What one preview frame shows.
#[derive(Debug, Clone, Default)]
pub(super) struct Shot {
    /// The scene drawn, if any.
    pub scene: Option<SceneId>,
    /// The other scene of a transition that plays.
    pub other: Option<SceneId>,
    /// A stinger frame drawn over the whole canvas.
    pub overlay: Option<VideoFrame>,
    /// Whether a stinger, a fade or a wipe is playing, so the next tick
    /// draws again.
    pub moving: bool,
    /// A fade or a wipe from another scene to `scene`.
    pub mix: Option<Mix>,
}

/// A fade or a wipe drawn by the preview's transition renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mix {
    /// The outgoing scene.
    pub from: SceneId,
    /// The transition, as the studio holds it.
    pub transition: Transition,
    /// Media time of its first frame.
    pub start: Timestamp,
    /// Media time of this frame.
    pub now: Timestamp,
}

impl ProgramSource {
    fn stinger(&self) -> Option<Arc<dyn StingerOverlay>> {
        self.stinger
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// [`shot`](Self::shot) with the collection its scenes are of, the
    /// studio following a collection switch first.
    pub(super) fn on_air(&self, track: &mut ProgramTrack, mixing: bool) -> (Shot, CollectionOnAir) {
        self.studio.on_air(self.canvas, || self.shot(track, mixing))
    }

    /// What the preview frame drawn now shows, as `track` follows the
    /// Program. With `mixing`, a fade or a wipe is drawn mixed; without,
    /// as a cut.
    pub(super) fn shot(&self, track: &mut ProgramTrack, mixing: bool) -> Shot {
        let now = self.clock.now();
        match track.frame(&self.studio, now) {
            ProgramFrame::Empty => Shot::default(),
            ProgramFrame::Scene(scene) => Shot {
                scene: Some(scene),
                ..Shot::default()
            },
            ProgramFrame::Transition {
                from,
                to,
                transition,
                start,
            } => {
                // Shown as a cut unless a stinger plays or the preview
                // mixes: drawn once.
                let mut shot = Shot {
                    scene: Some(to),
                    ..Shot::default()
                };
                let mixed = matches!(
                    transition.kind(),
                    TransitionKind::Fade | TransitionKind::Wipe
                );
                if mixing && mixed {
                    shot.other = Some(from);
                    shot.mix = Some(Mix {
                        from,
                        transition,
                        start,
                        now,
                    });
                    shot.moving = true;
                    return shot;
                }
                let stinger = self
                    .stinger()
                    .filter(|_| transition.kind() == TransitionKind::Stinger);
                if let Some(stinger) = stinger {
                    match stinger.moment(start, now) {
                        Ok(moment) => {
                            let (shown, other) = if moment.incoming {
                                (to, from)
                            } else {
                                (from, to)
                            };
                            (shot.scene, shot.other) = (Some(shown), Some(other));
                            shot.overlay = moment.overlay;
                            shot.moving = true;
                        }
                        Err(error) => warn!(%error, "the stinger could not be placed"),
                    }
                }
                shot
            }
        }
    }
}
