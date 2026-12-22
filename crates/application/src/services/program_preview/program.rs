//! The Program of a canvas in the program preview (TASK.md 5.7a, 5.7b).
//!
//! A preview given a studio service and a canvas shows that canvas's
//! Program as its outputs do, through a [`ProgramTrack`], rather than the
//! active scene: the scene on air, and during a transition the scene of
//! that moment. A stinger (ADR-0141) is drawn as the outputs draw it: the
//! outgoing scene before the cut point and the incoming one from it on,
//! with the stinger frame of that moment over the whole canvas. A fade or
//! a wipe mixes two whole canvases, which the preview renderer port,
//! taking one scene, cannot do: the preview shows the incoming Program at
//! once, as a cut, while the outputs draw the transition.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{StudioCanvas, TransitionKind};
use openrecord_media_core::{MediaClock, VideoFrame};
use tracing::warn;

use crate::ports::compositor::StingerOverlay;
use crate::services::studio::{ProgramFrame, ProgramTrack, StudioService};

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
    /// Whether a stinger is playing, so the next tick draws again.
    pub moving: bool,
}

impl ProgramSource {
    fn stinger(&self) -> Option<Arc<dyn StingerOverlay>> {
        self.stinger
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What the preview frame drawn now shows, as `track` follows the
    /// Program.
    pub(super) fn shot(&self, track: &mut ProgramTrack) -> Shot {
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
                // Shown as a cut unless a stinger plays: drawn once.
                let mut shot = Shot {
                    scene: Some(to),
                    ..Shot::default()
                };
                let stinger = self
                    .stinger()
                    .filter(|_| transition.kind() == TransitionKind::Stinger);
                if let Some(stinger) = stinger {
                    match stinger.moment(start, now) {
                        Ok(moment) => {
                            shot.scene = Some(if moment.incoming { to } else { from });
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
