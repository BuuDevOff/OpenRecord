//! The layers over all scenes in the previews (ADR-0464), as the stream
//! shows them. A preview of one scene, whichever is on air, shows that
//! scene alone.
//!
//! While a layer comes or goes, every tick draws, as while a stinger plays.

use std::time::{Duration, Instant};

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{LayerOutput, SceneCollection};
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::VideoFrame;

use super::effects::EffectScene;
use super::only::Only;
use super::program::Shot;
use super::{narrow, Inner};
use crate::ports::compositor::Scene;
use crate::services::scene_sources::inputs::Inputs;
use crate::services::scene_sources::over::{LaidOver, Over, OverTrack, Shown, Take, Under};
use crate::services::studio::CollectionOnAir;

/// What the preview thread keeps from one frame to the next.
pub(super) struct Held {
    /// The scenes of the last frame drawn as they were laid out.
    pub laid: Vec<(SceneId, Scene)>,
    /// The layers over the scenes; `None` for a preview without them.
    over: Option<OverTrack>,
    began: Instant,
}

impl Held {
    fn now(&self) -> Duration {
        self.began.elapsed()
    }

    /// The layers shown now over the scenes of `shot`, which moves while
    /// one comes or goes.
    pub(super) fn follow(
        &mut self,
        shot: &mut Shot,
        collection: &CollectionOnAir,
        canvas: Size,
    ) -> Vec<Shown> {
        let now = self.now();
        let Some(over) = &mut self.over else {
            return Vec::new();
        };
        let under = shot.scene.map(|scene| Under {
            scene,
            other: shot.other,
        });
        let on_air = (&*collection.scenes, collection.opened);
        let shown = over.follow(on_air, StudioCanvas::of_shape(canvas), under, now);
        shot.moving |= over.moving();
        shown
    }

    /// `shown` laid out on `canvas`, the sizes of their sources known by
    /// `inputs`.
    pub(super) fn lay_out(
        &mut self,
        shown: &[Shown],
        collection: &SceneCollection,
        canvas: Size,
        inputs: &Inputs,
    ) -> Vec<LaidOver> {
        let now = self.now();
        self.over.as_mut().map_or_default(|over| {
            over.lay_out(shown.to_vec(), collection, canvas, now, &|source| {
                inputs.size_of(source)
            })
        })
    }
}

impl Inner {
    /// What a preview thread starting keeps.
    pub(super) fn held(&self) -> Held {
        let alone = self.program.is_none() && matches!(self.only, Some(Only::Scene(_)));
        Held {
            laid: Vec::new(),
            over: (!alone).then(|| OverTrack::new(LayerOutput::Stream)),
            began: Instant::now(),
        }
    }

    /// `over` once its filters have run, and `sources` with what they gave.
    pub(super) fn filtered_over(
        &self,
        mut over: Over,
        sources: Vec<VideoFrame>,
        problem: &mut Option<String>,
    ) -> (Over, Vec<VideoFrame>) {
        if over.chains.is_empty() {
            return (over, sources);
        }
        let built = EffectScene {
            scene: std::mem::take(&mut over.scene),
            chains: std::mem::take(&mut over.chains),
            skipped: Vec::new(),
        };
        let (scene, sources) = self.filtered(built, sources, problem);
        (over.filtered(scene), sources)
    }
}

/// `over` made the last layers of the `active` scene of `built`, out of a
/// transition; nothing is left of it then.
pub(super) fn merged(
    over: Over,
    active: Option<SceneId>,
    built: &mut [(SceneId, EffectScene)],
) -> Over {
    if let Some((_, scene)) = built.last_mut().filter(|(id, _)| Some(*id) == active) {
        over.draw_over(Take::OverScene, &mut scene.scene, &mut scene.chains);
    }
    Over::default()
}

/// The size of a `canvas` drawn `scale` times as large, in pixels.
pub(super) fn drawn_size(canvas: Size, scale: f64) -> (f32, f32) {
    let drawn = |edge: u32| narrow(f64::from(edge) * scale);
    (drawn(canvas.width), drawn(canvas.height))
}
