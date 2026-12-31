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
//! the transition. A motion gives one scene, its sources between two places
//! (ADR-0463), which any renderer draws.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{StudioCanvas, Transition, TransitionKind};
use openrecord_media_core::{MediaClock, Timestamp, VideoFrame};
use tracing::warn;

use crate::ports::compositor::StingerOverlay;
use crate::services::studio::motion::Playing;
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
    /// A stinger frame drawn over the whole canvas.
    pub overlay: Option<VideoFrame>,
    /// Whether a stinger, a fade, a wipe or a motion is playing, so the next tick
    /// draws again.
    pub moving: bool,
    /// A fade or a wipe from another scene to `scene`.
    pub mix: Option<Mix>,
    /// The transition drawn, unless it is drawn as a cut.
    pub playing: Option<Playing>,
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

impl Shot {
    /// The scenes to lay out: the outgoing one of a fade, a wipe or a motion
    /// first, then the one shown; none when nothing is.
    pub(super) fn laid_out(&self) -> impl Iterator<Item = SceneId> {
        let motion = self.playing.filter(|_| self.is_motion());
        let outgoing = self
            .mix
            .map(|mix| mix.from)
            .or(motion.map(|motion| motion.from));
        outgoing
            .filter(|_| self.scene.is_some())
            .into_iter()
            .chain(self.scene)
    }

    /// Whether the sources move from one scene to another (ADR-0463).
    pub(super) fn is_motion(&self) -> bool {
        self.playing
            .is_some_and(|playing| playing.transition.kind() == TransitionKind::Motion)
    }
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
                let playing = Some(Playing {
                    from,
                    to,
                    transition,
                    start,
                    now,
                });
                if transition.kind() == TransitionKind::Motion {
                    // One scene to draw: nothing is mixed.
                    shot.playing = playing;
                    shot.moving = true;
                    return shot;
                }
                let mixed = matches!(
                    transition.kind(),
                    TransitionKind::Fade | TransitionKind::Wipe
                );
                if mixing && mixed {
                    shot.mix = Some(Mix {
                        from,
                        transition,
                        start,
                        now,
                    });
                    shot.moving = true;
                    shot.playing = playing;
                    return shot;
                }
                let stinger = self
                    .stinger()
                    .filter(|_| transition.kind() == TransitionKind::Stinger);
                if let Some(stinger) = stinger {
                    match stinger.moment(start, now) {
                        Ok(moment) => {
                            shot.scene = Some(if moment.incoming { to } else { from });
                            shot.overlay = moment.overlay;
                            shot.playing = playing;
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
