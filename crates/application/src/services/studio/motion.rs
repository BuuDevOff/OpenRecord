//! The Motion transition in a view of a Program (ADR-0463).
//!
//! A [`MotionStage`] belongs to one view: the program canvas or a preview.
//! For each frame it is given the scenes as they are laid out and says what
//! to draw: the scene, or a [`Pose`] between two, made by the domain
//! ([`between`]). It keeps the layers of the last frame it was asked for. A
//! Program change starts from those, so a motion that is interrupted, or
//! turned back, goes on from what the view shows. A fade, a wipe or a stinger
//! that interrupts a motion leaves from there too, held still.
//!
//! What is kept is of the collection open then: a collection switch forgets
//! it.

use std::sync::Arc;

use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{between, LayerEffects, Pose, RenderList, SceneCollection};
use openrecord_domain::studio::{Transition, TransitionKind};
use openrecord_media_core::Timestamp;

use super::CollectionOnAir;

/// A scene laid out: its layers and the effects of each.
pub(crate) type LaidOut = (RenderList, Vec<LayerEffects>);

/// The transition a frame is of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Playing {
    /// The outgoing scene.
    pub from: SceneId,
    /// The incoming scene.
    pub to: SceneId,
    /// How it changes.
    pub transition: Transition,
    /// The time of its first frame.
    pub start: Timestamp,
    /// The time of this frame.
    pub now: Timestamp,
}

impl Playing {
    /// Whether both are frames of one transition.
    fn same(&self, other: &Self) -> bool {
        (self.from, self.to, self.start) == (other.from, other.to, other.start)
    }

    /// How much of the movement's time has passed, 0 to 1, its delay left
    /// out.
    pub(crate) fn progress(&self) -> f64 {
        let delay = self
            .transition
            .motion_settings()
            .map_or(0, |motion| motion.delay_ms);
        let length = self.transition.duration_ms();
        let Some(elapsed) = super::track::elapsed_ms(self.start, self.now) else {
            return 1.0;
        };
        if length == 0 {
            return 1.0;
        }
        ((elapsed - f64::from(delay)) / f64::from(length)).clamp(0.0, 1.0)
    }
}

/// What a view draws of a Program for one frame.
#[derive(Debug, Clone)]
pub(crate) enum Layout {
    /// This scene.
    Rest(SceneId, LaidOut),
    /// Sources between two scenes.
    Moving(Pose),
}

impl Layout {
    /// The layers, back to front.
    pub(crate) fn list(&self) -> &RenderList {
        match self {
            Self::Rest(_, (list, _)) => list,
            Self::Moving(pose) => pose.list(),
        }
    }

    /// The effects of each layer.
    pub(crate) fn effects(&self) -> &[LayerEffects] {
        match self {
            Self::Rest(_, (_, effects)) => effects,
            Self::Moving(pose) => pose.effects(),
        }
    }
}

/// The last frame a view was asked for.
#[derive(Debug)]
struct Shown {
    layout: Layout,
    /// The collection it is of, for the names of the items.
    scenes: Arc<SceneCollection>,
}

impl Shown {
    fn pose(self) -> Pose {
        match self.layout {
            Layout::Rest(scene, laid) => Pose::of(&self.scenes, scene, laid),
            Layout::Moving(pose) => pose,
        }
    }
}

/// See the module documentation.
#[derive(Debug, Default)]
pub(crate) struct MotionStage {
    /// The `opened()` of the collection what is kept is of.
    opened: u64,
    shown: Option<Shown>,
    /// The transition playing, and where its sources were when it began if
    /// that is not simply its outgoing scene.
    leg: Option<(Playing, Option<Pose>)>,
}

impl MotionStage {
    /// What the next frame draws, `scene` being the scene to show, laid out
    /// as `laid`. `other` is the outgoing scene of the transition `playing`,
    /// if it was laid out; that of a fade or a wipe becomes what it leaves
    /// from.
    pub(crate) fn direct(
        &mut self,
        on_air: &CollectionOnAir,
        playing: Option<&Playing>,
        (scene, laid): (SceneId, LaidOut),
        other: Option<&mut LaidOut>,
    ) -> Layout {
        self.follow(on_air.opened, playing);
        let held = self.leg.as_ref().and_then(|(_, held)| held.as_ref());
        let layout = match playing {
            Some(playing) => match (playing.transition.motion_settings(), held) {
                (Some(motion), held) => {
                    let to = Pose::of(&on_air.scenes, scene, laid);
                    let left =
                        |other: &mut LaidOut| Pose::of(&on_air.scenes, playing.from, other.clone());
                    let from = held.cloned().or_else(|| other.map(left));
                    match from {
                        Some(from) => {
                            Layout::Moving(between(&from, &to, motion, playing.progress()))
                        }
                        // The scene it left is gone.
                        None => Layout::Rest(scene, to.into_parts()),
                    }
                }
                // Before the cut point of a stinger.
                (None, Some(held)) if scene == playing.from => Layout::Moving(held.clone()),
                (None, Some(held)) => {
                    if let Some(other) = other {
                        *other = held.clone().into_parts();
                    }
                    Layout::Rest(scene, laid)
                }
                (None, None) => Layout::Rest(scene, laid),
            },
            None => Layout::Rest(scene, laid),
        };
        if !self.shows(&layout, &on_air.scenes) {
            self.shown = Some(Shown {
                layout: layout.clone(),
                scenes: Arc::clone(&on_air.scenes),
            });
        }
        layout
    }

    /// Whether `layout`, a scene at rest of `scenes`, is what is kept
    /// already: a still scene is then not copied at each frame.
    fn shows(&self, layout: &Layout, scenes: &Arc<SceneCollection>) -> bool {
        let Some(shown) = &self.shown else {
            return false;
        };
        Arc::ptr_eq(&shown.scenes, scenes)
            && match (&shown.layout, layout) {
                (Layout::Rest(kept, was), Layout::Rest(scene, laid)) => {
                    kept == scene && was == laid
                }
                _ => false,
            }
    }

    /// Nothing is shown.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The sources of where the transition playing began, to keep open.
    pub(crate) fn sources(&self) -> impl Iterator<Item = SourceId> + '_ {
        let held = self.leg.iter().filter_map(|(_, held)| held.as_ref());
        held.flat_map(|held| held.list().layers.iter().map(|layer| layer.source))
    }

    /// Take the transition `playing`, a new one starting from the last
    /// frame.
    fn follow(&mut self, opened: u64, playing: Option<&Playing>) {
        if self.opened != opened {
            self.clear();
            self.opened = opened;
        }
        let Some(playing) = playing else {
            self.leg = None;
            return;
        };
        if self.leg.as_ref().is_some_and(|(leg, _)| leg.same(playing)) {
            return;
        }
        let moves = playing.transition.kind() == TransitionKind::Motion;
        // Any other transition draws its outgoing scene as it is, unless
        // its sources were on their way.
        let held = self
            .shown
            .take()
            .filter(|shown| moves || matches!(shown.layout, Layout::Moving(_)))
            .map(Shown::pose);
        self.leg = Some((*playing, held));
    }
}

#[cfg(test)]
mod tests;
